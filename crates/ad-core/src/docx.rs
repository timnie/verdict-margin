use crate::align::par_join;
use crate::merge::{walk_resolved, PendingPolicy};
use crate::model::{AlignKind, CoreError, Decision, DocumentTape, StructuralChange, StructuralPartKind};
use crate::risk::{extract_atomic_deltas, CompiledLexicon};
use crate::text::{normalize, split_paragraphs};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

const MAX_DOCUMENT_XML_BYTES: u64 = 20 * 1024 * 1024;
const TRACKED_CHANGE_DATE: &str = "2026-01-01T00:00:00Z";
type Span = (usize, usize);

#[cold]
#[inline(never)]
fn zip_err_msg(msg: &str) -> CoreError { CoreError::DocxZip(msg.to_string()) }
#[cold]
#[inline(never)]
fn xml_err(e: impl Display) -> CoreError { CoreError::DocxXml(e.to_string()) }

fn push_u64(out: &mut Vec<u8>, mut n: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 { break; }
    }
    out.extend_from_slice(&buf[i..]);
}

fn read_u16(b: &[u8], off: usize) -> Result<u16, CoreError> {
    let s = b.get(off..off + 2).ok_or_else(|| zip_err_msg("truncated zip header"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, CoreError> {
    let s = b.get(off..off + 4).ok_or_else(|| zip_err_msg("truncated zip header"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64(b: &[u8], off: usize) -> Result<u64, CoreError> {
    let s = b.get(off..off + 8).ok_or_else(|| zip_err_msg("truncated zip header"))?;
    Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

struct ZipEntry<'a> {
    name: &'a [u8],
    flags: u16,
    method: u16,
    mod_time: u16,
    mod_date: u16,
    crc32: u32,
    comp_size: u64,
    uncomp_size: u64,
    ext_attr: u32,
    local_offset: u64,
}

struct DocxZip<'a> {
    data: &'a [u8],
    entries: Vec<ZipEntry<'a>>,
}

fn parse_eocd_cd(data: &[u8], eocd: usize) -> Result<(u64, usize, usize), CoreError> {
    let mut cd_count = read_u16(data, eocd + 10)? as u64;
    let mut cd_size = read_u32(data, eocd + 12)? as u64;
    let mut cd_offset = read_u32(data, eocd + 16)? as u64;
    if (cd_count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF)
        && eocd >= 20
        && &data[eocd - 20..eocd - 16] == b"PK\x06\x07"
    {
        let z64 = usize::try_from(read_u64(data, eocd - 12)?).map_err(|_| zip_err_msg("invalid zip64 offset"))?;
        if data.get(z64..z64 + 4) != Some(b"PK\x06\x06".as_slice()) || z64 + 56 > data.len() {
            return Err(zip_err_msg("invalid zip64 end-of-central-directory"));
        }
        cd_count = read_u64(data, z64 + 32)?;
        cd_size = read_u64(data, z64 + 40)?;
        cd_offset = read_u64(data, z64 + 48)?;
    }
    let cd_start = usize::try_from(cd_offset).map_err(|_| zip_err_msg("invalid central directory offset"))?;
    let cd_len = usize::try_from(cd_size).map_err(|_| zip_err_msg("invalid central directory size"))?;
    let cd_end = cd_start.checked_add(cd_len).filter(|&e| e <= eocd)
        .ok_or_else(|| zip_err_msg("central directory out of bounds"))?;
    Ok((cd_count, cd_start, cd_end))
}

impl<'a> DocxZip<'a> {
    fn open(data: &'a [u8]) -> Result<Self, CoreError> {
        if data.len() < 22 { return Err(zip_err_msg("invalid zip archive")); }
        let min_pos = data.len().saturating_sub(22 + 65_535);
        let eocd = (min_pos..=data.len() - 22)
            .rev()
            .find(|&p| &data[p..p + 4] == b"PK\x05\x06" && read_u16(data, p + 20).ok() == Some((data.len() - p - 22) as u16))
            .or_else(|| {
                (min_pos..=data.len() - 22).rev().find(|&p| {
                    if &data[p..p + 4] != b"PK\x05\x06" { return false; }
                    let Ok(clen) = read_u16(data, p + 20) else { return false; };
                    if p + 22 + clen as usize > data.len() { return false; }
                    let Ok((count, start, end)) = parse_eocd_cd(data, p) else { return false; };
                    (count == 0 && start == end) || data.get(start..start + 4) == Some(b"PK\x01\x02".as_slice())
                })
            })
            .ok_or_else(|| zip_err_msg("missing zip end-of-central-directory"))?;

        let (cd_count, cd_start, cd_end) = parse_eocd_cd(data, eocd)?;

        let mut entries = Vec::with_capacity((cd_count as usize).min(256));
        let mut cur = cd_start;
        while cur < cd_end {
            if cur + 46 > cd_end || &data[cur..cur + 4] != b"PK\x01\x02" {
                return Err(zip_err_msg("corrupt central directory header"));
            }
            let flags = read_u16(data, cur + 8)?;
            let method = read_u16(data, cur + 10)?;
            let mod_time = read_u16(data, cur + 12)?;
            let mod_date = read_u16(data, cur + 14)?;
            let crc32 = read_u32(data, cur + 16)?;
            let mut comp_size = read_u32(data, cur + 20)? as u64;
            let mut uncomp_size = read_u32(data, cur + 24)? as u64;
            let name_len = read_u16(data, cur + 28)? as usize;
            let extra_len = read_u16(data, cur + 30)? as usize;
            let comment_len = read_u16(data, cur + 32)? as usize;
            let ext_attr = read_u32(data, cur + 38)?;
            let mut local_offset = read_u32(data, cur + 42)? as u64;

            let name_start = cur + 46;
            let extra_start = name_start + name_len;
            let next_cur = extra_start + extra_len + comment_len;
            if next_cur > cd_end { return Err(zip_err_msg("central directory entry out of bounds")); }
            let name = &data[name_start..extra_start];

            if comp_size == 0xFFFF_FFFF || uncomp_size == 0xFFFF_FFFF || local_offset == 0xFFFF_FFFF {
                let mut ex = extra_start;
                let ex_end = extra_start + extra_len;
                while ex + 4 <= ex_end {
                    let hid = read_u16(data, ex)?;
                    let hlen = read_u16(data, ex + 2)? as usize;
                    let body = ex + 4;
                    if body + hlen > ex_end { break; }
                    if hid == 0x0001 {
                        let mut p = body;
                        if uncomp_size == 0xFFFF_FFFF && p + 8 <= body + hlen { uncomp_size = read_u64(data, p)?; p += 8; }
                        if comp_size == 0xFFFF_FFFF && p + 8 <= body + hlen { comp_size = read_u64(data, p)?; p += 8; }
                        if local_offset == 0xFFFF_FFFF && p + 8 <= body + hlen { local_offset = read_u64(data, p)?; }
                        break;
                    }
                    ex = body + hlen;
                }
            }
            entries.push(ZipEntry { name, flags, method, mod_time, mod_date, crc32, comp_size, uncomp_size, ext_attr, local_offset });
            cur = next_cur;
        }
        Ok(Self { data, entries })
    }

    fn find(&self, name: &str) -> Option<&ZipEntry<'a>> {
        self.entries.iter().find(|e| e.name == name.as_bytes())
    }

    fn payload(&self, entry: &ZipEntry<'a>) -> Result<&'a [u8], CoreError> {
        let lfh = usize::try_from(entry.local_offset).map_err(|_| zip_err_msg("invalid local header offset"))?;
        if lfh + 30 > self.data.len() || &self.data[lfh..lfh + 4] != b"PK\x03\x04" {
            return Err(zip_err_msg("corrupt local file header"));
        }
        let nlen = read_u16(self.data, lfh + 26)? as usize;
        let xlen = read_u16(self.data, lfh + 28)? as usize;
        let start = lfh.checked_add(30).and_then(|v| v.checked_add(nlen)).and_then(|v| v.checked_add(xlen))
            .ok_or_else(|| zip_err_msg("local header overflow"))?;
        let clen = usize::try_from(entry.comp_size).map_err(|_| zip_err_msg("compressed size overflow"))?;
        let end = start.checked_add(clen).filter(|&e| e <= self.data.len())
            .ok_or_else(|| zip_err_msg("entry payload out of bounds"))?;
        Ok(&self.data[start..end])
    }

    fn read_entry(&self, entry: &ZipEntry<'a>, limit: u64) -> Result<Vec<u8>, CoreError> {
        if entry.flags & 1 != 0 { return Err(zip_err_msg("encrypted docx entry not supported")); }
        if entry.uncomp_size > limit {
            return Err(CoreError::DocxTooLarge { size: entry.uncomp_size, limit });
        }
        let raw = self.payload(entry)?;
        let out = match entry.method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, limit as usize).map_err(|e| match e.status {
                miniz_oxide::inflate::TINFLStatus::HasMoreOutput => CoreError::DocxTooLarge { size: limit + 1, limit },
                _ => zip_err_msg("corrupt deflate stream"),
            })?,
            _ => return Err(zip_err_msg("unsupported zip compression method")),
        };
        if out.len() as u64 != entry.uncomp_size {
            return Err(zip_err_msg("zip uncompressed size mismatch"));
        }
        if crc32fast::hash(&out) != entry.crc32 {
            return Err(zip_err_msg("zip crc32 mismatch"));
        }
        Ok(out)
    }
}

fn push_u16(out: &mut Vec<u8>, v: u16) { out.extend_from_slice(&v.to_le_bytes()); }
fn push_u32(out: &mut Vec<u8>, v: u32) { out.extend_from_slice(&v.to_le_bytes()); }

fn read_document_xml(archive: &DocxZip<'_>) -> Result<Vec<u8>, CoreError> {
    let entry = archive.find("word/document.xml").ok_or_else(|| zip_err_msg("missing word/document.xml"))?;
    archive.read_entry(entry, MAX_DOCUMENT_XML_BYTES)
}

#[derive(Default)]
pub(crate) struct ParagraphContext {
    pub toc: BTreeSet<usize>,
    // None denotes a plain text input. Word requires positive structural evidence.
    pub plain: Option<BTreeSet<usize>>,
}

pub(crate) fn extract_docx_text_and_toc(bytes: &[u8]) -> Result<(String, ParagraphContext), CoreError> {
    let xml = read_document_xml(&DocxZip::open(bytes)?)?;
    let tree = parse_doc_tree(&xml, false)?;
    Ok((tree.non_empty_texts.join("\n\n"), tree.context))
}

pub fn extract_docx_text(bytes: &[u8]) -> Result<String, CoreError> {
    Ok(extract_docx_text_and_toc(bytes)?.0)
}

pub fn patch_docx_clean(orig_docx: &[u8], tape: &DocumentTape, decisions: &[Decision], pending: PendingPolicy) -> Result<Vec<u8>, CoreError> {
    patch_docx_with_notes(orig_docx, tape, decisions, pending, None, &BTreeMap::new())
}

pub fn patch_docx_tracked(orig_docx: &[u8], tape: &DocumentTape, decisions: &[Decision], pending: PendingPolicy, author: &str) -> Result<Vec<u8>, CoreError> {
    patch_docx_with_notes(orig_docx, tape, decisions, pending, Some(author), &BTreeMap::new())
}

pub fn patch_docx_with_notes(
    orig_docx: &[u8], tape: &DocumentTape, decisions: &[Decision], pending: PendingPolicy,
    author: Option<&str>, approved_notes: &BTreeMap<String, String>,
) -> Result<Vec<u8>, CoreError> {
    let esc = author.map(|a| a.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;"));
    patch_docx_zip(orig_docx, tape, decisions, pending, esc.as_deref(), approved_notes)
}

fn read_optional_part(archive: &DocxZip<'_>, name: &str) -> Result<Option<Vec<u8>>, CoreError> {
    let Some(entry) = archive.find(name) else { return Ok(None); };
    Ok(Some(archive.read_entry(entry, MAX_DOCUMENT_XML_BYTES)?))
}

fn is_rev_id_tag(local: &[u8]) -> bool {
    matches!(
        local,
        b"ins" | b"del" | b"moveFrom" | b"moveTo"
            | b"moveFromRangeStart" | b"moveFromRangeEnd"
            | b"moveToRangeStart" | b"moveToRangeEnd"
            | b"rPrChange" | b"pPrChange" | b"tblPrChange" | b"trPrChange" | b"tcPrChange"
            | b"tblGridChange" | b"sectPrChange" | b"numberingChange"
            | b"customXmlInsRangeStart" | b"customXmlInsRangeEnd"
            | b"customXmlDelRangeStart" | b"customXmlDelRangeEnd"
    )
}

fn attr_val<'a>(e: &'a quick_xml::events::BytesStart<'a>, key: &[u8]) -> Option<std::borrow::Cow<'a, [u8]>> {
    for a in e.attributes().flatten() {
        if a.key.local_name().as_ref() == key { return Some(a.value); }
    }
    None
}

fn update_max_rev_id(e: &quick_xml::events::BytesStart<'_>, max_rev_id: &mut u64) {
    if let Some(val) = attr_val(e, b"id") {
        if let Ok(v) = std::str::from_utf8(&val).unwrap_or("").parse::<u64>() {
            *max_rev_id = (*max_rev_id).max(v);
        }
    }
}

fn extract_part_lines_text(xml: &[u8]) -> Result<String, CoreError> {
    let tree = parse_doc_tree(xml, false)?;
    Ok(normalize(&tree.non_empty_texts.join("\n")).trim().to_string())
}

type NoteEntry = (String, Span, String);

fn parse_note_entries(xml: &[u8], tag: &[u8]) -> Result<(Vec<NoteEntry>, u64), CoreError> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let (mut buf, mut out) = (Vec::with_capacity(2048), Vec::new());
    let (mut cur_id, mut cur_start, mut cur_skip, mut note_depth, mut max_rev_id) =
        (None::<String>, 0usize, false, 0usize, 0u64);
    loop {
        let ev_start = reader.buffer_position() as usize;
        let event = reader.read_event_into(&mut buf).map_err(xml_err)?;
        let ev_end = reader.buffer_position() as usize;
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(event, Event::Empty(_));
                let ln = e.local_name();
                let local = ln.as_ref();
                if is_rev_id_tag(local) { update_max_rev_id(e, &mut max_rev_id); }
                if local == tag && !empty {
                    if note_depth == 0 {
                        let id = attr_val(e, b"id").and_then(|v| std::str::from_utf8(&v).ok().map(str::to_string)).unwrap_or_default();
                        let skip = attr_val(e, b"type").is_some_and(|v| matches!(v.as_ref(), b"separator" | b"continuationSeparator" | b"continuationNotice"));
                        (cur_id, cur_start, cur_skip) = (Some(id), ev_start, skip);
                    }
                    note_depth += 1;
                }
            }
            Event::End(ref e) if e.local_name().as_ref() == tag && note_depth > 0 => {
                note_depth -= 1;
                if note_depth == 0 {
                    if let Some(id) = cur_id.take().filter(|id| !cur_skip && !id.is_empty()) {
                        let text = extract_part_lines_text(&xml[cur_start..ev_end])?;
                        out.push((id, (cur_start, ev_end), text));
                    }
                    cur_skip = false;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok((out, max_rev_id))
}

fn patch_xml_with_lines(slice: &[u8], next: &str, author: Option<&str>, next_rev_id: &mut u64) -> Result<Vec<u8>, CoreError> {
    let tree = parse_doc_tree(slice, true)?;
    if tree.non_empty_texts.is_empty() { return Ok(slice.to_vec()); }
    let lines: Vec<String> = next.split('\n').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let n = tree.non_empty_texts.len();
    let actions: Vec<OrigParaAction> = tree.non_empty_texts.iter().enumerate().map(|(i, t)| OrigParaAction {
        orig_text: t.clone(),
        final_text: lines.get(i).cloned(),
        inserts_after: if i + 1 == n && lines.len() > n { lines[n..].to_vec() } else { Vec::new() },
    }).collect();
    *next_rev_id = (*next_rev_id).max(tree.max_rev_id + 1);
    let mut ctx = EmitCtx { xml: slice, actions: &actions, author, next_rev_id: *next_rev_id };
    let (mut out, mut ncur) = (Vec::with_capacity(slice.len() + 128), 0usize);
    for node in &tree.top_level_paras {
        out.extend_from_slice(&slice[ncur..node.outer.0]);
        ctx.emit_para(&mut out, node);
        ncur = node.outer.1;
    }
    out.extend_from_slice(&slice[ncur..]);
    *next_rev_id = ctx.next_rev_id;
    Ok(out)
}

fn patch_notes_xml(xml: &[u8], tag: &[u8], prefix: &str, approved: &BTreeMap<String, String>, author: Option<&str>) -> Result<Option<Vec<u8>>, CoreError> {
    let (entries, max_rev_id) = parse_note_entries(xml, tag)?;
    let has_any = entries.iter().any(|(id, _, orig)| approved.get(&format!("{prefix}:{id}")).is_some_and(|next| next != orig));
    if !has_any { return Ok(None); }
    let (mut out, mut cursor, mut next_rev_id) = (Vec::with_capacity(xml.len() + 256), 0usize, max_rev_id + 1);
    for (id, (ns, ne), orig) in entries {
        let Some(next) = approved.get(&format!("{prefix}:{id}")).filter(|n| *n != &orig) else { continue; };
        out.extend_from_slice(&xml[cursor..ns]);
        let patched = patch_xml_with_lines(&xml[ns..ne], next, author, &mut next_rev_id)?;
        out.extend_from_slice(&patched);
        cursor = ne;
    }
    out.extend_from_slice(&xml[cursor..]);
    Ok(Some(out))
}

fn classify_non_body_part(name: &str) -> Option<StructuralPartKind> {
    if name.starts_with("word/media/") { Some(StructuralPartKind::Media) }
    else if (name.starts_with("word/header") || name.starts_with("word/footer")) && name.ends_with(".xml") { Some(StructuralPartKind::HeaderFooter) }
    else if name.starts_with("word/charts/") || name.starts_with("word/embeddings/") { Some(StructuralPartKind::Embedded) }
    else { None }
}

struct DocxStructureSide {
    footnotes: BTreeMap<String, String>,
    endnotes: BTreeMap<String, String>,
    headers_footers: BTreeMap<String, (String, u64, u32)>,
    parts: BTreeMap<String, (StructuralPartKind, u64, u32)>,
}

fn read_structure_side(archive: &DocxZip<'_>) -> Result<DocxStructureSide, CoreError> {
    let read_notes = |path, tag| -> Result<BTreeMap<String, String>, CoreError> {
        Ok(read_optional_part(archive, path)?
            .map(|b| parse_note_entries(&b, tag)).transpose()?.map(|(v, _)| v).unwrap_or_default()
            .into_iter().map(|(id, _, t)| (id, t)).collect())
    };
    let footnotes = read_notes("word/footnotes.xml", b"footnote")?;
    let endnotes = read_notes("word/endnotes.xml", b"endnote")?;
    let (mut parts, mut headers_footers) = (BTreeMap::new(), BTreeMap::new());
    for entry in &archive.entries {
        let name = String::from_utf8_lossy(entry.name);
        let Some(kind) = classify_non_body_part(&name) else { continue; };
        if kind == StructuralPartKind::HeaderFooter {
            let bytes = archive.read_entry(entry, MAX_DOCUMENT_XML_BYTES)?;
            let text = extract_part_lines_text(&bytes)?;
            headers_footers.insert(name.into_owned(), (text, entry.uncomp_size, entry.crc32));
        } else {
            parts.insert(name.into_owned(), (kind, entry.uncomp_size, entry.crc32));
        }
    }
    Ok(DocxStructureSide { footnotes, endnotes, headers_footers, parts })
}

fn diff_text_risk(lex: &CompiledLexicon, ot: &str, rt: &str) -> crate::model::RiskKind {
    let ak = match (ot.is_empty(), rt.is_empty()) {
        (true, false) => AlignKind::Insert,
        (false, true) => AlignKind::Delete,
        _ => AlignKind::OneToOne,
    };
    lex.analyze_change(ot, rt, ak, &[]).primary_kind
}

fn diff_structure_sides(orig: &DocxStructureSide, rev: &DocxStructureSide) -> Vec<StructuralChange> {
    let lex = CompiledLexicon::default_compiled();
    let mut out = Vec::new();
    for (om, rm, xml_path, prefix, kind) in [
        (&orig.footnotes, &rev.footnotes, "word/footnotes.xml", "footnote", StructuralPartKind::Footnote),
        (&orig.endnotes, &rev.endnotes, "word/endnotes.xml", "endnote", StructuralPartKind::Endnote),
    ] {
        for id in om.keys().chain(rm.keys()).collect::<BTreeSet<_>>() {
            let (ot, rt) = (om.get(id).map(String::as_str).unwrap_or(""), rm.get(id).map(String::as_str).unwrap_or(""));
            if ot == rt { continue; }
            out.push(StructuralChange {
                id: format!("{prefix}:{id}"), kind, part_name: format!("{xml_path}#{id}"),
                orig_text: ot.to_string(), rev_text: rt.to_string(),
                risk_kind: Some(diff_text_risk(lex, ot, rt)), patchable: om.contains_key(id) && rm.contains_key(id),
            });
        }
    }
    for name in orig.headers_footers.keys().chain(rev.headers_footers.keys()).collect::<BTreeSet<_>>() {
        match (orig.headers_footers.get(name), rev.headers_footers.get(name)) {
            (Some((ot, os, oc)), Some((rt, rs, rc))) => {
                if ot != rt {
                    out.push(StructuralChange {
                        id: format!("part:{name}"), kind: StructuralPartKind::HeaderFooter, part_name: name.clone(),
                        orig_text: ot.clone(), rev_text: rt.clone(),
                        risk_kind: Some(diff_text_risk(lex, ot, rt)), patchable: !ot.is_empty() && !rt.is_empty(),
                    });
                } else if ot.is_empty() && (os != rs || oc != rc) {
                    out.push(StructuralChange {
                        id: format!("part:{name}"), kind: StructuralPartKind::HeaderFooter, part_name: name.clone(),
                        orig_text: "orig".to_string(), rev_text: "rev".to_string(),
                        risk_kind: None, patchable: false,
                    });
                }
            }
            (o, r) => {
                let ot = o.map(|(t, _, _)| t.as_str()).unwrap_or("");
                let rt = r.map(|(t, _, _)| t.as_str()).unwrap_or("");
                let risk_kind = (!ot.is_empty() || !rt.is_empty()).then(|| diff_text_risk(lex, ot, rt));
                out.push(StructuralChange {
                    id: format!("part:{name}"), kind: StructuralPartKind::HeaderFooter, part_name: name.clone(),
                    orig_text: if !ot.is_empty() { ot.to_string() } else if o.is_some() { "orig".to_string() } else { String::new() },
                    rev_text: if !rt.is_empty() { rt.to_string() } else if r.is_some() { "rev".to_string() } else { String::new() },
                    risk_kind, patchable: false,
                });
            }
        }
    }
    for name in orig.parts.keys().chain(rev.parts.keys()).collect::<BTreeSet<_>>() {
        match (orig.parts.get(name), rev.parts.get(name)) {
            (Some(&(_, os, oc)), Some(&(_, rs, rc))) if os == rs && oc == rc => continue,
            (o, r) => {
                let kind = o.or(r).map(|(k, _, _)| *k).unwrap();
                out.push(StructuralChange {
                    id: format!("part:{name}"), kind, part_name: name.clone(),
                    orig_text: if o.is_some() { "orig" } else { "" }.to_string(),
                    rev_text: if r.is_some() { "rev" } else { "" }.to_string(),
                    risk_kind: None, patchable: false,
                });
            }
        }
    }
    out
}

type DocxAuditPair = (String, ParagraphContext, String, ParagraphContext, Vec<StructuralChange>);

pub(crate) fn extract_docx_audit_pair(
    orig_docx: &[u8], rev_docx: &[u8],
) -> Result<DocxAuditPair, CoreError> {
    let extract_side = |bytes: &[u8]| -> Result<(String, ParagraphContext, DocxStructureSide), CoreError> {
        let archive = DocxZip::open(bytes)?;
        let xml = read_document_xml(&archive)?;
        let tree = parse_doc_tree(&xml, false)?;
        let structure = read_structure_side(&archive)?;
        Ok((tree.non_empty_texts.join("\n\n"), tree.context, structure))
    };
    let (o, r) = par_join(|| extract_side(orig_docx), || extract_side(rev_docx));
    let ((orig_text, toc_o, so), (rev_text, toc_r, sr)) = (o?, r?);
    let structural = diff_structure_sides(&so, &sr);
    Ok((orig_text, toc_o, rev_text, toc_r, structural))
}

pub fn diff_docx_structure(orig_docx: &[u8], rev_docx: &[u8]) -> Result<Vec<StructuralChange>, CoreError> {
    let (o, r) = par_join(
        || read_structure_side(&DocxZip::open(orig_docx)?),
        || read_structure_side(&DocxZip::open(rev_docx)?),
    );
    Ok(diff_structure_sides(&o?, &r?))
}

fn patch_docx_zip(
    orig_docx: &[u8], tape: &DocumentTape, decisions: &[Decision], pending: PendingPolicy,
    author: Option<&str>, approved_notes: &BTreeMap<String, String>,
) -> Result<Vec<u8>, CoreError> {
    if decisions.len() != tape.changes.len() {
        return Err(CoreError::DecisionCountMismatch { expected: tape.changes.len(), actual: decisions.len() });
    }
    let archive = DocxZip::open(orig_docx)?;
    let patched_xml = patch_document_xml(&read_document_xml(&archive)?, tape, decisions, pending, author)?;
    let patched_fn = if approved_notes.keys().any(|k| k.starts_with("footnote:")) {
        read_optional_part(&archive, "word/footnotes.xml")?
            .and_then(|b| patch_notes_xml(&b, b"footnote", "footnote", approved_notes, author).transpose()).transpose()?
    } else { None };
    let patched_en = if approved_notes.keys().any(|k| k.starts_with("endnote:")) {
        read_optional_part(&archive, "word/endnotes.xml")?
            .and_then(|b| patch_notes_xml(&b, b"endnote", "endnote", approved_notes, author).transpose()).transpose()?
    } else { None };
    let mut patched_hf: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    for (k, next) in approved_notes {
        let Some(part_name) = k.strip_prefix("part:") else { continue; };
        if classify_non_body_part(part_name) != Some(StructuralPartKind::HeaderFooter) { continue; }
        let Some(bytes) = read_optional_part(&archive, part_name)? else { continue; };
        if extract_part_lines_text(&bytes)? == next.trim() { continue; }
        let mut next_rev_id = 1u64;
        patched_hf.insert(part_name, patch_xml_with_lines(&bytes, next, author, &mut next_rev_id)?);
    }

    let mut out = Vec::with_capacity(orig_docx.len() + 4096);
    let mut cd = Vec::with_capacity(archive.entries.len() * 80);
    for entry in &archive.entries {
        let replacement = match entry.name {
            b"word/document.xml" => Some(patched_xml.as_slice()),
            b"word/footnotes.xml" => patched_fn.as_deref(),
            b"word/endnotes.xml" => patched_en.as_deref(),
            raw => std::str::from_utf8(raw).ok().and_then(|n| patched_hf.get(n)).map(Vec::as_slice),
        };
        let local_off = u32::try_from(out.len()).map_err(|_| zip_err_msg("output zip exceeds 4GiB"))?;
        let name_bytes = entry.name;
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| zip_err_msg("zip entry name too long"))?;
        let owned;
        let (flags, method, crc, uncomp_len, payload): (u16, u16, u32, u32, &[u8]) = if let Some(bytes) = replacement {
            owned = miniz_oxide::deflate::compress_to_vec(bytes, 6);
            let fl = if name_bytes.is_ascii() { 0 } else { 0x0800 };
            let ulen = u32::try_from(bytes.len()).map_err(|_| zip_err_msg("entry exceeds 4GiB"))?;
            (fl, 8, crc32fast::hash(bytes), ulen, owned.as_slice())
        } else {
            let raw = archive.payload(entry)?;
            let ulen = u32::try_from(entry.uncomp_size).map_err(|_| zip_err_msg("entry exceeds 4GiB"))?;
            (entry.flags & !0x0008, entry.method, entry.crc32, ulen, raw)
        };
        let comp_len = u32::try_from(payload.len()).map_err(|_| zip_err_msg("compressed entry exceeds 4GiB"))?;

        out.extend_from_slice(b"PK\x03\x04");
        push_u16(&mut out, 20);
        push_u16(&mut out, flags);
        push_u16(&mut out, method);
        push_u16(&mut out, entry.mod_time);
        push_u16(&mut out, entry.mod_date);
        push_u32(&mut out, crc);
        push_u32(&mut out, comp_len);
        push_u32(&mut out, uncomp_len);
        push_u16(&mut out, name_len);
        push_u16(&mut out, 0);
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(payload);

        cd.extend_from_slice(b"PK\x01\x02");
        push_u16(&mut cd, 20);
        push_u16(&mut cd, 20);
        push_u16(&mut cd, flags);
        push_u16(&mut cd, method);
        push_u16(&mut cd, entry.mod_time);
        push_u16(&mut cd, entry.mod_date);
        push_u32(&mut cd, crc);
        push_u32(&mut cd, comp_len);
        push_u32(&mut cd, uncomp_len);
        push_u16(&mut cd, name_len);
        push_u16(&mut cd, 0);
        push_u16(&mut cd, 0);
        push_u16(&mut cd, 0);
        push_u16(&mut cd, 0);
        push_u32(&mut cd, entry.ext_attr);
        push_u32(&mut cd, local_off);
        cd.extend_from_slice(name_bytes);
    }
    let cd_offset = u32::try_from(out.len()).map_err(|_| zip_err_msg("output zip exceeds 4GiB"))?;
    let cd_size = u32::try_from(cd.len()).map_err(|_| zip_err_msg("central directory exceeds 4GiB"))?;
    let count = u16::try_from(archive.entries.len()).map_err(|_| zip_err_msg("too many zip entries"))?;
    out.extend_from_slice(&cd);
    out.extend_from_slice(b"PK\x05\x06");
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, count);
    push_u16(&mut out, count);
    push_u32(&mut out, cd_size);
    push_u32(&mut out, cd_offset);
    push_u16(&mut out, 0);
    Ok(out)
}

struct OrigParaAction { orig_text: String, final_text: Option<String>, inserts_after: Vec<String> }

impl OrigParaAction {
    fn is_unchanged(&self) -> bool { self.final_text.as_deref() == Some(self.orig_text.as_str()) }
}

fn has_para_break(s: &str) -> bool {
    let mut it = s.split('\n').skip(1).peekable();
    std::iter::from_fn(|| it.next().filter(|_| it.peek().is_some())).any(|p| p.trim().is_empty())
}

fn build_paragraph_plan(tape: &DocumentTape, decisions: &[Decision], pending: PendingPolicy) -> (Vec<String>, Vec<OrigParaAction>) {
    let orig_spans = split_paragraphs(&tape.orig);
    let (mut out_paras, mut last_orig) = (Vec::<(Option<usize>, Option<usize>, String)>::with_capacity(orig_spans.len()), None);

    walk_resolved(tape, decisions, pending, |gap, text, orig_para| {
        if let Some(t) = text.filter(|t| !t.is_empty()) {
            let starts_new = out_paras.is_empty() || has_para_break(gap);
            let mut emit = |new_p: bool, piece: &str, owner: Option<usize>, anchor: Option<usize>| {
                if new_p { out_paras.push((owner, anchor, piece.to_string())); }
                else {
                    let cur = out_paras.last_mut().unwrap();
                    cur.2.push_str(gap);
                    cur.2.push_str(piece);
                    if cur.0.is_none() { cur.0 = owner; }
                }
            };
            if !has_para_break(t) {
                emit(starts_new, t, orig_para, last_orig);
            } else {
                let norm = normalize(t);
                for (idx, (a, b)) in split_paragraphs(&norm).into_iter().enumerate() {
                    let (np, ow, an) = if idx == 0 { (starts_new, orig_para, last_orig) } else { (true, None, orig_para.or(last_orig)) };
                    emit(np, &norm[a..b], ow, an);
                }
            }
        }
        if orig_para.is_some() { last_orig = orig_para; }
        !out_paras.is_empty()
    });

    let mut entries: Vec<_> = orig_spans.into_iter()
        .map(|(s, e)| OrigParaAction { orig_text: tape.orig[s..e].trim().to_string(), final_text: None, inserts_after: Vec::new() })
        .collect();
    let (mut leading, mut last_slot) = (Vec::new(), None::<usize>);

    for (owner, anchor_after, text) in out_paras {
        let clean = text.trim();
        if clean.is_empty() { continue; }
        let clean = clean.to_string();
        if let Some(p) = owner.filter(|&p| {
            p < entries.len() && entries[p].final_text.is_none() && entries[p].inserts_after.is_empty() && last_slot.is_none_or(|lp| p > lp)
        }) {
            (entries[p].final_text, last_slot) = (Some(clean), Some(p));
        } else if let Some(a) = match owner {
            Some(p) => (!entries.is_empty()).then(|| last_slot.map_or(p, |lp| lp.max(p)).min(entries.len() - 1)),
            None => anchor_after.into_iter().chain(last_slot).max().filter(|&a| a < entries.len()),
        } {
            entries[a].inserts_after.push(clean);
            last_slot = Some(a);
        } else {
            leading.push(clean);
        }
    }
    (leading, entries)
}

enum PreservedChild { RawSpan(Span), WrappedRun { rpr: Option<Span>, inner: Vec<Span> } }

#[derive(Default)]
struct ParaNode {
    raw_slot: usize, outer: Span, inner: Span, in_table_cell: bool, has_sect_pr: bool, non_empty_idx: Option<usize>,
    ppr_span: Option<Span>, first_text_rpr: Option<Span>, leading_anchors: Vec<Span>, preserved: Vec<PreservedChild>, nested: Vec<ParaNode>,
}

#[derive(Default)]
struct RunState { start: usize, rpr: Option<Span>, has_text: bool, has_note_ref: bool, non_text: Vec<Span>, open: Option<(usize, bool)> }

#[derive(Default)]
enum ParaChild {
    #[default]
    None,
    Ppr { start: usize, close_depth: usize },
    Run { state: RunState, close_depth: usize },
    Raw { start: usize, close_depth: usize, leading: bool },
    Other { start: usize, nested_before: usize, close_depth: usize },
}

impl ParaChild {
    fn close_depth(&self) -> Option<usize> {
        match *self {
            Self::None => None,
            Self::Ppr { close_depth, .. } | Self::Run { close_depth, .. }
                | Self::Raw { close_depth, .. } | Self::Other { close_depth, .. } => Some(close_depth),
        }
    }
}

#[derive(Default)]
struct ParaBuilder { node: ParaNode, depth: usize, seen_text_run: bool, child: ParaChild }

struct DocTree { body: Option<Span>, top_level_paras: Vec<ParaNode>, non_empty_texts: Vec<String>, context: ParagraphContext, max_rev_id: u64 }

fn assign_non_empty_indices(nodes: &mut [ParaNode], slot_to_idx: &[Option<usize>]) {
    for node in nodes {
        node.non_empty_idx = slot_to_idx[node.raw_slot];
        assign_non_empty_indices(&mut node.nested, slot_to_idx);
    }
}

fn is_word_toc_style(val: &str) -> bool {
    let low = val.trim().to_ascii_lowercase();
    matches!(low.as_str(), "toc" | "tocheading" | "toc heading")
        || low.strip_prefix("toc").is_some_and(|rest| {
            let r = rest.trim_start();
            !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())
        })
}

fn is_toc_field_instr(instr: &str) -> bool {
    instr.trim_start().strip_prefix("TOC")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == '\\'))
}

fn parse_doc_tree(xml: &[u8], full: bool) -> Result<DocTree, CoreError> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::with_capacity(4096);
    let (mut is_tc_stack, mut para_stack, mut top_level_paras, mut raw_texts, mut raw_toc) =
        (Vec::new(), Vec::<ParaBuilder>::new(), Vec::new(), Vec::<String>::new(), Vec::<bool>::new());
    let mut raw_plain = Vec::new();
    // Recognize only the ordinary Word document/body/p/r/t path. A table,
    // field, styled run, equation or unknown wrapper invalidates the proof.
    let mut plain_path = Vec::<bool>::new();
    let (mut sdt_toc_stack, mut fld_toc_stack, mut alt_stack) = (Vec::<bool>::new(), Vec::<bool>::new(), Vec::<bool>::new());
    let (mut in_text, mut in_instr, mut del_depth, mut math_depth, mut skip_alt_depth, mut max_rev_id, mut body) =
        (false, false, 0usize, 0usize, 0usize, 0u64, None);

    loop {
        let ev_start = if full { reader.buffer_position() as usize } else { 0 };
        let event = reader.read_event_into(&mut buf).map_err(xml_err)?;
        let ev_end = if full { reader.buffer_position() as usize } else { 0 };

        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(event, Event::Empty(_));
                let ln = e.local_name();
                let local = ln.as_ref();
                if full {
                    if local == b"body" {
                        if !empty && body.is_none_or(|(s, e)| s < e) { body = Some((ev_end, ev_end)); }
                        else if empty && body.is_none() { body = Some((ev_start, ev_end)); }
                    } else if is_rev_id_tag(local) {
                        update_max_rev_id(e, &mut max_rev_id);
                    }
                }
                let plain_node = plain_path.last().copied().unwrap_or(true) && match (plain_path.len(), e.name().as_ref()) {
                    (0, b"w:document") => e.attributes().flatten().any(|a|
                        a.key.as_ref() == b"xmlns:w" && a.value.as_ref() == b"http://schemas.openxmlformats.org/wordprocessingml/2006/main"),
                    (1, b"w:body") | (2, b"w:p") | (3, b"w:r") | (4, b"w:t") => true,
                    _ => false,
                };
                if let Some(pb) = para_stack.last() {
                    raw_plain[pb.node.raw_slot] &= plain_node;
                }
                if !empty {
                    plain_path.push(plain_node);
                }
                if skip_alt_depth > 0 {
                    if !empty {
                        skip_alt_depth += 1;
                        if full {
                            if let Some(pb) = para_stack.last_mut() { pb.depth += 1; }
                            is_tc_stack.push(false);
                        }
                    }
                    buf.clear();
                    continue;
                }
                if local == b"AlternateContent" && !empty {
                    alt_stack.push(false);
                } else if local == b"Choice" {
                    if let Some(chosen) = alt_stack.last_mut() {
                        if *chosen {
                            if !empty {
                                skip_alt_depth = 1;
                                if full {
                                    if let Some(pb) = para_stack.last_mut() { pb.depth += 1; }
                                    is_tc_stack.push(false);
                                }
                            }
                            buf.clear();
                            continue;
                        }
                        *chosen = true;
                    }
                } else if local == b"Fallback" && alt_stack.last() == Some(&true) {
                    if !empty {
                        skip_alt_depth = 1;
                        if full {
                            if let Some(pb) = para_stack.last_mut() { pb.depth += 1; }
                            is_tc_stack.push(false);
                        }
                    }
                    buf.clear();
                    continue;
                }
                if !empty && local == b"sdt" {
                    sdt_toc_stack.push(false);
                } else if local == b"docPartGallery" {
                    if let Some(slot) = sdt_toc_stack.last_mut() {
                        if attr_val(e, b"val").is_some_and(|v| std::str::from_utf8(&v).unwrap_or("").eq_ignore_ascii_case("Table of Contents")) {
                            *slot = true;
                        }
                    }
                } else if !empty && local == b"fldSimple" {
                    let is_toc = attr_val(e, b"instr").is_some_and(|v| is_toc_field_instr(std::str::from_utf8(&v).unwrap_or("")));
                    fld_toc_stack.push(is_toc);
                } else if local == b"fldChar" && del_depth == 0 {
                    if let Some(v) = attr_val(e, b"fldCharType") {
                        match v.as_ref() {
                            b"begin" => fld_toc_stack.push(false),
                            b"end" => { fld_toc_stack.pop(); }
                            _ => {}
                        }
                    }
                }
                if !empty && local == b"p" && del_depth == 0 {
                    let raw_slot = raw_texts.len();
                    raw_plain.push(plain_node && fld_toc_stack.is_empty());
                    raw_texts.push(String::new());
                    raw_toc.push(sdt_toc_stack.iter().any(|&x| x) || fld_toc_stack.iter().any(|&x| x));
                    para_stack.push(ParaBuilder {
                        node: ParaNode {
                            raw_slot,
                            outer: (ev_start, 0),
                            inner: (ev_end, 0),
                            in_table_cell: full && is_tc_stack.last().copied().unwrap_or(false),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                } else {
                    if let Some(pb) = para_stack.last_mut() {
                        if full {
                            if del_depth == 0 {
                                match &mut pb.child {
                                    ParaChild::None => match local {
                                        b"pPr" if pb.depth == 0 && pb.node.ppr_span.is_none() => {
                                            if empty { pb.node.ppr_span = Some((ev_start, ev_end)); }
                                            else { pb.child = ParaChild::Ppr { start: ev_start, close_depth: pb.depth + 1 }; }
                                        }
                                        b"r" if !empty => {
                                            pb.child = ParaChild::Run { state: RunState { start: ev_start, ..Default::default() }, close_depth: pb.depth + 1 };
                                        }
                                        b"commentRangeStart" | b"bookmarkStart" => {
                                            if empty { pb.node.leading_anchors.push((ev_start, ev_end)); }
                                            else { pb.child = ParaChild::Raw { start: ev_start, close_depth: pb.depth + 1, leading: true }; }
                                        }
                                        b"commentRangeEnd" | b"bookmarkEnd" | b"oMath" | b"oMathPara" | b"AlternateContent" => {
                                            if empty { pb.node.preserved.push(PreservedChild::RawSpan((ev_start, ev_end))); }
                                            else { pb.child = ParaChild::Raw { start: ev_start, close_depth: pb.depth + 1, leading: false }; }
                                        }
                                        b"ins" | b"moveTo" | b"hyperlink" | b"sdt" | b"sdtContent" | b"smartTag" | b"customXml"
                                            | b"del" | b"moveFrom" | b"delText" => {}
                                        _ if !empty => {
                                            pb.child = ParaChild::Other { start: ev_start, nested_before: pb.node.nested.len(), close_depth: pb.depth + 1 };
                                        }
                                        _ => {}
                                    },
                                    ParaChild::Ppr { .. } => {
                                        if local == b"sectPr" { pb.node.has_sect_pr = true; }
                                    }
                                    ParaChild::Run { state: run, close_depth } if pb.depth == *close_depth => {
                                        if local == b"rPr" && run.rpr.is_none() {
                                            if empty { run.rpr = Some((ev_start, ev_end)); } else { run.open = Some((ev_start, true)); }
                                        } else if matches!(local, b"t" | b"tab" | b"br" | b"cr" | b"delText" | b"noBreakHyphen") {
                                            run.has_text = true;
                                        } else if matches!(
                                            local,
                                            b"drawing" | b"pict" | b"object" | b"AlternateContent"
                                                | b"footnoteReference" | b"endnoteReference"
                                                | b"footnoteRef" | b"endnoteRef" | b"commentReference"
                                                | b"fldChar" | b"instrText" | b"sym"
                                        ) {
                                            if matches!(local, b"footnoteRef" | b"endnoteRef") { run.has_note_ref = true; }
                                            if empty { run.non_text.push((ev_start, ev_end)); } else { run.open = Some((ev_start, false)); }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            if !empty { pb.depth += 1; }
                        }
                        if empty && del_depth == 0 && math_depth == 0 {
                            match local {
                                b"tab" => raw_texts[pb.node.raw_slot].push('\t'),
                                b"br" | b"cr" => raw_texts[pb.node.raw_slot].push('\n'),
                                b"noBreakHyphen" => raw_texts[pb.node.raw_slot].push('-'),
                                b"pStyle" if attr_val(e, b"val").is_some_and(|v| is_word_toc_style(std::str::from_utf8(&v).unwrap_or(""))) => raw_toc[pb.node.raw_slot] = true,
                                _ => {}
                            }
                        }
                    }
                    if !empty {
                        match local {
                            b"oMath" | b"oMathPara" => math_depth += 1,
                            b"t" if del_depth == 0 && math_depth == 0 => in_text = true,
                            b"instrText" if del_depth == 0 && math_depth == 0 => in_instr = true,
                            b"del" | b"delText" | b"moveFrom" => del_depth += 1,
                            _ => {}
                        }
                    }
                }
                if full && !empty {
                    let inherit = is_tc_stack.last().copied().unwrap_or(false)
                        && matches!(local, b"sdt" | b"sdtContent" | b"customXml" | b"smartTag");
                    is_tc_stack.push(inherit || matches!(local, b"tc" | b"txbxContent" | b"hdr" | b"ftr" | b"footnote" | b"endnote"));
                }
            }
            Event::Text(ref e) if (in_text || in_instr) && del_depth == 0 && skip_alt_depth == 0 => if let Some(pb) = para_stack.last() {
                if in_instr {
                    let txt = e.unescape().map_err(xml_err)?;
                    if is_toc_field_instr(&txt) {
                        if let Some(slot) = fld_toc_stack.last_mut() { *slot = true; }
                        raw_toc[pb.node.raw_slot] = true;
                    }
                } else {
                    raw_texts[pb.node.raw_slot].push_str(&e.unescape().map_err(xml_err)?);
                }
            },
            Event::End(ref e) => {
                let ln = e.local_name();
                let local = ln.as_ref();
                plain_path.pop();
                if skip_alt_depth > 0 {
                    skip_alt_depth -= 1;
                    if full {
                        is_tc_stack.pop();
                        if let Some(pb) = para_stack.last_mut() { pb.depth = pb.depth.saturating_sub(1); }
                    }
                    buf.clear();
                    continue;
                }
                if local == b"AlternateContent" { alt_stack.pop(); }
                else if local == b"sdt" { sdt_toc_stack.pop(); }
                else if local == b"fldSimple" { fld_toc_stack.pop(); }
                if full { is_tc_stack.pop(); }
                if local == b"p" && del_depth == 0 {
                    if let Some(mut pb) = para_stack.pop() {
                        if full {
                            (pb.node.inner.1, pb.node.outer.1) = (ev_start, ev_end);
                            match para_stack.last_mut() {
                                Some(parent) => parent.node.nested.push(pb.node),
                                None => top_level_paras.push(pb.node),
                            }
                        }
                    }
                } else {
                    match local {
                        b"oMath" | b"oMathPara" => math_depth = math_depth.saturating_sub(1),
                        b"t" => in_text = false,
                        b"instrText" => in_instr = false,
                        b"del" | b"delText" | b"moveFrom" => del_depth = del_depth.saturating_sub(1),
                        _ => {}
                    }
                    if let Some(pb) = para_stack.last_mut().filter(|_| full) {
                        if let ParaChild::Run { state: run, close_depth } = &mut pb.child {
                            if pb.depth == *close_depth + 1 {
                                if let Some((s, is_rpr)) = run.open.take() {
                                    if is_rpr { run.rpr = Some((s, ev_end)); } else { run.non_text.push((s, ev_end)); }
                                }
                            }
                        }
                        if pb.child.close_depth() == Some(pb.depth) {
                            match std::mem::take(&mut pb.child) {
                                ParaChild::Ppr { start, .. } => pb.node.ppr_span = Some((start, ev_end)),
                                ParaChild::Run { state: run, .. } => {
                                    if !run.non_text.is_empty() {
                                        if !run.has_text && run.has_note_ref && !pb.seen_text_run && run.non_text.len() == 1 {
                                            pb.node.leading_anchors.push((run.start, ev_end));
                                        } else {
                                            pb.node.preserved.push(if !run.has_text {
                                                PreservedChild::RawSpan((run.start, ev_end))
                                            } else {
                                                PreservedChild::WrappedRun { rpr: run.rpr, inner: run.non_text }
                                            });
                                        }
                                    }
                                    if run.has_text && !pb.seen_text_run {
                                        (pb.seen_text_run, pb.node.first_text_rpr) = (true, run.rpr);
                                    }
                                }
                                ParaChild::Raw { start, leading, .. } => {
                                    if leading { pb.node.leading_anchors.push((start, ev_end)); }
                                    else { pb.node.preserved.push(PreservedChild::RawSpan((start, ev_end))); }
                                }
                                ParaChild::Other { start, nested_before, .. } if pb.node.nested.len() > nested_before => {
                                    pb.node.preserved.push(PreservedChild::RawSpan((start, ev_end)));
                                }
                                _ => {}
                            }
                        }
                        pb.depth = pb.depth.saturating_sub(1);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }

    let (mut non_empty_texts, mut toc_indices, mut slot_to_idx) = (Vec::with_capacity(raw_texts.len()), BTreeSet::new(), vec![None; if full { raw_texts.len() } else { 0 }]);
    let mut plain = BTreeSet::new();
    let mut aligned = true;
    for (slot, raw) in raw_texts.into_iter().enumerate() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let idx = non_empty_texts.len();
            if full { slot_to_idx[slot] = Some(idx); }
            aligned &= !trimmed.contains(['\n', '\r']);
            if aligned && raw_plain[slot] && trimmed == raw { plain.insert(idx); }
            if raw_toc[slot] { toc_indices.insert(idx); }
            non_empty_texts.push(if trimmed.len() == raw.len() { raw } else { trimmed.to_string() });
        }
    }
    if full { assign_non_empty_indices(&mut top_level_paras, &slot_to_idx); }
    Ok(DocTree { body, top_level_paras, non_empty_texts, context: ParagraphContext { toc: toc_indices, plain: Some(plain) }, max_rev_id })
}

fn map_plan_to_xml_actions(non_empty_texts: &[String], orig_entries: Vec<OrigParaAction>) -> Result<Vec<OrigParaAction>, CoreError> {
    let mut xml_actions = Vec::with_capacity(non_empty_texts.len());
    let mut logical = orig_entries.into_iter();
    let missing = || CoreError::DocxXml("original docx paragraph count does not match tape".into());

    for raw in non_empty_texts {
        let norm_raw = normalize(raw);
        let sub_count = split_paragraphs(&norm_raw).len().max(1);
        if sub_count == 1 {
            xml_actions.push(logical.next().ok_or_else(missing)?);
            continue;
        }
        let group: Vec<_> = (0..sub_count).map(|_| logical.next().ok_or_else(missing)).collect::<Result<_, _>>()?;
        if group.iter().all(|a| a.is_unchanged() && a.inserts_after.is_empty()) {
            xml_actions.push(OrigParaAction { orig_text: norm_raw.clone(), final_text: Some(norm_raw), inserts_after: Vec::new() });
        } else {
            let mut it = group.into_iter().flat_map(|a| a.final_text.into_iter().chain(a.inserts_after));
            xml_actions.push(OrigParaAction { orig_text: norm_raw, final_text: it.next(), inserts_after: it.collect() });
        }
    }
    if logical.next().is_some() {
        return Err(CoreError::DocxXml("tape has more original paragraphs than word/document.xml".into()));
    }
    Ok(xml_actions)
}

fn patch_document_xml(xml: &[u8], tape: &DocumentTape, decisions: &[Decision], pending: PendingPolicy, author: Option<&str>) -> Result<Vec<u8>, CoreError> {
    let tree = parse_doc_tree(xml, true)?;
    if normalize(&tree.non_empty_texts.join("\n\n")) != tape.orig {
        return Err(CoreError::DocxXml("word/document.xml text does not match tape.orig".into()));
    }
    let (leading, orig_entries) = build_paragraph_plan(tape, decisions, pending);
    let xml_actions = map_plan_to_xml_actions(&tree.non_empty_texts, orig_entries)?;
    let mut ctx = EmitCtx { xml, actions: &xml_actions, author, next_rev_id: tree.max_rev_id + 1 };
    let mut out = Vec::with_capacity(xml.len() + 1024);

    let (b_start, b_end) = tree.body.ok_or_else(|| CoreError::DocxXml("word/document.xml is missing <w:body>".into()))?;
    out.extend_from_slice(&xml[..b_start]);
    if b_start < b_end {
        if leading.is_empty() { out.extend_from_slice(&xml[b_start..b_end]); }
        else { out.extend_from_slice(b"<w:body>"); ctx.emit_new_paras(&mut out, &leading); out.extend_from_slice(b"</w:body>"); }
        out.extend_from_slice(&xml[b_end..]);
        return Ok(out);
    }
    ctx.emit_new_paras(&mut out, &leading);

    let mut cursor = b_end;
    for node in &tree.top_level_paras {
        if node.outer.0 < cursor {
            return Err(CoreError::DocxXml("overlapping top-level paragraphs in word/document.xml".into()));
        }
        out.extend_from_slice(&xml[cursor..node.outer.0]);
        ctx.emit_para(&mut out, node);
        cursor = node.outer.1;
    }
    out.extend_from_slice(&xml[cursor..]);
    Ok(out)
}

struct EmitCtx<'a> { xml: &'a [u8], actions: &'a [OrigParaAction], author: Option<&'a str>, next_rev_id: u64 }

impl<'a> EmitCtx<'a> {
    fn subtree_unchanged(&self, node: &ParaNode) -> bool {
        node.non_empty_idx.is_none_or(|i| self.actions[i].is_unchanged() && self.actions[i].inserts_after.is_empty())
            && node.nested.iter().all(|c| self.subtree_unchanged(c))
    }

    fn subtree_survives(&self, node: &ParaNode) -> bool {
        !node.preserved.is_empty()
            || !node.leading_anchors.is_empty()
            || node.has_sect_pr
            || node.non_empty_idx.is_some_and(|i| {
                self.actions[i].final_text.is_some() || !self.actions[i].inserts_after.is_empty() || self.author.is_some()
            })
            || node.nested.iter().any(|c| self.subtree_survives(c))
    }

    fn emit_tracked(&mut self, out: &mut Vec<u8>, author_esc: &str, is_ins: bool, rpr: Option<&[u8]>, text: &str) {
        let (open_op, close_op, open_t, close_t): (&[u8], &[u8], &[u8], &[u8]) = if is_ins {
            (b"<w:ins w:id=\"", b"</w:ins>", b"<w:t xml:space=\"preserve\">", b"</w:t>")
        } else {
            (b"<w:del w:id=\"", b"</w:del>", b"<w:delText xml:space=\"preserve\">", b"</w:delText>")
        };
        let id = self.next_rev_id;
        self.next_rev_id += 1;
        out.extend_from_slice(open_op);
        push_u64(out, id);
        out.extend_from_slice(b"\" w:author=\"");
        out.extend_from_slice(author_esc.as_bytes());
        out.extend_from_slice(b"\" w:date=\"");
        out.extend_from_slice(TRACKED_CHANGE_DATE.as_bytes());
        out.extend_from_slice(b"\">");
        emit_run(out, rpr, text, open_t, close_t);
        out.extend_from_slice(close_op);
    }

    fn emit_span(&mut self, out: &mut Vec<u8>, (start, end): Span, nested: &[ParaNode], pending: &mut Option<&[String]>) {
        let mut cursor = start;
        for child in nested.iter().filter(|c| c.outer.0 >= start && c.outer.1 <= end) {
            out.extend_from_slice(&self.xml[cursor..child.outer.0]);
            if let Some(inserts) = pending.take() { self.emit_new_paras(out, inserts); }
            self.emit_para(out, child);
            cursor = child.outer.1;
        }
        out.extend_from_slice(&self.xml[cursor..end]);
    }

    fn emit_para(&mut self, out: &mut Vec<u8>, node: &ParaNode) {
        if self.subtree_unchanged(node) {
            out.extend_from_slice(&self.xml[node.outer.0..node.outer.1]);
            return;
        }
        let Some(idx) = node.non_empty_idx else {
            self.emit_span(out, node.outer, &node.nested, &mut None);
            return;
        };
        let act = &self.actions[idx];
        let mut pending = (!act.inserts_after.is_empty()).then_some(act.inserts_after.as_slice());

        if act.is_unchanged() {
            self.emit_span(out, node.outer, &node.nested, &mut pending);
            if let Some(inserts) = pending.take() { self.emit_new_paras(out, inserts); }
            return;
        }
        if act.final_text.is_none()
            && self.author.is_none()
            && node.preserved.is_empty()
            && node.leading_anchors.is_empty()
            && !node.has_sect_pr
            && !node.nested.iter().any(|c| self.subtree_survives(c))
        {
            if let Some(inserts) = pending.take() { self.emit_new_paras(out, inserts); }
            else if node.in_table_cell { out.extend_from_slice(b"<w:p/>"); }
            return;
        }

        let rpr = node.first_text_rpr.map(|(s, e)| &self.xml[s..e]);
        out.extend_from_slice(&self.xml[node.outer.0..node.inner.0]);
        if let Some((ps, pe)) = node.ppr_span { out.extend_from_slice(&self.xml[ps..pe]); }
        for &(ls, le) in &node.leading_anchors { out.extend_from_slice(&self.xml[ls..le]); }
        match (&act.final_text, self.author) {
            (None, Some(author)) => self.emit_tracked(out, author, false, rpr, &act.orig_text),
            (None, None) => {}
            (Some(ft), None) => emit_run(out, rpr, ft, b"<w:t xml:space=\"preserve\">", b"</w:t>"),
            (Some(ft), Some(author)) => {
                let mut cur = 0usize;
                for d in extract_atomic_deltas(&act.orig_text, ft) {
                    if d.rev_start > cur { emit_run(out, rpr, &ft[cur..d.rev_start], b"<w:t xml:space=\"preserve\">", b"</w:t>"); }
                    if d.orig_end > d.orig_start { self.emit_tracked(out, author, false, rpr, &act.orig_text[d.orig_start..d.orig_end]); }
                    if d.rev_end > d.rev_start { self.emit_tracked(out, author, true, rpr, &ft[d.rev_start..d.rev_end]); }
                    cur = d.rev_end;
                }
                if cur < ft.len() { emit_run(out, rpr, &ft[cur..], b"<w:t xml:space=\"preserve\">", b"</w:t>"); }
            }
        }
        for pc in &node.preserved {
            match pc {
                PreservedChild::RawSpan(sp) => self.emit_span(out, *sp, &node.nested, &mut pending),
                PreservedChild::WrappedRun { rpr, inner } => {
                    out.extend_from_slice(b"<w:r>");
                    if let Some((rs, re)) = rpr { out.extend_from_slice(&self.xml[*rs..*re]); }
                    for &sp in inner { self.emit_span(out, sp, &node.nested, &mut pending); }
                    out.extend_from_slice(b"</w:r>");
                }
            }
        }
        out.extend_from_slice(&self.xml[node.inner.1..node.outer.1]);
        if let Some(inserts) = pending.take() { self.emit_new_paras(out, inserts); }
    }

    fn emit_new_paras(&mut self, out: &mut Vec<u8>, texts: &[String]) {
        for text in texts {
            out.extend_from_slice(b"<w:p>");
            if let Some(author) = self.author { self.emit_tracked(out, author, true, None, text); }
            else { emit_run(out, None, text, b"<w:t xml:space=\"preserve\">", b"</w:t>"); }
            out.extend_from_slice(b"</w:p>");
        }
    }
}

fn emit_run(out: &mut Vec<u8>, rpr: Option<&[u8]>, text: &str, open_t: &[u8], close_t: &[u8]) {
    if text.is_empty() { return; }
    out.extend_from_slice(b"<w:r>");
    if let Some(r) = rpr { out.extend_from_slice(r); }
    for (i, part) in text.split('\n').enumerate() {
        if i > 0 { out.extend_from_slice(b"<w:br/>"); }
        for (j, seg) in part.split('\t').enumerate() {
            if j > 0 { out.extend_from_slice(b"<w:tab/>"); }
            for chunk in seg.split('\r').filter(|c| !c.is_empty()) {
                out.extend_from_slice(open_t);
                let (b, mut last) = (chunk.as_bytes(), 0);
                for (k, &ch) in b.iter().enumerate() {
                    let rep: &[u8] = match ch { b'&' => b"&amp;", b'<' => b"&lt;", b'>' => b"&gt;", _ => continue };
                    out.extend_from_slice(&b[last..k]);
                    out.extend_from_slice(rep);
                    last = k + 1;
                }
                out.extend_from_slice(&b[last..]);
                out.extend_from_slice(close_t);
            }
        }
    }
    out.extend_from_slice(b"</w:r>");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_tape;
    use std::io::{Cursor, Read, Write};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipArchive, ZipWriter};

    fn make_docx(doc_xml: &str, extra_parts: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut buf);
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zw.start_file("word/document.xml", opts).unwrap();
            zw.write_all(doc_xml.as_bytes()).unwrap();
            for &(name, content) in extra_parts {
                zw.start_file(name, opts).unwrap();
                zw.write_all(content.as_bytes()).unwrap();
            }
            zw.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn xml_patch_clean_and_tracked_preserves_styles_tables_footnotes_and_nested_textbox() {
        let xml = concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
            r#"<w:body>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">第一章</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:t xml:space="preserve">样本共412例。</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:p>"#,
            r#"<w:p><w:r><w:t xml:space="preserve">外层开头，</w:t></w:r><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t xml:space="preserve">框内412。</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r><w:r><w:t xml:space="preserve">外层结尾。</w:t></w:r></w:p>"#,
            r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t xml:space="preserve">单元格旧值</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:sectPr/></w:body></w:document>"#,
        );
        let footnotes = r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:id="1"><w:p><w:r><w:t>注1</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
        let orig_docx = make_docx(xml, &[("word/footnotes.xml", footnotes)]);

        let orig_text = extract_docx_text(&orig_docx).unwrap();
        assert_eq!(orig_text, "第一章\n\n样本共412例。\n\n外层开头，外层结尾。\n\n框内412。\n\n单元格旧值");

        let rev_text = "前置段落。\n\n第一章\n\n样本共421例 & 补充。\n\n外层开头，外层结尾。\n\n框内421。\n\n尾随段落。";
        let tape = build_tape(&orig_text, rev_text);

        let all_reject = vec![Decision::Rejected; tape.changes.len()];
        let reject_docx =
            patch_docx_clean(&orig_docx, &tape, &all_reject, PendingPolicy::Original).unwrap();
        assert_eq!(extract_docx_text(&reject_docx).unwrap(), orig_text);

        let all_accept = vec![Decision::Accepted; tape.changes.len()];
        let clean_docx =
            patch_docx_clean(&orig_docx, &tape, &all_accept, PendingPolicy::Revised).unwrap();
        assert_eq!(extract_docx_text(&clean_docx).unwrap(), rev_text);

        let tracked_docx = patch_docx_tracked(
            &orig_docx,
            &tape,
            &all_accept,
            PendingPolicy::Revised,
            "Reviewer <A&B>",
        )
        .unwrap();
        assert_eq!(extract_docx_text(&tracked_docx).unwrap(), rev_text);

        let mut zf = ZipArchive::new(Cursor::new(&tracked_docx)).unwrap();
        let mut fn_out = String::new();
        zf.by_name("word/footnotes.xml").unwrap().read_to_string(&mut fn_out).unwrap();
        assert_eq!(fn_out, footnotes);

        let mut doc_out = String::new();
        zf.by_name("word/document.xml").unwrap().read_to_string(&mut doc_out).unwrap();
        assert!(doc_out.contains(r#"<w:pStyle w:val="Heading1"/>"#));
        assert!(doc_out.contains(r#"<w:footnoteReference w:id="1"/>"#));
        assert!(doc_out.contains("Reviewer &lt;A&amp;B&gt;"));
        assert!(doc_out.contains("<w:ins "));
        assert!(doc_out.contains("<w:del "));
        assert!(doc_out.contains("<w:delText "));
        assert!(doc_out.contains("&amp;"));
    }

    #[test]
    fn preserves_comments_omml_math_and_zotero_fields_on_patched_paragraphs() {
        let xml = concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:body>"#,
            r#"<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>达标率为68.4%，尚不足以推断直接因果。</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r></w:p>"#,
            r#"<w:p><w:r><w:t>回归模型：</w:t></w:r><m:oMath><m:r><m:t>Y = bX + e</m:t></m:r></m:oMath><w:r><w:t>样本为68.4%。</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> ADDIN ZOTERO_ITEM CSL_CITATION {"id":"s1"} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>(Smith, 2024)</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t>结果68.4%。</w:t></w:r></w:p>"#,
            r#"</w:body></w:document>"#,
        );
        let comments = r#"<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:id="0" w:author="Advisor"><w:p><w:r><w:t>保留限定</w:t></w:r></w:p></w:comment></w:comments>"#;
        let orig_docx = make_docx(xml, &[("word/comments.xml", comments)]);
        let orig_text = extract_docx_text(&orig_docx).unwrap();
        assert!(!orig_text.contains("Y = bX + e"), "OMML equation text must not be flattened into plain paragraph text");
        let rev_text = orig_text.replace("68.4%", "74.2%");
        let tape = build_tape(&orig_text, &rev_text);
        let decisions = vec![Decision::Accepted; tape.changes.len()];
        let out_docx = patch_docx_clean(&orig_docx, &tape, &decisions, PendingPolicy::Original).unwrap();

        let mut zf = ZipArchive::new(Cursor::new(&out_docx)).unwrap();
        let mut doc_out = String::new();
        zf.by_name("word/document.xml").unwrap().read_to_string(&mut doc_out).unwrap();
        assert!(doc_out.contains(r#"<w:commentRangeStart w:id="0"/>"#), "commentRangeStart must survive patching");
        assert!(doc_out.contains(r#"<w:commentRangeEnd w:id="0"/>"#), "commentRangeEnd must survive patching");
        assert!(doc_out.contains(r#"<w:commentReference w:id="0"/>"#), "commentReference must survive patching");
        assert!(doc_out.contains(r#"<m:oMath><m:r><m:t>Y = bX + e</m:t></m:r></m:oMath>"#), "OMML equation must survive verbatim");
        assert!(doc_out.contains("ADDIN ZOTERO_ITEM CSL_CITATION"), "Zotero instrText must survive verbatim");
        assert!(doc_out.contains("74.2%"), "accepted edit must be written");
    }
}
