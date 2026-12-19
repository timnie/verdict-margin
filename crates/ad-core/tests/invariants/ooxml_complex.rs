use super::{build_zip_docx, normalize_paragraphs, read_zip_part, xml_escape};
use ad_core::{
    audit_docx, audit_hybrid_docx_text, diff_docx_structure, extract_docx_text, merge,
    patch_docx_clean, patch_docx_tracked, patch_docx_with_notes, Decision, PendingPolicy,
    RiskKind, StructuralPartKind,
};
use proptest::prelude::*;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};
use zip::ZipArchive;

#[derive(Debug, Default)]
struct PartAudit {
    tbl_count: usize,
    empty_tc_count: usize,
    empty_txbx_count: usize,
    ins_count: usize,
    del_count: usize,
    del_text_count: usize,
    omath_count: usize,
    omath_para_count: usize,
    alt_content_count: usize,
    sect_pr_count: usize,
    footnote_ref_count: usize,
    endnote_ref_count: usize,
    fld_begin_count: usize,
    fld_end_count: usize,
    rev_ids: Vec<u64>,
    max_rev_id: u64,
}

fn is_rev_tag(local: &[u8]) -> bool {
    matches!(
        local,
        b"ins"
            | b"del"
            | b"moveFrom"
            | b"moveTo"
            | b"moveFromRangeStart"
            | b"moveFromRangeEnd"
            | b"moveToRangeStart"
            | b"moveToRangeEnd"
            | b"rPrChange"
            | b"pPrChange"
            | b"tblPrChange"
            | b"trPrChange"
            | b"tcPrChange"
            | b"tblGridChange"
            | b"sectPrChange"
            | b"numberingChange"
            | b"customXmlInsRangeStart"
            | b"customXmlInsRangeEnd"
            | b"customXmlDelRangeStart"
            | b"customXmlDelRangeEnd"
    )
}

fn audit_xml_part(part_name: &str, xml_str: &str) -> PartAudit {
    let mut reader = Reader::from_str(xml_str);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut tag_stack: Vec<Vec<u8>> = Vec::new();
    let mut tc_para_counts: Vec<usize> = Vec::new();
    let mut tc_last_block_is_p: Vec<bool> = Vec::new();
    let mut txbx_para_counts: Vec<usize> = Vec::new();
    let mut ins_depth = 0usize;
    let mut del_depth = 0usize;
    let mut seen_ids = BTreeSet::new();
    let mut stats = PartAudit::default();

    let note_para_in_container = |stack: &[Vec<u8>], tc_counts: &mut [usize], tc_last_p: &mut [bool], txbx_counts: &mut [usize]| {
        for tag in stack.iter().rev() {
            match tag.as_slice() {
                b"tc" => {
                    if let Some(c) = tc_counts.last_mut() { *c += 1; }
                    if let Some(lp) = tc_last_p.last_mut() { *lp = true; }
                    break;
                }
                b"txbxContent" => {
                    if let Some(c) = txbx_counts.last_mut() { *c += 1; }
                    break;
                }
                b"sdt" | b"sdtContent" | b"customXml" | b"smartTag" => continue,
                _ => break,
            }
        }
    };

    loop {
        match reader
            .read_event_into(&mut buf)
            .unwrap_or_else(|e| panic!("malformed XML in {part_name}: {e}\n{xml_str}"))
        {
            Event::Start(ref e) => {
                let local = e.local_name().as_ref().to_vec();
                match local.as_slice() {
                    b"tc" => {
                        tc_para_counts.push(0);
                        tc_last_block_is_p.push(false);
                    }
                    b"txbxContent" => txbx_para_counts.push(0),
                    b"tbl" => {
                        if tag_stack.last().is_some_and(|t| t.as_slice() == b"tc") {
                            if let Some(lp) = tc_last_block_is_p.last_mut() { *lp = false; }
                        }
                        stats.tbl_count += 1;
                    }
                    b"p" => note_para_in_container(&tag_stack, &mut tc_para_counts, &mut tc_last_block_is_p, &mut txbx_para_counts),
                    b"ins" => {
                        assert_eq!(ins_depth, 0, "nested <w:ins> in {part_name}:\n{xml_str}");
                        ins_depth += 1;
                        stats.ins_count += 1;
                    }
                    b"del" => {
                        assert_eq!(del_depth, 0, "nested <w:del> in {part_name}:\n{xml_str}");
                        del_depth += 1;
                        stats.del_count += 1;
                    }
                    b"delText" => stats.del_text_count += 1,
                    b"oMath" => stats.omath_count += 1,
                    b"oMathPara" => stats.omath_para_count += 1,
                    b"AlternateContent" => stats.alt_content_count += 1,
                    b"sectPr" => stats.sect_pr_count += 1,
                    b"footnoteReference" => stats.footnote_ref_count += 1,
                    b"endnoteReference" => stats.endnote_ref_count += 1,
                    _ => {}
                }
                if is_rev_tag(&local) {
                    for attr in e.attributes().flatten() {
                        if attr.key.local_name().as_ref() == b"id" {
                            let id = std::str::from_utf8(&attr.value)
                                .unwrap()
                                .parse::<u64>()
                                .expect("numeric revision w:id");
                            assert!(
                                seen_ids.insert(id),
                                "duplicate revision w:id={id} in {part_name}:\n{xml_str}"
                            );
                            stats.rev_ids.push(id);
                            stats.max_rev_id = stats.max_rev_id.max(id);
                        }
                    }
                }
                tag_stack.push(local);
            }
            Event::Empty(ref e) => {
                let ln = e.local_name();
                let local = ln.as_ref();
                match local {
                    b"p" => note_para_in_container(&tag_stack, &mut tc_para_counts, &mut tc_last_block_is_p, &mut txbx_para_counts),
                    b"oMath" => stats.omath_count += 1,
                    b"oMathPara" => stats.omath_para_count += 1,
                    b"sectPr" => stats.sect_pr_count += 1,
                    b"footnoteReference" => stats.footnote_ref_count += 1,
                    b"endnoteReference" => stats.endnote_ref_count += 1,
                    b"fldChar" => {
                        for a in e.attributes().flatten() {
                            if a.key.local_name().as_ref() == b"fldCharType" {
                                match a.value.as_ref() {
                                    b"begin" => stats.fld_begin_count += 1,
                                    b"end" => stats.fld_end_count += 1,
                                    _ => {}
                                }
                            }
                        }
                    }
                    _ => {}
                }
                if is_rev_tag(local) {
                    for attr in e.attributes().flatten() {
                        if attr.key.local_name().as_ref() == b"id" {
                            let id = std::str::from_utf8(&attr.value)
                                .unwrap()
                                .parse::<u64>()
                                .expect("numeric revision w:id");
                            assert!(
                                seen_ids.insert(id),
                                "duplicate revision w:id={id} in {part_name}:\n{xml_str}"
                            );
                            stats.rev_ids.push(id);
                            stats.max_rev_id = stats.max_rev_id.max(id);
                        }
                    }
                }
            }
            Event::End(ref e) => {
                let local = e.local_name().as_ref().to_vec();
                let popped = tag_stack
                    .pop()
                    .unwrap_or_else(|| panic!("extra closing tag {local:?} in {part_name}"));
                assert_eq!(popped, local, "mismatched XML tag in {part_name}");
                match local.as_slice() {
                    b"tc" => {
                        if tc_para_counts.pop() == Some(0) {
                            stats.empty_tc_count += 1;
                        }
                        assert_eq!(
                            tc_last_block_is_p.pop(),
                            Some(true),
                            "<w:tc> must end with <w:p> in {part_name}:\n{xml_str}"
                        );
                    }
                    b"txbxContent" => {
                        if txbx_para_counts.pop() == Some(0) {
                            stats.empty_txbx_count += 1;
                        }
                    }
                    b"ins" => ins_depth = ins_depth.saturating_sub(1),
                    b"del" => del_depth = del_depth.saturating_sub(1),
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    assert!(tag_stack.is_empty(), "unclosed XML tags in {part_name}: {tag_stack:?}");
    assert_eq!(
        stats.fld_begin_count, stats.fld_end_count,
        "unbalanced fldChar begin/end in {part_name}:\n{xml_str}"
    );
    stats
}

fn validate_all_xml_parts(docx: &[u8]) -> BTreeMap<String, (String, PartAudit)> {
    let mut archive = ZipArchive::new(Cursor::new(docx)).expect("valid zip archive");
    let mut out = BTreeMap::new();
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).unwrap();
        let name = f.name().to_string();
        if !name.ends_with(".xml") {
            continue;
        }
        let mut xml = String::new();
        f.read_to_string(&mut xml).unwrap();
        let audit = audit_xml_part(&name, &xml);
        assert_eq!(audit.empty_tc_count, 0, "empty <w:tc> in {name}");
        assert_eq!(audit.empty_txbx_count, 0, "empty <w:txbxContent> in {name}");
        out.insert(name, (xml, audit));
    }
    out
}

#[test]
fn nested_and_merged_tables_preserve_gridspan_vmerge_and_non_empty_tc() {
    let doc_xml = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
        r#"<w:tbl>"#,
        r#"<w:tblPr><w:tblStyle w:val="TableGrid"/></w:tblPr>"#,
        r#"<w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>"#,
        r#"<w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p><w:r><w:t>合并表头412例</w:t></w:r></w:p></w:tc></w:tr>"#,
        r#"<w:tr>"#,
        r#"<w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>纵向合并起点</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc>"#,
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>内嵌表数据84.2%</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:r><w:t>外层单元格尾段</w:t></w:r></w:p>"#,
        r#"</w:tc>"#,
        r#"</w:tr>"#,
        r#"<w:tr>"#,
        r#"<w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>"#,
        r#"<w:tc><w:sdt><w:sdtContent><w:p><w:r><w:t>控件内单元格</w:t></w:r></w:p></w:sdtContent></w:sdt></w:tc>"#,
        r#"</w:tr>"#,
        r#"</w:tbl>"#,
        r#"<w:p><w:r><w:t>表后总结段。</w:t></w:r></w:p>"#,
        r#"<w:sectPr/></w:body></w:document>"#,
    );
    let orig = build_zip_docx(doc_xml, &[]);
    assert_eq!(
        extract_docx_text(&orig).unwrap(),
        "合并表头412例\n\n纵向合并起点\n\n内嵌表数据84.2%\n\n外层单元格尾段\n\n控件内单元格\n\n表后总结段。"
    );

    // Case 1: Edit nested table cell + merged header + SDT cell.
    let rev_edit = "合并表头421例\n\n纵向合并起点\n\n内嵌表数据89.1%\n\n外层单元格尾段\n\n控件内已更新\n\n表后总结段。";
    let tape_edit = audit_hybrid_docx_text(&orig, rev_edit).unwrap();
    let all_accept = vec![Decision::Accepted; tape_edit.changes.len()];
    for out in [
        patch_docx_clean(&orig, &tape_edit, &all_accept, PendingPolicy::Revised).unwrap(),
        patch_docx_tracked(&orig, &tape_edit, &all_accept, PendingPolicy::Revised, "Editor").unwrap(),
    ] {
        let parts = validate_all_xml_parts(&out);
        let (xml, audit) = &parts["word/document.xml"];
        assert_eq!(audit.tbl_count, 2, "outer + nested tables must both survive");
        assert!(xml.contains(r#"<w:gridSpan w:val="2"/>"#));
        assert!(xml.contains(r#"<w:vMerge w:val="restart"/>"#));
        assert!(xml.contains(r#"<w:vMerge/>"#));
        assert!(xml.contains(r#"<w:tblStyle w:val="TableGrid"/>"#));
        assert_eq!(extract_docx_text(&out).unwrap(), rev_edit);
    }

    // Case 2: Delete ALL table cell text (keeping only post-table summary) — every <w:tc> must stay non-empty!
    let rev_clear = "表后总结段。";
    let tape_clear = audit_hybrid_docx_text(&orig, rev_clear).unwrap();
    let accept_clear = vec![Decision::Accepted; tape_clear.changes.len()];
    for out in [
        patch_docx_clean(&orig, &tape_clear, &accept_clear, PendingPolicy::Revised).unwrap(),
        patch_docx_tracked(&orig, &tape_clear, &accept_clear, PendingPolicy::Revised, "Editor").unwrap(),
    ] {
        let parts = validate_all_xml_parts(&out);
        let (xml, audit) = &parts["word/document.xml"];
        assert_eq!(audit.tbl_count, 2);
        assert_eq!(audit.empty_tc_count, 0);
        assert!(xml.contains(r#"<w:gridSpan w:val="2"/>"#));
        assert!(xml.contains(r#"<w:vMerge w:val="restart"/>"#));
        assert_eq!(extract_docx_text(&out).unwrap(), rev_clear);
    }
}

#[test]
fn existing_tracked_changes_moves_and_rev_ids_never_collide_or_duplicate() {
    let doc_xml = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
        // Existing w:del + w:ins wrapping styled text + footnoteReference
        r#"<w:p><w:del w:id="10" w:author="Prev"><w:r><w:delText>旧400</w:delText></w:r></w:del><w:ins w:id="11" w:author="Prev"><w:r><w:rPr><w:b/></w:rPr><w:t>样本412例。</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:ins></w:p>"#,
        // Existing tracked move (moveFrom must be ignored, moveTo kept once)
        r#"<w:p><w:r><w:t>前提：</w:t></w:r><w:moveFrom w:id="20" w:author="Prev"><w:r><w:t>已迁移句。</w:t></w:r></w:moveFrom><w:moveTo w:id="21" w:author="Prev"><w:r><w:t>已迁移句。</w:t></w:r></w:moveTo></w:p>"#,
        // Existing w:ins containing BOTH text and a nested textbox
        r#"<w:p><w:ins w:id="30" w:author="Prev"><w:r><w:t>插入主句。</w:t></w:r><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>框内旧值10。</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r></w:ins></w:p>"#,
        // Deleted textbox inside w:del must NOT be extracted
        r#"<w:p><w:r><w:t>正常保留段。</w:t></w:r><w:del w:id="40" w:author="Prev"><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>已删文本框</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r></w:del></w:p>"#,
        // Unchanged paragraph carrying high revision IDs (rPrChange=50, ins=51)
        r#"<w:p><w:r><w:rPr><w:rPrChange w:id="50" w:author="Prev"><w:rPr/></w:rPrChange></w:rPr><w:t>尾段</w:t></w:r><w:ins w:id="51" w:author="Prev"><w:r><w:t>不变。</w:t></w:r></w:ins></w:p>"#,
        r#"</w:body></w:document>"#,
    );
    let orig = build_zip_docx(doc_xml, &[]);
    let extracted = extract_docx_text(&orig).unwrap();
    assert_eq!(
        extracted,
        "样本412例。\n\n前提：已迁移句。\n\n插入主句。\n\n框内旧值10。\n\n正常保留段。\n\n尾段不变。"
    );
    assert!(!extracted.contains("旧400"));
    assert!(!extracted.contains("已删文本框"));

    let rev = "样本421例。\n\n前提：已迁移句。\n\n插入新句。\n\n框内新值20。\n\n正常保留段。\n\n尾段不变。";
    let tape = audit_hybrid_docx_text(&orig, rev).unwrap();
    let all_accept = vec![Decision::Accepted; tape.changes.len()];

    let clean = patch_docx_clean(&orig, &tape, &all_accept, PendingPolicy::Revised).unwrap();
    let clean_parts = validate_all_xml_parts(&clean);
    let (clean_xml, clean_audit) = &clean_parts["word/document.xml"];
    assert_eq!(extract_docx_text(&clean).unwrap(), rev);
    assert_eq!(clean_audit.footnote_ref_count, 1, "footnoteReference inside w:ins must survive");
    assert!(clean_xml.contains("<w:b/>"), "rPr inside w:ins must survive");
    assert!(clean_xml.contains(r#"w:id="50""#) && clean_xml.contains(r#"w:id="51""#), "unchanged paragraph revisions must survive verbatim");
    assert!(!clean_xml.contains("插入主句。插入新句"), "w:ins text must not be duplicated");

    let tracked = patch_docx_tracked(&orig, &tape, &all_accept, PendingPolicy::Revised, "Reviewer").unwrap();
    let tracked_parts = validate_all_xml_parts(&tracked);
    let (tracked_xml, tracked_audit) = &tracked_parts["word/document.xml"];
    assert_eq!(extract_docx_text(&tracked).unwrap(), rev);
    assert_eq!(tracked_audit.footnote_ref_count, 1);
    assert!(tracked_audit.max_rev_id > 51, "new tracked revisions must allocate w:id > existing max (51)");
    assert!(tracked_xml.contains(r#"w:id="52""#));
}

#[test]
fn mc_alternate_content_textboxes_extract_once_and_patch_without_loss() {
    let doc_xml = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:v="urn:schemas-microsoft-com:vml"><w:body>"#,
        r#"<w:p>"#,
        r#"<w:r><w:t>宿主段412例。</w:t></w:r>"#,
        r#"<w:r><mc:AlternateContent>"#,
        r#"<mc:Choice Requires="wps"><w:drawing><wps:txbx><w:txbxContent><w:p><w:r><w:t>现代文本框84.2%。</w:t></w:r></w:p></w:txbxContent></wps:txbx></w:drawing></mc:Choice>"#,
        r#"<mc:Choice Requires="wpg"><w:drawing><wps:txbx><w:txbxContent><w:p><w:r><w:t>次选分支应忽略。</w:t></w:r></w:p></w:txbxContent></wps:txbx></w:drawing></mc:Choice>"#,
        r#"<mc:Fallback><w:pict><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>现代文本框84.2%。</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback>"#,
        r#"</mc:AlternateContent></w:r>"#,
        r#"</w:p>"#,
        // Paragraph-child mc:AlternateContent (outside w:r) + Fallback-only AlternateContent (no Choice)
        r#"<w:p><w:r><w:t>直属段。</w:t></w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing/></mc:Choice><mc:Fallback><w:pict/></mc:Fallback></mc:AlternateContent></w:p>"#,
        r#"<w:p><w:r><mc:AlternateContent><mc:Fallback><w:pict><v:textbox><w:txbxContent><w:p><w:r><w:t>仅回退框。</w:t></w:r></w:p></w:txbxContent></v:textbox></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"#,
        r#"</w:body></w:document>"#,
    );
    let orig = build_zip_docx(doc_xml, &[]);
    let extracted = extract_docx_text(&orig).unwrap();
    assert_eq!(extracted, "宿主段412例。\n\n现代文本框84.2%。\n\n直属段。\n\n仅回退框。");

    let rev = "宿主段421例。\n\n现代文本框89.1%。\n\n直属新段。\n\n仅回退框。";
    let tape = audit_hybrid_docx_text(&orig, rev).unwrap();
    let all_accept = vec![Decision::Accepted; tape.changes.len()];

    for out in [
        patch_docx_clean(&orig, &tape, &all_accept, PendingPolicy::Revised).unwrap(),
        patch_docx_tracked(&orig, &tape, &all_accept, PendingPolicy::Revised, "BoxEditor").unwrap(),
    ] {
        let parts = validate_all_xml_parts(&out);
        let (xml, audit) = &parts["word/document.xml"];
        assert_eq!(audit.alt_content_count, 3, "all three mc:AlternateContent blocks must survive patching");
        assert!(xml.contains("<mc:Choice ") && xml.contains("<mc:Fallback>"));
        assert_eq!(extract_docx_text(&out).unwrap(), rev);
    }
}

#[test]
fn omml_math_sect_pr_sdt_fields_bookmarks_and_nobreak_hyphen_survive_edits_and_deletions() {
    let doc_xml = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><w:body>"#,
        // Paragraph 1: section break inside pPr + display equation (text will be deleted!)
        r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="11906" w:h="16838"/></w:sectPr></w:pPr><w:r><w:t>待删公式导语。</w:t></w:r><m:oMathPara><m:oMath><m:r><m:t>E=mc^2</m:t><w:br/></m:r></m:oMath></m:oMathPara></w:p>"#,
        // Paragraph 2: non-empty bookmarkStart/End + commentRangeStart/End + inline oMath inside w:ins + noBreakHyphen
        r#"<w:p><w:bookmarkStart w:id="1" w:name="_Ref412"></w:bookmarkStart><w:commentRangeStart w:id="2"></w:commentRangeStart><w:r><w:t>COVID</w:t><w:noBreakHyphen/><w:t>19样本412例。</w:t></w:r><w:ins w:id="3" w:author="A"><m:oMath><m:r><m:t>p&lt;0.05</m:t></m:r></m:oMath></w:ins><w:commentRangeEnd w:id="2"></w:commentRangeEnd><w:bookmarkEnd w:id="1"></w:bookmarkEnd></w:p>"#,
        // Paragraph 3: Zotero citation inside w:sdt/w:sdtContent
        r#"<w:p><w:sdt><w:sdtPr><w:alias w:val="Zotero"/></w:sdtPr><w:sdtContent><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> ADDIN ZOTERO_ITEM CSL_CITATION {"id":"z1"} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>(Lin, 2024)</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:sdtContent></w:sdt><w:r><w:t>达标率68.4%。</w:t></w:r></w:p>"#,
        r#"</w:body></w:document>"#,
    );
    let orig = build_zip_docx(doc_xml, &[]);
    let extracted = extract_docx_text(&orig).unwrap();
    assert_eq!(extracted, "待删公式导语。\n\nCOVID-19样本412例。\n\n(Lin, 2024)达标率68.4%。");
    assert!(!extracted.contains("E=mc^2") && !extracted.contains("p<0.05"));

    // Delete paragraph 1 text, edit paragraph 2 & 3!
    let rev = "COVID-19样本421例。\n\n(Lin, 2024)达标率74.2%。";
    let tape = audit_hybrid_docx_text(&orig, rev).unwrap();
    let all_accept = vec![Decision::Accepted; tape.changes.len()];

    let clean = patch_docx_clean(&orig, &tape, &all_accept, PendingPolicy::Revised).unwrap();
    let clean_parts = validate_all_xml_parts(&clean);
    let (clean_xml, clean_audit) = &clean_parts["word/document.xml"];
    assert_eq!(extract_docx_text(&clean).unwrap(), rev);
    assert_eq!(clean_audit.sect_pr_count, 1, "w:pPr/w:sectPr must survive paragraph text deletion");
    assert_eq!(clean_audit.omath_para_count, 1, "m:oMathPara must survive paragraph text deletion");
    assert_eq!(clean_audit.omath_count, 2, "both display and inline m:oMath must survive");
    assert!(clean_xml.contains("E=mc^2") && clean_xml.contains("p&lt;0.05"));
    assert!(clean_xml.contains(r#"<w:bookmarkStart w:id="1" w:name="_Ref412"></w:bookmarkStart>"#));
    assert!(clean_xml.contains(r#"<w:commentRangeStart w:id="2"></w:commentRangeStart>"#));
    assert!(clean_xml.contains("ADDIN ZOTERO_ITEM CSL_CITATION"));
    // bookmarkStart must precede the updated text (wrapping it instead of trailing after it)
    let bm_pos = clean_xml.find("_Ref412").unwrap();
    let txt_pos = clean_xml.find("COVID-19样本421例。").unwrap();
    assert!(bm_pos < txt_pos, "bookmarkStart should wrap updated text");

    let tracked = patch_docx_tracked(&orig, &tape, &all_accept, PendingPolicy::Revised, "MathEd").unwrap();
    let tracked_parts = validate_all_xml_parts(&tracked);
    assert_eq!(tracked_parts["word/document.xml"].1.omath_count, 2);
    assert_eq!(tracked_parts["word/document.xml"].1.sect_pr_count, 1);
    assert_eq!(extract_docx_text(&tracked).unwrap(), rev);
}

#[test]
fn headers_footers_footnotes_and_endnotes_semantic_diff_and_multi_part_patching() {
    let doc = r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>正文一致。</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r><w:r><w:footnoteReference w:id="2"/></w:r><w:r><w:endnoteReference w:id="1"/></w:r></w:p></w:body></w:document>"#;

    let hdr1_o = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>课题组内部稿</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc><w:p><w:r><w:t>2024版 第</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t>页</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"</w:hdr>"#,
    );
    let hdr1_r = hdr1_o.replace("2024版", "2025版");

    // Same text, different Word rsid metadata -> must NOT trigger false-positive structural diff!
    let hdr2_o = r#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p w:rsidR="00112233"><w:r><w:t>固定页眉</w:t></w:r></w:p></w:hdr>"#;
    let hdr2_r = r#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p w:rsidR="99AABBCC"><w:r><w:t>固定页眉</w:t></w:r></w:p></w:hdr>"#;

    let ftr1_o = r#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>基金编号NSFC-412</w:t></w:r></w:p></w:ftr>"#;
    let ftr1_r = r#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:p><w:r><w:t>基金编号NSFC-421</w:t></w:r></w:p></w:ftr>"#;

    // Two modified footnotes, including OMML math and multi-paragraph structure + existing rev id=7
    let fn_o = concat!(
        r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">"#,
        r#"<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>"#,
        r#"<w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t>脚注甲样本412例。</w:t></w:r><m:oMath><m:r><m:t>a+b</m:t></m:r></m:oMath></w:p><w:p><w:r><w:t>第二段说明不变。</w:t></w:r></w:p></w:footnote>"#,
        r#"<w:footnote w:id="2"><w:p><w:r><w:footnoteRef/></w:r><w:del w:id="7" w:author="Old"><w:r><w:delText>废稿</w:delText></w:r></w:del><w:r><w:t>脚注乙共18项。</w:t></w:r></w:p></w:footnote>"#,
        r#"</w:footnotes>"#,
    );
    let fn_r = fn_o.replace("412例", "421例").replace("18项", "24项");

    let en_o = concat!(
        r#"<w:endnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
        r#"<w:endnote w:id="1"><w:p><w:r><w:endnoteRef/></w:r><w:moveFrom w:id="3" w:author="Old"><w:r><w:t>旧尾注</w:t></w:r></w:moveFrom><w:r><w:t>尾注统计年份2023。</w:t></w:r></w:p></w:endnote>"#,
        r#"</w:endnotes>"#,
    );
    let en_r = en_o.replace("2023", "2024");

    let orig = build_zip_docx(
        doc,
        &[
            ("word/header1.xml", hdr1_o.as_bytes()),
            ("word/header2.xml", hdr2_o.as_bytes()),
            ("word/footer1.xml", ftr1_o.as_bytes()),
            ("word/footnotes.xml", fn_o.as_bytes()),
            ("word/endnotes.xml", en_o.as_bytes()),
        ],
    );
    let rev = build_zip_docx(
        doc,
        &[
            ("word/header1.xml", hdr1_r.as_bytes()),
            ("word/header2.xml", hdr2_r.as_bytes()),
            ("word/footer1.xml", ftr1_r.as_bytes()),
            ("word/footnotes.xml", fn_r.as_bytes()),
            ("word/endnotes.xml", en_r.as_bytes()),
        ],
    );

    let tape = audit_docx(&orig, &rev).unwrap();
    assert!(tape.changes.is_empty());
    // Expect 5 structural changes: footnote:1, footnote:2, endnote:1, part:word/header1.xml, part:word/footer1.xml
    // header2.xml (rsid-only change) MUST NOT appear!
    assert!(
        !tape.structural_changes.iter().any(|s| s.part_name == "word/header2.xml"),
        "rsid-only header change must not produce false positive: {:?}",
        tape.structural_changes
    );
    assert_eq!(tape.structural_changes.len(), 5, "unexpected structural changes: {:?}", tape.structural_changes);

    let hdr1_sc = tape.structural_changes.iter().find(|s| s.part_name == "word/header1.xml").unwrap();
    assert_eq!(hdr1_sc.kind, StructuralPartKind::HeaderFooter);
    assert_eq!(hdr1_sc.risk_kind, Some(RiskKind::NumberChanged));
    assert!(hdr1_sc.patchable);
    assert!(hdr1_sc.orig_text.contains("2024版") && hdr1_sc.rev_text.contains("2025版"));

    let fn1_sc = tape.structural_changes.iter().find(|s| s.id == "footnote:1").unwrap();
    assert!(!fn1_sc.orig_text.contains("a+b"), "OMML math must not leak into footnote text");

    let en1_sc = tape.structural_changes.iter().find(|s| s.id == "endnote:1").unwrap();
    assert!(!en1_sc.orig_text.contains("旧尾注"), "w:moveFrom must not leak into endnote text");

    let approved: BTreeMap<String, String> = tape
        .structural_changes
        .iter()
        .map(|s| (s.id.clone(), s.rev_text.clone()))
        .collect();

    // Clean patching of all 5 structural changes
    let patched_clean =
        patch_docx_with_notes(&orig, &tape, &[], PendingPolicy::SafeDefault, None, &approved).unwrap();
    let clean_parts = validate_all_xml_parts(&patched_clean);
    assert!(clean_parts["word/header1.xml"].0.contains("2025版"));
    assert!(clean_parts["word/header1.xml"].0.contains(" PAGE "));
    assert_eq!(clean_parts["word/header1.xml"].1.tbl_count, 1);
    assert!(clean_parts["word/footer1.xml"].0.contains("NSFC-421"));
    assert!(clean_parts["word/footnotes.xml"].0.contains("<w:footnoteRef/>"));
    assert!(
        clean_parts["word/footnotes.xml"].0.find("<w:footnoteRef/>").unwrap()
            < clean_parts["word/footnotes.xml"].0.find("421例").unwrap(),
        "leading <w:footnoteRef/> must stay before patched footnote text"
    );
    assert!(clean_parts["word/footnotes.xml"].0.contains("<m:oMath><m:r><m:t>a+b</m:t></m:r></m:oMath>"));
    assert!(clean_parts["word/footnotes.xml"].0.contains("421例") && clean_parts["word/footnotes.xml"].0.contains("24项"));
    assert!(clean_parts["word/endnotes.xml"].0.contains("<w:endnoteRef/>") && clean_parts["word/endnotes.xml"].0.contains("2024"));
    assert!(
        clean_parts["word/endnotes.xml"].0.find("<w:endnoteRef/>").unwrap()
            < clean_parts["word/endnotes.xml"].0.find("2024").unwrap(),
        "leading <w:endnoteRef/> must stay before patched endnote text"
    );
    // Re-diffing patched_clean against rev must produce ZERO remaining structural changes!
    assert!(
        diff_docx_structure(&patched_clean, &rev).unwrap().is_empty(),
        "clean-patched headers/footers/notes should converge to rev"
    );

    // Tracked patching of all 5 structural changes (checks unique w:id across BOTH footnotes > 7!)
    let patched_tracked = patch_docx_with_notes(
        &orig,
        &tape,
        &[],
        PendingPolicy::SafeDefault,
        Some("StructEditor"),
        &approved,
    )
    .unwrap();
    let tracked_parts = validate_all_xml_parts(&patched_tracked);
    let fn_audit = &tracked_parts["word/footnotes.xml"].1;
    assert!(fn_audit.ins_count >= 2 && fn_audit.del_count >= 2);
    assert!(fn_audit.max_rev_id > 7, "multi-footnote tracked edits must allocate unique w:ids > 7");
    assert!(tracked_parts["word/header1.xml"].1.ins_count >= 1);
    assert!(tracked_parts["word/footer1.xml"].1.ins_count >= 1);
    assert!(tracked_parts["word/endnotes.xml"].1.ins_count >= 1);
    assert!(diff_docx_structure(&patched_tracked, &rev).unwrap().is_empty());
}

#[test]
fn zip_data_descriptors_comments_utf8_names_and_corrupt_archives_handled_cleanly() {
    // Build a Word/LibreOffice-style streaming ZIP with bit 3 (data descriptor: zeroed LFH crc/sizes),
    // a trailing EOCD comment, a UTF-8 non-ASCII media entry, and mixed Stored + Deflated entries.
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>流式压缩样本412例。</w:t></w:r></w:p></w:body></w:document>"#;
    let doc_bytes = doc_xml.as_bytes();
    let media_name = "word/media/图表1.bin";
    let media_bytes = b"RAW-UTF8-MEDIA-BYTES";

    // Build raw ZIP with data descriptor on word/document.xml (flag 0x0008, LFH crc/sizes = 0)
    let mut zip_bytes = Vec::new();
    let mut cd = Vec::new();
    let push16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
    let push32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());

    // Entry 1: word/document.xml (Stored + data descriptor bit 3)
    let off1 = zip_bytes.len() as u32;
    let crc1 = {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in doc_bytes {
            crc ^= u32::from(b);
            for _ in 0..8 { crc = (crc >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(crc & 1))); }
        }
        !crc
    };
    let name1 = b"word/document.xml";
    zip_bytes.extend_from_slice(b"PK\x03\x04");
    push16(&mut zip_bytes, 20);
    push16(&mut zip_bytes, 0x0008); // data descriptor flag
    push16(&mut zip_bytes, 0);      // Stored
    push16(&mut zip_bytes, 0);
    push16(&mut zip_bytes, 0);
    push32(&mut zip_bytes, 0);      // zeroed in LFH
    push32(&mut zip_bytes, 0);
    push32(&mut zip_bytes, 0);
    push16(&mut zip_bytes, name1.len() as u16);
    push16(&mut zip_bytes, 0);
    zip_bytes.extend_from_slice(name1);
    zip_bytes.extend_from_slice(doc_bytes);
    // Data descriptor with optional signature
    zip_bytes.extend_from_slice(b"PK\x07\x08");
    push32(&mut zip_bytes, crc1);
    push32(&mut zip_bytes, doc_bytes.len() as u32);
    push32(&mut zip_bytes, doc_bytes.len() as u32);

    cd.extend_from_slice(b"PK\x01\x02");
    push16(&mut cd, 20); push16(&mut cd, 20); push16(&mut cd, 0x0008); push16(&mut cd, 0);
    push16(&mut cd, 0); push16(&mut cd, 0);
    push32(&mut cd, crc1); push32(&mut cd, doc_bytes.len() as u32); push32(&mut cd, doc_bytes.len() as u32);
    push16(&mut cd, name1.len() as u16); push16(&mut cd, 0); push16(&mut cd, 0);
    push16(&mut cd, 0); push16(&mut cd, 0); push32(&mut cd, 0); push32(&mut cd, off1);
    cd.extend_from_slice(name1);

    // Entry 2: UTF-8 named Stored media entry
    let off2 = zip_bytes.len() as u32;
    let crc2 = {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in media_bytes {
            crc ^= u32::from(b);
            for _ in 0..8 { crc = (crc >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(crc & 1))); }
        }
        !crc
    };
    let name2 = media_name.as_bytes();
    zip_bytes.extend_from_slice(b"PK\x03\x04");
    push16(&mut zip_bytes, 20); push16(&mut zip_bytes, 0x0800); push16(&mut zip_bytes, 0);
    push16(&mut zip_bytes, 0); push16(&mut zip_bytes, 0);
    push32(&mut zip_bytes, crc2); push32(&mut zip_bytes, media_bytes.len() as u32); push32(&mut zip_bytes, media_bytes.len() as u32);
    push16(&mut zip_bytes, name2.len() as u16); push16(&mut zip_bytes, 0);
    zip_bytes.extend_from_slice(name2);
    zip_bytes.extend_from_slice(media_bytes);

    cd.extend_from_slice(b"PK\x01\x02");
    push16(&mut cd, 20); push16(&mut cd, 20); push16(&mut cd, 0x0800); push16(&mut cd, 0);
    push16(&mut cd, 0); push16(&mut cd, 0);
    push32(&mut cd, crc2); push32(&mut cd, media_bytes.len() as u32); push32(&mut cd, media_bytes.len() as u32);
    push16(&mut cd, name2.len() as u16); push16(&mut cd, 0); push16(&mut cd, 0);
    push16(&mut cd, 0); push16(&mut cd, 0); push32(&mut cd, 0); push32(&mut cd, off2);
    cd.extend_from_slice(name2);

    let cd_off = zip_bytes.len() as u32;
    zip_bytes.extend_from_slice(&cd);
    let comment = b"Generated by streaming DOCX writer PK\x05\x06 comment";
    zip_bytes.extend_from_slice(b"PK\x05\x06");
    push16(&mut zip_bytes, 0); push16(&mut zip_bytes, 0);
    push16(&mut zip_bytes, 2); push16(&mut zip_bytes, 2);
    push32(&mut zip_bytes, cd.len() as u32); push32(&mut zip_bytes, cd_off);
    push16(&mut zip_bytes, comment.len() as u16);
    zip_bytes.extend_from_slice(comment);

    assert_eq!(extract_docx_text(&zip_bytes).unwrap(), "流式压缩样本412例。");
    let tape = audit_hybrid_docx_text(&zip_bytes, "流式压缩样本421例。").unwrap();
    let patched = patch_docx_clean(&zip_bytes, &tape, &[Decision::Accepted], PendingPolicy::Revised).unwrap();
    // Validate with independent `zip::ZipArchive` + XML validator + UTF-8 media preservation!
    let _ = validate_all_xml_parts(&patched);
    assert_eq!(extract_docx_text(&patched).unwrap(), "流式压缩样本421例。");
    assert_eq!(read_zip_part(&patched, media_name), "RAW-UTF8-MEDIA-BYTES");

    // Corrupt CRC32 must be rejected cleanly (not silently accepted or panicked).
    let mut bad_crc = zip_bytes.clone();
    let text_pos = bad_crc.windows(3).position(|w| w == b"412").unwrap();
    bad_crc[text_pos] = b'9';
    assert!(matches!(extract_docx_text(&bad_crc), Err(ad_core::CoreError::DocxZip(_))));

    // Truncated & non-zip bytes must return DocxZip errors without panicking.
    assert!(matches!(extract_docx_text(b""), Err(ad_core::CoreError::DocxZip(_))));
    assert!(matches!(extract_docx_text(b"not a zip file at all 1234567890"), Err(ad_core::CoreError::DocxZip(_))));
    assert!(matches!(extract_docx_text(&zip_bytes[..zip_bytes.len() - 10]), Err(ad_core::CoreError::DocxZip(_))));
}

#[test]
fn zip_legacy_non_utf8_names_trailing_eocd_padding_and_deflate_size_check() {
    let doc_xml = r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>遗留编码样本412例。</w:t></w:r></w:p></w:body></w:document>"#;
    let doc_bytes = doc_xml.as_bytes();
    let legacy_media_name: &[u8] = b"word/media/imag\x82.png";
    let media_orig = b"LEGACY-CP437-PNG-V1";
    let media_rev = b"LEGACY-CP437-PNG-V2-EDITED";

    let crc32 = |data: &[u8]| {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(crc & 1)));
            }
        }
        !crc
    };
    let build_legacy_zip = |media: &[u8], trailing_pad: &[u8]| {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        let push16 = |v: &mut Vec<u8>, x: u16| v.extend_from_slice(&x.to_le_bytes());
        let push32 = |v: &mut Vec<u8>, x: u32| v.extend_from_slice(&x.to_le_bytes());
        for (name, payload) in [(b"word/document.xml".as_slice(), doc_bytes), (legacy_media_name, media)] {
            let off = out.len() as u32;
            let c = crc32(payload);
            let len = payload.len() as u32;
            out.extend_from_slice(b"PK\x03\x04");
            push16(&mut out, 20); push16(&mut out, 0); push16(&mut out, 0);
            push16(&mut out, 0); push16(&mut out, 0);
            push32(&mut out, c); push32(&mut out, len); push32(&mut out, len);
            push16(&mut out, name.len() as u16); push16(&mut out, 0);
            out.extend_from_slice(name);
            out.extend_from_slice(payload);

            cd.extend_from_slice(b"PK\x01\x02");
            push16(&mut cd, 20); push16(&mut cd, 20); push16(&mut cd, 0); push16(&mut cd, 0);
            push16(&mut cd, 0); push16(&mut cd, 0);
            push32(&mut cd, c); push32(&mut cd, len); push32(&mut cd, len);
            push16(&mut cd, name.len() as u16); push16(&mut cd, 0); push16(&mut cd, 0);
            push16(&mut cd, 0); push16(&mut cd, 0); push32(&mut cd, 0); push32(&mut cd, off);
            cd.extend_from_slice(name);
        }
        let cd_off = out.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        push16(&mut out, 0); push16(&mut out, 0);
        push16(&mut out, 2); push16(&mut out, 2);
        push32(&mut out, cd.len() as u32); push32(&mut out, cd_off);
        push16(&mut out, 0);
        out.extend_from_slice(trailing_pad);
        out
    };

    // 1. Legacy CP437/GBK non-UTF-8 media name + 16 trailing NUL bytes after EOCD
    let orig = build_legacy_zip(media_orig, &[0u8; 16]);
    let rev = build_legacy_zip(media_rev, b"\x00\x00DLP-WRAPPER-TRAILER");
    assert_eq!(extract_docx_text(&orig).unwrap(), "遗留编码样本412例。");

    let diff_tape = audit_docx(&orig, &rev).unwrap();
    assert_eq!(diff_tape.structural_changes.len(), 1);
    assert_eq!(diff_tape.structural_changes[0].kind, StructuralPartKind::Media);

    let edit_tape = audit_hybrid_docx_text(&orig, "遗留编码样本421例。").unwrap();
    for patched in [
        patch_docx_clean(&orig, &edit_tape, &[Decision::Accepted], PendingPolicy::Revised).unwrap(),
        patch_docx_tracked(&orig, &edit_tape, &[Decision::Accepted], PendingPolicy::Revised, "Editor").unwrap(),
    ] {
        assert_eq!(extract_docx_text(&patched).unwrap(), "遗留编码样本421例。");
        let mut archive = ZipArchive::new(Cursor::new(&patched)).expect("independent zip::ZipArchive must open patched legacy docx");
        let mut found_raw_name = false;
        for i in 0..archive.len() {
            let mut f = archive.by_index(i).unwrap();
            if f.name_raw() == legacy_media_name {
                let mut data = Vec::new();
                f.read_to_end(&mut data).unwrap();
                assert_eq!(data, media_orig);
                found_raw_name = true;
            }
        }
        assert!(found_raw_name, "non-UTF-8 passthrough entry name bytes must be preserved verbatim");
    }

    // 2. Method 8 (DEFLATE) spoofed uncomp_size mismatch in Central Directory must be rejected cleanly
    let mut deflated_docx = {
        let mut cur = Cursor::new(Vec::new());
        let mut zw = zip::ZipWriter::new(&mut cur);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("word/document.xml", opts).unwrap();
        std::io::Write::write_all(&mut zw, doc_bytes).unwrap();
        zw.finish().unwrap();
        cur.into_inner()
    };
    let cd_pos = deflated_docx.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    let orig_uncomp = u32::from_le_bytes(deflated_docx[cd_pos + 24..cd_pos + 28].try_into().unwrap());
    deflated_docx[cd_pos + 24..cd_pos + 28].copy_from_slice(&(orig_uncomp + 1).to_le_bytes());
    assert!(
        matches!(extract_docx_text(&deflated_docx), Err(ad_core::CoreError::DocxZip(_))),
        "DEFLATE uncompressed size mismatch must return DocxZip error"
    );
}

fn complex_phrase_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "样本412例，结果可能相关[1]。".to_string(),
        "样本421例，结果直接导致改变[2]。".to_string(),
        "指标均值84.2% & <校验>。".to_string(),
        "指标均值89.1% > 基准。".to_string(),
        "COVID-19队列18例。".to_string(),
        "框内说明权重1.25。".to_string(),
        "框内说明权重1.35。".to_string(),
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn prop_complex_ooxml_torture_never_corrupts_xml_or_loses_structures(
        p_math in complex_phrase_strategy(),
        p_ins in complex_phrase_strategy(),
        p_box_host in complex_phrase_strategy(),
        p_box_inner in complex_phrase_strategy(),
        p_outer_tc in complex_phrase_strategy(),
        p_nested_tc in complex_phrase_strategy(),
        p_tail in complex_phrase_strategy(),
        rev_paras in prop::collection::vec(complex_phrase_strategy(), 1..=8),
        dec_mask in any::<u64>(),
    ) {
        let styles = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="H1"/></w:styles>"#;
        let doc_xml = format!(
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:v="urn:schemas-microsoft-com:vml"><w:body>"#,
                r#"<w:p><w:pPr><w:sectPr/></w:pPr><w:bookmarkStart w:id="1" w:name="_B1"/><w:r><w:t xml:space="preserve">{}</w:t></w:r><m:oMathPara><m:oMath><m:r><m:t>x+y</m:t></m:r></m:oMath></m:oMathPara><w:bookmarkEnd w:id="1"/></w:p>"#,
                r#"<w:p><w:del w:id="10" w:author="A"><w:r><w:delText>ignored</w:delText></w:r></w:del><w:ins w:id="11" w:author="A"><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:ins></w:p>"#,
                r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing><wps:txbx><w:txbxContent><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:txbxContent></wps:txbx></w:drawing></mc:Choice><mc:Fallback><w:pict><v:textbox><w:txbxContent><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:txbxContent></v:textbox></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"#,
                r#"<w:tbl><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/><w:vMerge w:val="restart"/></w:tcPr><w:tbl><w:tr><w:tc><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
                r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
                r#"<w:sectPr/></w:body></w:document>"#,
            ),
            xml_escape(&p_math),
            xml_escape(&p_ins),
            xml_escape(&p_box_host),
            xml_escape(&p_box_inner),
            xml_escape(&p_box_inner),
            xml_escape(&p_nested_tc),
            xml_escape(&p_outer_tc),
            xml_escape(&p_tail),
        );
        let orig = build_zip_docx(&doc_xml, &[("word/styles.xml", styles.as_bytes())]);
        let rev_text = rev_paras.join("\n\n");
        let tape = audit_hybrid_docx_text(&orig, &rev_text).unwrap();

        let decisions: Vec<Decision> = (0..tape.changes.len())
            .map(|i| match (dec_mask >> ((i * 2) % 62)) & 3 {
                0 => Decision::Rejected,
                1 => Decision::Accepted,
                2 => Decision::Pending,
                _ => {
                    if !tape.changes[i].signals.deltas.is_empty() {
                        Decision::PartialRevert(vec![0])
                    } else {
                        Decision::Edited("手工<A&B>。".to_string())
                    }
                }
            })
            .collect();
        let expected = normalize_paragraphs(&merge(&tape, &decisions, PendingPolicy::Revised));

        for (is_tracked, out) in [
            (false, patch_docx_clean(&orig, &tape, &decisions, PendingPolicy::Revised).unwrap()),
            (true, patch_docx_tracked(&orig, &tape, &decisions, PendingPolicy::Revised, "Prop <A&B>").unwrap()),
        ] {
            let parts = validate_all_xml_parts(&out);
            let (xml, audit) = &parts["word/document.xml"];
            prop_assert_eq!(audit.tbl_count, 2);
            prop_assert_eq!(audit.omath_para_count, 1);
            prop_assert_eq!(audit.omath_count, 1);
            prop_assert_eq!(audit.alt_content_count, 1);
            prop_assert_eq!(audit.sect_pr_count, 2);
            prop_assert_eq!(audit.footnote_ref_count, 1);
            prop_assert!(xml.contains(r#"<w:gridSpan w:val="2"/>"#));
            prop_assert!(xml.contains(r#"<w:vMerge w:val="restart"/>"#));
            prop_assert!(xml.contains(r#"<w:bookmarkStart w:id="1" w:name="_B1"/>"#));
            prop_assert_eq!(read_zip_part(&out, "word/styles.xml"), styles);
            if is_tracked {
                prop_assert!(audit.empty_tc_count == 0);
            }
            prop_assert_eq!(extract_docx_text(&out).unwrap(), expected.clone());
        }
    }
}
