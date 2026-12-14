use crate::align::par_join;
use crate::merge::{walk_resolved, PendingPolicy};
use crate::model::{AlignKind, CoreError, Decision, DocumentTape, StructuralChange, StructuralPartKind};
use crate::risk::{extract_atomic_deltas, CompiledLexicon};
use crate::text::{normalize, split_paragraphs};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const MAX_DOCUMENT_XML_BYTES: u64 = 20 * 1024 * 1024;
const TRACKED_CHANGE_DATE: &str = "2026-01-01T00:00:00Z";
type Span = (usize, usize);

fn zip_err(e: impl Display) -> CoreError { CoreError::DocxZip(e.to_string()) }
fn xml_err(e: impl Display) -> CoreError { CoreError::DocxXml(e.to_string()) }

fn read_document_xml(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<Vec<u8>, CoreError> {
    let mut file = archive.by_name("word/document.xml").map_err(|e| CoreError::DocxZip(format!("missing word/document.xml: {e}")))?;
    if file.size() > MAX_DOCUMENT_XML_BYTES {
        return Err(CoreError::DocxTooLarge { size: file.size(), limit: MAX_DOCUMENT_XML_BYTES });
    }
    let mut xml = Vec::with_capacity(file.size() as usize);
    file.read_to_end(&mut xml).map_err(zip_err)?;
    Ok(xml)
}

#[derive(Default)]
pub(crate) struct ParagraphContext {
    pub toc: BTreeSet<usize>,
    // None denotes a plain text input. Word requires positive structural evidence.
    pub plain: Option<BTreeSet<usize>>,
}

pub(crate) fn extract_docx_text_and_toc(bytes: &[u8]) -> Result<(String, ParagraphContext), CoreError> {
    let xml = read_document_xml(&mut ZipArchive::new(Cursor::new(bytes)).map_err(zip_err)?)?;
    let tree = parse_doc_tree::<false>(&xml)?;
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

fn read_optional_part(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Option<Vec<u8>>, CoreError> {
    let Ok(mut file) = archive.by_name(name) else { return Ok(None); };
    if file.size() > MAX_DOCUMENT_XML_BYTES {
        return Err(CoreError::DocxTooLarge { size: file.size(), limit: MAX_DOCUMENT_XML_BYTES });
    }
    let mut buf = Vec::with_capacity(file.size() as usize);
    file.read_to_end(&mut buf).map_err(zip_err)?;
    Ok(Some(buf))
}

fn parse_note_entries(xml: &[u8], tag: &[u8]) -> Result<Vec<(String, Span, String)>, CoreError> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let (mut buf, mut out) = (Vec::with_capacity(2048), Vec::new());
    let (mut cur_id, mut cur_start, mut cur_skip, mut paras, mut cur_para) = (None::<String>, 0usize, false, Vec::<String>::new(), String::new());
    let (mut in_p, mut in_t, mut del_depth) = (false, false, 0usize);
    loop {
        let ev_start = reader.buffer_position() as usize;
        let event = reader.read_event_into(&mut buf).map_err(xml_err)?;
        let ev_end = reader.buffer_position() as usize;
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(event, Event::Empty(_));
                let ln = e.local_name();
                let local = ln.as_ref();
                if local == tag && !empty {
                    let (mut id, mut skip) = (String::new(), false);
                    for a in e.attributes().flatten() {
                        match a.key.local_name().as_ref() {
                            b"id" => id = std::str::from_utf8(&a.value).unwrap_or("").to_string(),
                            b"type" => skip = matches!(a.value.as_ref(), b"separator" | b"continuationSeparator" | b"continuationNotice"),
                            _ => {}
                        }
                    }
                    (cur_id, cur_start, cur_skip) = (Some(id), ev_start, skip);
                    paras.clear();
                    cur_para.clear();
                } else if cur_id.is_some() && !cur_skip {
                    if local == b"p" && !empty { in_p = true; cur_para.clear(); }
                    else if in_p && !empty && local == b"t" && del_depth == 0 { in_t = true; }
                    else if in_p && !empty && matches!(local, b"del" | b"delText") { del_depth += 1; }
                    else if in_p && empty && del_depth == 0 {
                        if local == b"tab" { cur_para.push('\t'); } else if matches!(local, b"br" | b"cr") { cur_para.push('\n'); }
                    }
                }
            }
            Event::Text(ref e) if in_t && del_depth == 0 => cur_para.push_str(&e.unescape().map_err(xml_err)?),
            Event::End(ref e) => {
                let ln = e.local_name();
                let local = ln.as_ref();
                if local == tag {
                    if let Some(id) = cur_id.take().filter(|id| !cur_skip && !id.is_empty()) {
                        let joined = normalize(&paras.join("\n"));
                        out.push((id, (cur_start, ev_end), joined.trim().to_string()));
                    }
                    (in_p, in_t, del_depth, cur_skip) = (false, false, 0, false);
                } else if cur_id.is_some() && !cur_skip {
                    if local == b"p" {
                        let t = cur_para.trim();
                        if !t.is_empty() { paras.push(t.to_string()); }
                        (in_p, in_t) = (false, false);
                    } else if local == b"t" { in_t = false; }
                    else if matches!(local, b"del" | b"delText") { del_depth = del_depth.saturating_sub(1); }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

fn patch_notes_xml(xml: &[u8], tag: &[u8], prefix: &str, approved: &BTreeMap<String, String>, author: Option<&str>) -> Result<Option<Vec<u8>>, CoreError> {
    let entries = parse_note_entries(xml, tag)?;
    let has_any = entries.iter().any(|(id, _, orig)| approved.get(&format!("{prefix}:{id}")).is_some_and(|next| next != orig));
    if !has_any { return Ok(None); }
    let (mut out, mut cursor) = (Vec::with_capacity(xml.len() + 256), 0usize);
    for (id, (ns, ne), orig) in entries {
        let Some(next) = approved.get(&format!("{prefix}:{id}")).filter(|n| *n != &orig) else { continue; };
        out.extend_from_slice(&xml[cursor..ns]);
        let slice = &xml[ns..ne];
        let tree = parse_doc_tree::<true>(slice)?;
        if tree.non_empty_texts.is_empty() {
            out.extend_from_slice(slice);
        } else {
            let mut lines = next.split('\n').map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let first = lines.next().unwrap_or_default();
            let rest: Vec<String> = lines.collect();
            let mut actions: Vec<OrigParaAction> = tree.non_empty_texts.iter().enumerate().map(|(i, t)| OrigParaAction {
                orig_text: t.clone(),
                final_text: if i == 0 { Some(first.clone()) } else { None },
                inserts_after: if i == 0 { rest.clone() } else { Vec::new() },
            }).collect();
            if actions[0].final_text.as_deref() == Some("") && actions[0].inserts_after.is_empty() { actions[0].final_text = None; }
            let mut ctx = EmitCtx { xml: slice, actions: &actions, author, next_rev_id: tree.max_rev_id + 1 };
            let mut ncur = 0usize;
            for node in &tree.top_level_paras {
                out.extend_from_slice(&slice[ncur..node.outer.0]);
                ctx.emit_para(&mut out, node);
                ncur = node.outer.1;
            }
            out.extend_from_slice(&slice[ncur..]);
        }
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

fn index_non_body_parts(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<BTreeMap<String, (StructuralPartKind, u64, u32)>, CoreError> {
    let mut map = BTreeMap::new();
    for idx in 0..archive.len() {
        let file = archive.by_index_raw(idx).map_err(zip_err)?;
        let Some(kind) = classify_non_body_part(file.name()) else { continue; };
        map.insert(file.name().to_string(), (kind, file.size(), file.crc32()));
    }
    Ok(map)
}

struct DocxStructureSide {
    footnotes: BTreeMap<String, String>,
    endnotes: BTreeMap<String, String>,
    parts: BTreeMap<String, (StructuralPartKind, u64, u32)>,
}

fn read_structure_side(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<DocxStructureSide, CoreError> {
    let read_notes = |a: &mut ZipArchive<Cursor<&[u8]>>, path, tag| -> Result<BTreeMap<String, String>, CoreError> {
        Ok(read_optional_part(a, path)?
            .map(|b| parse_note_entries(&b, tag)).transpose()?.unwrap_or_default()
            .into_iter().map(|(id, _, t)| (id, t)).collect())
    };
    let footnotes = read_notes(archive, "word/footnotes.xml", b"footnote")?;
    let endnotes = read_notes(archive, "word/endnotes.xml", b"endnote")?;
    let parts = index_non_body_parts(archive)?;
    Ok(DocxStructureSide { footnotes, endnotes, parts })
}

fn diff_structure_sides(orig: &DocxStructureSide, rev: &DocxStructureSide) -> Vec<StructuralChange> {
    let lex = CompiledLexicon::default_compiled();
    let mut out = Vec::new();
    for (om, rm, xml_path, prefix, kind) in [
        (&orig.footnotes, &rev.footnotes, "word/footnotes.xml", "footnote", StructuralPartKind::Footnote),
        (&orig.endnotes, &rev.endnotes, "word/endnotes.xml", "endnote", StructuralPartKind::Endnote),
    ] {
        let ids: BTreeSet<&String> = om.keys().chain(rm.keys()).collect();
        for id in ids {
            let (ot, rt) = (om.get(id).map(String::as_str).unwrap_or(""), rm.get(id).map(String::as_str).unwrap_or(""));
            if ot == rt { continue; }
            let ak = match (ot.is_empty(), rt.is_empty()) {
                (true, false) => AlignKind::Insert,
                (false, true) => AlignKind::Delete,
                _ => AlignKind::OneToOne,
            };
            let rk = lex.analyze_change(ot, rt, ak, &[]).primary_kind;
            out.push(StructuralChange {
                id: format!("{prefix}:{id}"), kind, part_name: format!("{xml_path}#{id}"),
                orig_text: ot.to_string(), rev_text: rt.to_string(),
                risk_kind: Some(rk), patchable: om.contains_key(id) && rm.contains_key(id),
            });
        }
    }
    let parts: BTreeSet<&String> = orig.parts.keys().chain(rev.parts.keys()).collect();
    for name in parts {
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
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(zip_err)?;
        let xml = read_document_xml(&mut archive)?;
        let tree = parse_doc_tree::<false>(&xml)?;
        let structure = read_structure_side(&mut archive)?;
        Ok((tree.non_empty_texts.join("\n\n"), tree.context, structure))
    };
    let (o, r) = par_join(|| extract_side(orig_docx), || extract_side(rev_docx));
    let ((orig_text, toc_o, so), (rev_text, toc_r, sr)) = (o?, r?);
    let structural = diff_structure_sides(&so, &sr);
    Ok((orig_text, toc_o, rev_text, toc_r, structural))
}

pub fn diff_docx_structure(orig_docx: &[u8], rev_docx: &[u8]) -> Result<Vec<StructuralChange>, CoreError> {
    let (o, r) = par_join(
        || read_structure_side(&mut ZipArchive::new(Cursor::new(orig_docx)).map_err(zip_err)?),
        || read_structure_side(&mut ZipArchive::new(Cursor::new(rev_docx)).map_err(zip_err)?),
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
    let mut archive = ZipArchive::new(Cursor::new(orig_docx)).map_err(zip_err)?;
    let patched_xml = patch_document_xml(&read_document_xml(&mut archive)?, tape, decisions, pending, author)?;
    let patched_fn = if approved_notes.keys().any(|k| k.starts_with("footnote:")) {
        read_optional_part(&mut archive, "word/footnotes.xml")?
            .and_then(|b| patch_notes_xml(&b, b"footnote", "footnote", approved_notes, author).transpose()).transpose()?
    } else { None };
    let patched_en = if approved_notes.keys().any(|k| k.starts_with("endnote:")) {
        read_optional_part(&mut archive, "word/endnotes.xml")?
            .and_then(|b| patch_notes_xml(&b, b"endnote", "endnote", approved_notes, author).transpose()).transpose()?
    } else { None };
    let mut zw = ZipWriter::new(Cursor::new(Vec::with_capacity(orig_docx.len() + 4096)));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for idx in 0..archive.len() {
        let file = archive.by_index(idx).map_err(zip_err)?;
        let replacement = match file.name() {
            "word/document.xml" => Some(patched_xml.as_slice()),
            "word/footnotes.xml" => patched_fn.as_deref(),
            "word/endnotes.xml" => patched_en.as_deref(),
            _ => None,
        };
        if let Some(bytes) = replacement {
            zw.start_file(file.name(), opts).map_err(zip_err)?;
            zw.write_all(bytes).map_err(zip_err)?;
        } else {
            zw.raw_copy_file(file).map_err(zip_err)?;
        }
    }
    Ok(zw.finish().map_err(zip_err)?.into_inner())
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
    raw_slot: usize, outer: Span, inner: Span, in_table_cell: bool, non_empty_idx: Option<usize>,
    ppr_span: Option<Span>, first_text_rpr: Option<Span>, leading_anchors: Vec<Span>, preserved: Vec<PreservedChild>, nested: Vec<ParaNode>,
}

#[derive(Default)]
struct RunState { start: usize, rpr: Option<Span>, has_text: bool, non_text: Vec<Span>, open: Option<(usize, bool)> }

#[derive(Default)]
enum ParaChild { #[default] None, Ppr(usize), Run(RunState), Raw(usize), Other(usize, usize) }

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

fn parse_doc_tree<const FULL: bool>(xml: &[u8]) -> Result<DocTree, CoreError> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::with_capacity(4096);
    let (mut is_tc_stack, mut para_stack, mut top_level_paras, mut raw_texts, mut raw_toc) =
        (Vec::new(), Vec::<ParaBuilder>::new(), Vec::new(), Vec::<String>::new(), Vec::<bool>::new());
    let mut raw_plain = Vec::new();
    // Recognize only the ordinary Word document/body/p/r/t path. A table,
    // field, styled run, equation or unknown wrapper invalidates the proof.
    let mut plain_path = Vec::<bool>::new();
    let (mut sdt_toc_stack, mut fld_toc_stack) = (Vec::<bool>::new(), Vec::<bool>::new());
    let (mut in_text, mut in_instr, mut del_depth, mut math_depth, mut max_rev_id, mut body) = (false, false, 0usize, 0usize, 0u64, None);

    loop {
        let ev_start = if FULL { reader.buffer_position() as usize } else { 0 };
        let event = reader.read_event_into(&mut buf).map_err(xml_err)?;
        let ev_end = if FULL { reader.buffer_position() as usize } else { 0 };

        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(event, Event::Empty(_));
                let ln = e.local_name();
                let local = ln.as_ref();
                if FULL {
                    if local == b"body" {
                        if !empty && body.is_none_or(|(s, e)| s < e) { body = Some((ev_end, ev_end)); }
                        else if empty && body.is_none() { body = Some((ev_start, ev_end)); }
                    } else if matches!(local, b"ins" | b"del") {
                        for attr in e.attributes().flatten().filter(|a| a.key.local_name().as_ref() == b"id") {
                            if let Ok(v) = std::str::from_utf8(&attr.value).unwrap_or("").parse::<u64>() {
                                max_rev_id = max_rev_id.max(v);
                            }
                        }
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
                    if local == b"p" { raw_plain.push(plain_node && fld_toc_stack.is_empty()); }
                    plain_path.push(plain_node);
                }
                if !empty && local == b"sdt" {
                    sdt_toc_stack.push(false);
                } else if local == b"docPartGallery" {
                    if let Some(slot) = sdt_toc_stack.last_mut() {
                        if e.attributes().flatten().any(|a| {
                            a.key.local_name().as_ref() == b"val"
                                && std::str::from_utf8(&a.value).unwrap_or("").eq_ignore_ascii_case("Table of Contents")
                        }) { *slot = true; }
                    }
                } else if !empty && local == b"fldSimple" {
                    let is_toc = e.attributes().flatten().any(|a| {
                        a.key.local_name().as_ref() == b"instr"
                            && is_toc_field_instr(std::str::from_utf8(&a.value).unwrap_or(""))
                    });
                    fld_toc_stack.push(is_toc);
                } else if local == b"fldChar" && del_depth == 0 {
                    for a in e.attributes().flatten().filter(|a| a.key.local_name().as_ref() == b"fldCharType") {
                        match a.value.as_ref() {
                            b"begin" => fld_toc_stack.push(false),
                            b"end" => { fld_toc_stack.pop(); }
                            _ => {}
                        }
                    }
                }
                if !empty && local == b"p" {
                    let raw_slot = raw_texts.len();
                    raw_texts.push(String::new());
                    raw_toc.push(sdt_toc_stack.iter().any(|&x| x) || fld_toc_stack.iter().any(|&x| x));
                    para_stack.push(ParaBuilder {
                        node: ParaNode {
                            raw_slot,
                            outer: (ev_start, 0),
                            inner: (ev_end, 0),
                            in_table_cell: FULL && is_tc_stack.last().copied().unwrap_or(false),
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                } else {
                    if let Some(pb) = para_stack.last_mut() {
                        if FULL {
                            match pb.depth {
                                0 => match local {
                                    b"pPr" if pb.node.ppr_span.is_none() => {
                                        if empty { pb.node.ppr_span = Some((ev_start, ev_end)); }
                                        else { pb.child = ParaChild::Ppr(ev_start); }
                                    }
                                    b"r" if !empty => pb.child = ParaChild::Run(RunState { start: ev_start, ..Default::default() }),
                                    b"commentRangeStart" if empty => pb.node.leading_anchors.push((ev_start, ev_end)),
                                    b"commentRangeEnd" | b"bookmarkStart" | b"bookmarkEnd" if empty => pb.node.preserved.push(PreservedChild::RawSpan((ev_start, ev_end))),
                                    b"oMath" | b"oMathPara" => {
                                        if empty { pb.node.preserved.push(PreservedChild::RawSpan((ev_start, ev_end))); }
                                        else { pb.child = ParaChild::Raw(ev_start); }
                                    }
                                    _ if !empty => pb.child = ParaChild::Other(ev_start, pb.node.nested.len()),
                                    _ => {}
                                },
                                1 => if let ParaChild::Run(run) = &mut pb.child {
                                    if local == b"rPr" && run.rpr.is_none() {
                                        if empty { run.rpr = Some((ev_start, ev_end)); } else { run.open = Some((ev_start, true)); }
                                    } else if matches!(local, b"t" | b"tab" | b"br" | b"cr" | b"delText") {
                                        run.has_text = true;
                                    } else if matches!(
                                        local,
                                        b"drawing" | b"pict" | b"object" | b"footnoteReference" | b"endnoteReference"
                                            | b"footnoteRef" | b"endnoteRef" | b"commentReference" | b"fldChar" | b"instrText" | b"sym"
                                    ) {
                                        if empty { run.non_text.push((ev_start, ev_end)); } else { run.open = Some((ev_start, false)); }
                                    }
                                },
                                _ => {}
                            }
                            if !empty { pb.depth += 1; }
                        }
                        if empty && del_depth == 0 {
                            match local {
                                b"tab" => raw_texts[pb.node.raw_slot].push('\t'),
                                b"br" | b"cr" => raw_texts[pb.node.raw_slot].push('\n'),
                                b"pStyle" if e.attributes().flatten().any(|a| {
                                    a.key.local_name().as_ref() == b"val"
                                        && is_word_toc_style(std::str::from_utf8(&a.value).unwrap_or(""))
                                }) => raw_toc[pb.node.raw_slot] = true,
                                _ => {}
                            }
                        }
                    }
                    if !empty {
                        match local {
                            b"oMath" | b"oMathPara" => math_depth += 1,
                            b"t" if del_depth == 0 && math_depth == 0 => in_text = true,
                            b"instrText" if del_depth == 0 => in_instr = true,
                            b"del" | b"delText" => del_depth += 1,
                            _ => {}
                        }
                    }
                }
                if FULL && !empty { is_tc_stack.push(matches!(local, b"tc" | b"txbxContent")); }
            }
            Event::Text(ref e) if (in_text || in_instr) && del_depth == 0 => if let Some(pb) = para_stack.last() {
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
                if local == b"sdt" { sdt_toc_stack.pop(); }
                else if local == b"fldSimple" { fld_toc_stack.pop(); }
                if FULL { is_tc_stack.pop(); }
                if local == b"p" {
                    if let Some(mut pb) = para_stack.pop() {
                        if FULL {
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
                        b"del" | b"delText" => del_depth = del_depth.saturating_sub(1),
                        _ => {}
                    }
                    if let Some(pb) = para_stack.last_mut().filter(|_| FULL) {
                        match pb.depth {
                            2 => if let ParaChild::Run(run) = &mut pb.child {
                                if let Some((s, is_rpr)) = run.open.take() {
                                    if is_rpr { run.rpr = Some((s, ev_end)); } else { run.non_text.push((s, ev_end)); }
                                }
                            },
                            1 => match std::mem::take(&mut pb.child) {
                                ParaChild::Ppr(s) => pb.node.ppr_span = Some((s, ev_end)),
                                ParaChild::Run(run) => {
                                    if !run.non_text.is_empty() {
                                        pb.node.preserved.push(if !run.has_text {
                                            PreservedChild::RawSpan((run.start, ev_end))
                                        } else {
                                            PreservedChild::WrappedRun { rpr: run.rpr, inner: run.non_text }
                                        });
                                    }
                                    if run.has_text && !pb.seen_text_run {
                                        (pb.seen_text_run, pb.node.first_text_rpr) = (true, run.rpr);
                                    }
                                }
                                ParaChild::Raw(s) => pb.node.preserved.push(PreservedChild::RawSpan((s, ev_end))),
                                ParaChild::Other(s, n) if pb.node.nested.len() > n => {
                                    pb.node.preserved.push(PreservedChild::RawSpan((s, ev_end)));
                                }
                                _ => {}
                            },
                            _ => {}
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

    let (mut non_empty_texts, mut toc_indices, mut slot_to_idx) = (Vec::with_capacity(raw_texts.len()), BTreeSet::new(), vec![None; if FULL { raw_texts.len() } else { 0 }]);
    let mut plain = BTreeSet::new();
    let mut aligned = true;
    for (slot, raw) in raw_texts.into_iter().enumerate() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let idx = non_empty_texts.len();
            if FULL { slot_to_idx[slot] = Some(idx); }
            aligned &= !trimmed.contains(['\n', '\r']);
            if aligned && raw_plain[slot] && trimmed == raw { plain.insert(idx); }
            if raw_toc[slot] { toc_indices.insert(idx); }
            non_empty_texts.push(if trimmed.len() == raw.len() { raw } else { trimmed.to_string() });
        }
    }
    if FULL { assign_non_empty_indices(&mut top_level_paras, &slot_to_idx); }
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
    let tree = parse_doc_tree::<true>(xml)?;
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
        node.non_empty_idx.is_some_and(|i| {
            self.actions[i].final_text.is_some() || !self.actions[i].inserts_after.is_empty() || self.author.is_some()
        }) || node.nested.iter().any(|c| self.subtree_survives(c))
    }

    fn emit_tracked(&mut self, out: &mut Vec<u8>, author_esc: &str, is_ins: bool, rpr: Option<&[u8]>, text: &str) {
        let (op, tag) = if is_ins { ("ins", "w:t") } else { ("del", "w:delText") };
        let id = self.next_rev_id;
        self.next_rev_id += 1;
        let _ = write!(out, r#"<w:{op} w:id="{id}" w:author="{author_esc}" w:date="{TRACKED_CHANGE_DATE}">"#);
        emit_run(out, rpr, text, tag);
        let _ = write!(out, "</w:{op}>");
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
        let has_nested = !node.nested.is_empty();
        let mut pending = (has_nested && !act.inserts_after.is_empty()).then_some(act.inserts_after.as_slice());

        if act.is_unchanged() {
            self.emit_span(out, node.outer, &node.nested, &mut pending);
            if !has_nested { self.emit_new_paras(out, &act.inserts_after); }
            return;
        }
        if act.final_text.is_none() && self.author.is_none() && !node.nested.iter().any(|c| self.subtree_survives(c)) {
            if !act.inserts_after.is_empty() { self.emit_new_paras(out, &act.inserts_after); }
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
            (Some(ft), None) => emit_run(out, rpr, ft, "w:t"),
            (Some(ft), Some(author)) => {
                let mut cur = 0usize;
                for d in extract_atomic_deltas(&act.orig_text, ft) {
                    if d.rev_start > cur { emit_run(out, rpr, &ft[cur..d.rev_start], "w:t"); }
                    if d.orig_end > d.orig_start { self.emit_tracked(out, author, false, rpr, &act.orig_text[d.orig_start..d.orig_end]); }
                    if d.rev_end > d.rev_start { self.emit_tracked(out, author, true, rpr, &ft[d.rev_start..d.rev_end]); }
                    cur = d.rev_end;
                }
                if cur < ft.len() { emit_run(out, rpr, &ft[cur..], "w:t"); }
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
        if !has_nested { self.emit_new_paras(out, &act.inserts_after); }
    }

    fn emit_new_paras(&mut self, out: &mut Vec<u8>, texts: &[String]) {
        for text in texts {
            out.extend_from_slice(b"<w:p>");
            if let Some(author) = self.author { self.emit_tracked(out, author, true, None, text); }
            else { emit_run(out, None, text, "w:t"); }
            out.extend_from_slice(b"</w:p>");
        }
    }
}

fn emit_run(out: &mut Vec<u8>, rpr: Option<&[u8]>, text: &str, tag: &str) {
    if text.is_empty() { return; }
    out.extend_from_slice(b"<w:r>");
    if let Some(r) = rpr { out.extend_from_slice(r); }
    for (i, part) in text.split('\n').enumerate() {
        if i > 0 { out.extend_from_slice(b"<w:br/>"); }
        for (j, seg) in part.split('\t').enumerate() {
            if j > 0 { out.extend_from_slice(b"<w:tab/>"); }
            for chunk in seg.split('\r').filter(|c| !c.is_empty()) {
                let _ = write!(out, r#"<{tag} xml:space="preserve">"#);
                let (b, mut last) = (chunk.as_bytes(), 0);
                for (k, &ch) in b.iter().enumerate() {
                    let rep: &[u8] = match ch { b'&' => b"&amp;", b'<' => b"&lt;", b'>' => b"&gt;", _ => continue };
                    out.extend_from_slice(&b[last..k]);
                    out.extend_from_slice(rep);
                    last = k + 1;
                }
                out.extend_from_slice(&b[last..]);
                let _ = write!(out, "</{tag}>");
            }
        }
    }
    out.extend_from_slice(b"</w:r>");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_tape;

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
