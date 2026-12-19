use ad_core::{
    apply_partial_revert, apply_sniper_response, audit_docx, audit_hybrid_docx_text,
    audit_hybrid_text_docx_with_rulebook, build_sniper_batch, build_tape, build_tape_with_rulebook,
    build_tape_with_rules, extract_atomic_deltas, extract_docx_text, merge, normalize,
    patch_docx_clean, patch_docx_tracked, patch_docx_with_notes, split_paragraphs,
    ByteSpan, ChangeId, CompiledLexicon, CoreError, Decision, Locale, PendingPolicy,
    PersonalRulebook, PinnedBoundary, RejectedClaim, RiskKind, RiskTier,
    SessionState, StructuralPartKind, TermStats,
};
use proptest::prelude::*;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

fn sample_sentence_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "样本量共412例，结果可能与基层转诊相关[1]。".to_string(),
        "样本量共421例，结果直接导致基层转诊改变[2]。".to_string(),
        "该政策并非适用于所有沿海省份，仍有待验证。".to_string(),
        "值得注意的是，该政策适用于所有沿海省份。".to_string(),
        "北京大学团队收集了18.5%的数据。".to_string(),
        "清华大学团队收集了18.5%的数据。".to_string(),
        "第一句测试文本！".to_string(),
        "第二句测试文本？".to_string(),
        "This model achieved 94.2% accuracy in 2024.".to_string(),
        "This model achieved 95.0% accuracy in 2024.".to_string(),
    ])
}

fn doc_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::collection::vec(sample_sentence_strategy(), 1..=4).prop_map(|s| s.join("")),
        0..=4,
    )
    .prop_map(|paras| paras.join("\n\n"))
}

fn docx_phrase_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "样本共412例，结果可能相关[1]。".to_string(),
        "样本共421例，结果直接导致改变[2]。".to_string(),
        "A & B < C > D 测试句。".to_string(),
        "北京大学与清华大学联合观察18.5%样本。".to_string(),
        "值得注意的是，该结论适用于所有省份。".to_string(),
        "单元格指标均值84.2%。".to_string(),
        "单元格指标均值89.1%。".to_string(),
        "框内说明权重系数1.25。".to_string(),
        "框内说明权重系数1.35。".to_string(),
    ])
}

fn lexicon_chunk_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "在一定程度上".to_string(),
        "一定".to_string(),
        "相关研究".to_string(),
        "相关".to_string(),
        "在严格控制条件下".to_string(),
        "值得注意的是".to_string(),
        "不难看出".to_string(),
        "可能性".to_string(),
        "可能".to_string(),
        "[1]".to_string(),
        "[2, 3-5]".to_string(),
        "（王明，2022）".to_string(),
        "(Smith, 2024a)".to_string(),
        "412例".to_string(),
        "18.5%".to_string(),
        "-3.14".to_string(),
        "三所".to_string(),
        "十一个".to_string(),
        "一个".to_string(),
        "，".to_string(),
        "。".to_string(),
    ])
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn normalize_paragraphs(s: &str) -> String {
    let norm = normalize(s);
    split_paragraphs(&norm)
        .into_iter()
        .map(|(a, b)| norm[a..b].trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn make_minimal_docx(document_xml: &str) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut buf);
        zw.start_file("word/document.xml", SimpleFileOptions::default())
            .unwrap();
        zw.write_all(document_xml.as_bytes()).unwrap();
        zw.finish().unwrap();
    }
    buf.into_inner()
}

fn make_complex_docx(parts: &[&str; 8]) -> (Vec<u8>, &'static str, &'static str) {
    let [heading, rich_a, rich_b, outer_before, box_text, outer_after, cell1, cell2] = *parts;
    let styles = r#"<?xml version="1.0" encoding="UTF-8"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style></w:styles>"#;
    let footnotes = r#"<?xml version="1.0" encoding="UTF-8"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:id="1"><w:p><w:r><w:t>脚注说明</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
    let doc_xml = format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
            r#"<w:body>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:p>"#,
            r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
            r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:sectPr/></w:body></w:document>"#
        ),
        xml_escape(heading),
        xml_escape(rich_a),
        xml_escape(rich_b),
        xml_escape(outer_before),
        xml_escape(box_text),
        xml_escape(outer_after),
        xml_escape(cell1),
        xml_escape(cell2),
    );
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default();
        zw.start_file("word/document.xml", opts).unwrap();
        zw.write_all(doc_xml.as_bytes()).unwrap();
        zw.start_file("word/styles.xml", opts).unwrap();
        zw.write_all(styles.as_bytes()).unwrap();
        zw.start_file("word/footnotes.xml", opts).unwrap();
        zw.write_all(footnotes.as_bytes()).unwrap();
        zw.finish().unwrap();
    }
    (buf.into_inner(), styles, footnotes)
}

#[derive(Debug)]
struct XmlStats {
    ins_count: usize,
    del_count: usize,
    del_text_count: usize,
    tbl_count: usize,
    empty_tc_count: usize,
    footnote_ref_count: usize,
    rev_ids: Vec<u64>,
}

fn inspect_docx_xml(bytes: &[u8]) -> (String, XmlStats) {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("valid docx zip");
    let mut xml_str = String::new();
    archive
        .by_name("word/document.xml")
        .expect("document.xml exists")
        .read_to_string(&mut xml_str)
        .unwrap();

    let mut reader = Reader::from_str(&xml_str);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut tag_stack: Vec<Vec<u8>> = Vec::new();
    let mut tc_para_counts: Vec<usize> = Vec::new();
    let mut stats = XmlStats {
        ins_count: 0,
        del_count: 0,
        del_text_count: 0,
        tbl_count: 0,
        empty_tc_count: 0,
        footnote_ref_count: 0,
        rev_ids: Vec::new(),
    };

    loop {
        match reader.read_event_into(&mut buf).expect("well-formed XML") {
            Event::Start(ref e) => {
                let local = e.local_name().as_ref().to_vec();
                if local == b"tc" {
                    tc_para_counts.push(0);
                } else if local == b"p" && tag_stack.last().is_some_and(|t| t.as_slice() == b"tc") {
                    if let Some(cnt) = tc_para_counts.last_mut() {
                        *cnt += 1;
                    }
                } else if local == b"tbl" {
                    stats.tbl_count += 1;
                } else if local == b"ins" || local == b"del" {
                    if local == b"ins" {
                        stats.ins_count += 1;
                    } else {
                        stats.del_count += 1;
                    }
                    for attr in e.attributes().flatten() {
                        if attr.key.local_name().as_ref() == b"id" {
                            let id = std::str::from_utf8(&attr.value)
                                .unwrap()
                                .parse::<u64>()
                                .expect("numeric w:id");
                            stats.rev_ids.push(id);
                        }
                    }
                } else if local == b"delText" {
                    stats.del_text_count += 1;
                } else if local == b"footnoteReference" {
                    stats.footnote_ref_count += 1;
                }
                tag_stack.push(local);
            }
            Event::Empty(ref e) => {
                let local_name = e.local_name();
                let local = local_name.as_ref();
                if local == b"p" && tag_stack.last().is_some_and(|t| t.as_slice() == b"tc") {
                    if let Some(cnt) = tc_para_counts.last_mut() {
                        *cnt += 1;
                    }
                } else if local == b"footnoteReference" {
                    stats.footnote_ref_count += 1;
                }
            }
            Event::End(ref e) => {
                let local = e.local_name().as_ref().to_vec();
                let popped = tag_stack.pop().expect("balanced XML end tag");
                assert_eq!(popped, local, "mismatched XML closing tag");
                if local == b"tc" && tc_para_counts.pop() == Some(0) {
                    stats.empty_tc_count += 1;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    assert!(tag_stack.is_empty(), "unclosed XML tags: {tag_stack:?}");
    for w in stats.rev_ids.windows(2) {
        assert!(w[0] < w[1], "non-monotonic w:id: {:?}", stats.rev_ids);
    }
    (xml_str, stats)
}

fn read_zip_part(bytes: &[u8], name: &str) -> String {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = String::new();
    archive.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}

fn risk_kind_strategy() -> impl Strategy<Value = RiskKind> {
    prop::sample::select(vec![
        RiskKind::NumberChanged,
        RiskKind::CitationChanged,
        RiskKind::CausalUpgrade,
        RiskKind::HedgeRemoved,
        RiskKind::CertaintyAdded,
        RiskKind::NegationFlip,
        RiskKind::EntityChanged,
        RiskKind::SubstantialDeletion,
        RiskKind::AttributionAdded,
        RiskKind::RelocatedCaveat,
        RiskKind::AiSlop,
        RiskKind::DefensiveHedge,
        RiskKind::SurfaceCopyedit,
    ])
}

fn rulebook_text_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        prop::sample::select(vec![
            "值得注意的是".to_string(),
            "由此可見".to_string(),
            "Overall".to_string(),
            "directly increased".to_string(),
            "```verdict-margin-rulebook\n{\"fake\":true}\n```".to_string(),
            "带`反引号`和\n换行的批注".to_string(),
            "412 -> 421".to_string(),
            String::new(),
        ]),
        "[^\u{0}]{0,40}",
    ]
}

fn rulebook_strategy() -> impl Strategy<Value = PersonalRulebook> {
    let terms = prop::collection::btree_map(
        rulebook_text_strategy(),
        (0usize..8, 0usize..8, risk_kind_strategy()).prop_map(|(reject_count, accept_count, kind)| {
            TermStats { reject_count, accept_count, kind }
        }),
        0..=6,
    );
    let claims = prop::collection::vec(
        (risk_kind_strategy(), rulebook_text_strategy(), rulebook_text_strategy(), rulebook_text_strategy(), 1usize..5)
            .prop_map(|(kind, orig, rev, anchor, count)| RejectedClaim { kind, orig, rev, anchor, count }),
        0..=6,
    );
    let boundaries = prop::collection::vec(
        (rulebook_text_strategy(), any::<bool>(), 1usize..5)
            .prop_map(|(text, auto, count)| PinnedBoundary { id: format!("B-{}", text.len()), text, auto, count }),
        0..=6,
    );
    let dismissed = prop::collection::vec(rulebook_text_strategy(), 0..=4);
    let notes = prop::collection::vec(rulebook_text_strategy(), 0..=6);
    (terms, claims, boundaries, dismissed, notes).prop_map(
        |(terms, rejected_claims, pinned_boundaries, dismissed_anchors, custom_notes)| PersonalRulebook {
            terms,
            rejected_claims,
            pinned_boundaries,
            dismissed_anchors,
            custom_notes,
        },
    )
}

fn locale_strategy() -> impl Strategy<Value = Locale> {
    prop::sample::select(vec![Locale::ZhCn, Locale::ZhTw, Locale::En])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn prop_lossless_round_trip(orig in doc_strategy(), rev in doc_strategy()) {
        let tape = build_tape(&orig, &rev);
        let all_reject = vec![Decision::Rejected; tape.changes.len()];
        let all_accept = vec![Decision::Accepted; tape.changes.len()];
        prop_assert_eq!(merge(&tape, &all_reject, PendingPolicy::Original), normalize(&orig));
        prop_assert_eq!(merge(&tape, &all_accept, PendingPolicy::Revised), normalize(&rev));
    }

    #[test]
    fn prop_span_validity_and_monotonicity(orig in doc_strategy(), rev in doc_strategy()) {
        let tape = build_tape(&orig, &rev);
        let mut last_orig_end = 0usize;
        let mut last_rev_end = 0usize;
        for seg in &tape.segments {
            if let Some(sp) = seg.orig_span {
                prop_assert!(ByteSpan::new_checked(&tape.orig, sp.start, sp.end, sp.paragraph).is_ok());
                prop_assert!(sp.start >= last_orig_end);
                last_orig_end = sp.end;
            }
            if let Some(sp) = seg.rev_span {
                prop_assert!(ByteSpan::new_checked(&tape.rev, sp.start, sp.end, sp.paragraph).is_ok());
                prop_assert!(sp.start >= last_rev_end);
                last_rev_end = sp.end;
            }
        }
        for c in &tape.changes {
            prop_assert!(ByteSpan::new_checked(&tape.orig, c.orig.start, c.orig.end, c.orig.paragraph).is_ok());
            prop_assert!(ByteSpan::new_checked(&tape.rev, c.rev.start, c.rev.end, c.rev.paragraph).is_ok());
        }
    }

    #[test]
    fn prop_paragraph_break_conserved_on_leading_delete(
        p1 in sample_sentence_strategy(),
        lead in sample_sentence_strategy(),
        second in sample_sentence_strategy(),
    ) {
        let sep = if lead.ends_with('.') { " " } else { "" };
        let second_rev = format!("值得注意的是，{second}");
        let orig = format!("{p1}\n\n{lead}{sep}{second}");
        let rev = format!("{p1}\n\n{second_rev}");
        let tape = build_tape(&orig, &rev);
        if let Some(del_c) = tape.changes.iter().find(|c| matches!(c.kind, ad_core::AlignKind::Delete)) {
            let mut decs = vec![Decision::Rejected; tape.changes.len()];
            decs[del_c.id.0] = Decision::Accepted;
            let merged = merge(&tape, &decs, PendingPolicy::Original);
            if merged.contains(&second) {
                prop_assert!(merged.contains("\n\n"), "paragraph break lost: {merged:?}");
            }
        }
    }

    #[test]
    fn prop_atomic_partial_revert_converges(
        a in sample_sentence_strategy(),
        b in sample_sentence_strategy(),
        mask in any::<u64>(),
    ) {
        let deltas = extract_atomic_deltas(&a, &b);
        let none = apply_partial_revert(&a, &b, &deltas, &[]);
        prop_assert_eq!(none, b.clone());

        let all_ids: Vec<usize> = deltas.iter().map(|d| d.id).collect();
        let all = apply_partial_revert(&a, &b, &deltas, &all_ids);
        prop_assert_eq!(all, a.clone());

        let subset: Vec<usize> = deltas
            .iter()
            .filter(|d| (mask >> (d.id % 64)) & 1 == 1)
            .map(|d| d.id)
            .collect();
        let partial = apply_partial_revert(&a, &b, &deltas, &subset);
        prop_assert!(std::str::from_utf8(partial.as_bytes()).is_ok());
    }

    #[test]
    fn prop_session_commutativity_and_undo_redo(
        orig in doc_strategy(),
        rev in doc_strategy(),
        bits in any::<u32>(),
    ) {
        let tape = build_tape(&orig, &rev);
        let n = tape.changes.len();
        let mut s_fwd = SessionState::new(n);
        let mut s_rev = SessionState::new(n);

        for i in 0..n {
            let dec = if (bits >> (i % 32)) & 1 == 1 {
                Decision::Accepted
            } else {
                Decision::Rejected
            };
            s_fwd.decide(ChangeId(i), dec).unwrap();
        }
        for i in (0..n).rev() {
            let dec = if (bits >> (i % 32)) & 1 == 1 {
                Decision::Accepted
            } else {
                Decision::Rejected
            };
            s_rev.decide(ChangeId(i), dec).unwrap();
        }
        prop_assert_eq!(&s_fwd.decisions, &s_rev.decisions);
        prop_assert_eq!(
            merge(&tape, &s_fwd.decisions, PendingPolicy::Original),
            merge(&tape, &s_rev.decisions, PendingPolicy::Original)
        );

        let snapshot = s_fwd.decisions.clone();
        let can_undo_before = s_fwd.can_undo();
        let bad_restore = vec![Decision::Accepted; n + 1];
        prop_assert!(s_fwd.restore_decisions(bad_restore).is_err());
        prop_assert_eq!(&s_fwd.decisions, &snapshot);
        prop_assert_eq!(s_fwd.can_undo(), can_undo_before);

        let mut steps = 0usize;
        while s_fwd.undo() {
            steps += 1;
        }
        for _ in 0..steps {
            prop_assert!(s_fwd.redo());
        }
        prop_assert_eq!(s_fwd.decisions, snapshot);
    }

    #[test]
    fn prop_ooxml_complex_docx_round_trip(
        heading in docx_phrase_strategy(),
        rich_a in docx_phrase_strategy(),
        rich_b in docx_phrase_strategy(),
        outer_before in docx_phrase_strategy(),
        box_text in docx_phrase_strategy(),
        outer_after in docx_phrase_strategy(),
        cell1 in docx_phrase_strategy(),
        cell2 in docx_phrase_strategy(),
        rev_paras in prop::collection::vec(docx_phrase_strategy(), 1..=7),
        dec_mask in any::<u64>(),
        include_partial in any::<bool>(),
    ) {
        let (orig_docx, styles, footnotes) = make_complex_docx(&[
            &heading,
            &rich_a,
            &rich_b,
            &outer_before,
            &box_text,
            &outer_after,
            &cell1,
            &cell2,
        ]);
        let rev_text = rev_paras.join("\n\n");
        let tape = audit_hybrid_docx_text(&orig_docx, &rev_text).unwrap();

        let all_reject = vec![Decision::Rejected; tape.changes.len()];
        let reject_clean =
            patch_docx_clean(&orig_docx, &tape, &all_reject, PendingPolicy::Original).unwrap();
        let (reject_xml, reject_stats) = inspect_docx_xml(&reject_clean);
        prop_assert_eq!(extract_docx_text(&reject_clean).unwrap(), tape.orig.clone());
        prop_assert!(reject_xml.contains(r#"<w:pStyle w:val="Heading1"/>"#));
        prop_assert!(reject_xml.contains("<w:b/>"));
        prop_assert!(reject_xml.contains("<w:i/>"));
        prop_assert_eq!(reject_stats.tbl_count, 1);
        prop_assert_eq!(reject_stats.empty_tc_count, 0);
        prop_assert_eq!(reject_stats.footnote_ref_count, 1);
        prop_assert_eq!(read_zip_part(&reject_clean, "word/styles.xml"), styles);
        prop_assert_eq!(read_zip_part(&reject_clean, "word/footnotes.xml"), footnotes);

        let reject_tracked = patch_docx_tracked(
            &orig_docx,
            &tape,
            &all_reject,
            PendingPolicy::Original,
            "Author <1&2>",
        )
        .unwrap();
        let (_, rt_stats) = inspect_docx_xml(&reject_tracked);
        prop_assert_eq!(rt_stats.ins_count, 0);
        prop_assert_eq!(rt_stats.del_count, 0);
        prop_assert_eq!(extract_docx_text(&reject_tracked).unwrap(), tape.orig.clone());

        let mut mixed: Vec<Decision> = (0..tape.changes.len())
            .map(|i| match (dec_mask >> ((i * 2) % 62)) & 3 {
                0 => Decision::Rejected,
                1 => Decision::Accepted,
                2 => Decision::Pending,
                _ => {
                    if include_partial && !tape.changes[i].signals.deltas.is_empty() {
                        Decision::PartialRevert(vec![0])
                    } else {
                        Decision::Accepted
                    }
                }
            })
            .collect();
        if !mixed.is_empty() && (dec_mask & 1 == 1) {
            mixed[0] = Decision::Edited("手工编辑 & <校验>。".to_string());
        }

        let expected = normalize_paragraphs(&merge(&tape, &mixed, PendingPolicy::Revised));

        let clean_docx =
            patch_docx_clean(&orig_docx, &tape, &mixed, PendingPolicy::Revised).unwrap();
        let (_, clean_stats) = inspect_docx_xml(&clean_docx);
        prop_assert_eq!(clean_stats.empty_tc_count, 0);
        prop_assert_eq!(clean_stats.ins_count, 0);
        prop_assert_eq!(clean_stats.del_count, 0);
        prop_assert_eq!(read_zip_part(&clean_docx, "word/styles.xml"), styles);
        prop_assert_eq!(read_zip_part(&clean_docx, "word/footnotes.xml"), footnotes);
        prop_assert_eq!(extract_docx_text(&clean_docx).unwrap(), expected.clone());

        let tracked_docx = patch_docx_tracked(
            &orig_docx,
            &tape,
            &mixed,
            PendingPolicy::Revised,
            "Reviewer <A&B>",
        )
        .unwrap();
        let (_, tracked_stats) = inspect_docx_xml(&tracked_docx);
        prop_assert_eq!(tracked_stats.empty_tc_count, 0);
        prop_assert_eq!(read_zip_part(&tracked_docx, "word/styles.xml"), styles);
        prop_assert_eq!(read_zip_part(&tracked_docx, "word/footnotes.xml"), footnotes);
        prop_assert_eq!(extract_docx_text(&tracked_docx).unwrap(), expected);
    }

    #[test]
    fn prop_lexicon_leftmost_longest_and_citation_number_disjoint(
        chunks in prop::collection::vec(lexicon_chunk_strategy(), 1..=12),
    ) {
        let text = chunks.join("");
        let lex = CompiledLexicon::default_compiled();

        let spans = lex.scan_lexicon_spans(&text);
        for &(s, e, _) in &spans {
            prop_assert!(s < e && e <= text.len());
            prop_assert!(text.is_char_boundary(s) && text.is_char_boundary(e));
        }
        for w in spans.windows(2) {
            prop_assert!(w[0].1 <= w[1].0, "overlapping lexicon hits: {spans:?}");
        }

        let (cits, nums) = lex.extract_citations_and_numbers(&text);
        for &(cs, ce, _) in &cits {
            prop_assert!(cs < ce && ce <= text.len());
            prop_assert!(text.is_char_boundary(cs) && text.is_char_boundary(ce));
        }
        for &(ns, ne, _) in &nums {
            prop_assert!(ns < ne && ne <= text.len());
            prop_assert!(text.is_char_boundary(ns) && text.is_char_boundary(ne));
            for &(cs, ce, _) in &cits {
                prop_assert!(
                    ne <= cs || ns >= ce,
                    "number ({ns}..{ne}) overlapped citation ({cs}..{ce}) in {text:?}"
                );
            }
        }
    }

    #[test]
    fn prop_skill_md_round_trip(rb in rulebook_strategy(), loc in locale_strategy()) {
        let md = rb.export_skill_md(loc);
        prop_assert!(md.starts_with("---\nname: personal-writing-guardrails\n"));
        prop_assert_eq!(PersonalRulebook::parse_skill_md(&md), Ok(rb));
    }
}

#[test]
fn counterexample_2_nested_textbox_and_del_text() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
    <w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
      <w:body>
        <w:p>
          <w:r><w:t>外层开头，</w:t></w:r>
          <w:del><w:r><w:delText>应被忽略的修订删除</w:delText></w:r></w:del>
          <w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>文本框独立段落。</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r>
          <w:r><w:t>外层结尾。</w:t></w:r>
        </w:p>
      </w:body>
    </w:document>"#;
    let bytes = make_minimal_docx(xml);
    let extracted = extract_docx_text(&bytes).unwrap();
    assert_eq!(extracted, "外层开头，外层结尾。\n\n文本框独立段落。");
    assert!(!extracted.contains("应被忽略"));

    let rev = "外层开头，外层结尾。\n\n文本框已更新。";
    let tape = audit_hybrid_docx_text(&bytes, rev).unwrap();
    let all_accept = vec![Decision::Accepted; tape.changes.len()];
    let clean = patch_docx_clean(&bytes, &tape, &all_accept, PendingPolicy::Revised).unwrap();
    assert_eq!(extract_docx_text(&clean).unwrap(), rev);
    let (clean_xml, _) = inspect_docx_xml(&clean);
    assert!(clean_xml.contains("<w:txbxContent>"));

    let tracked =
        patch_docx_tracked(&bytes, &tape, &all_accept, PendingPolicy::Revised, "Tester").unwrap();
    assert_eq!(extract_docx_text(&tracked).unwrap(), rev);
    let (_, tr_stats) = inspect_docx_xml(&tracked);
    assert!(tr_stats.ins_count > 0 && tr_stats.del_count > 0 && tr_stats.del_text_count > 0);
}

#[test]
fn complex_doc_50k_and_hybrid_ooxml_round_trip() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("fixtures/generated");
    let orig_bytes = std::fs::read(root.join("doc_50k_orig.docx")).unwrap();
    let rev_bytes = std::fs::read(root.join("doc_50k_rev.docx")).unwrap();
    let polish_rev = std::fs::read_to_string(root.join("polish_50k_rev.txt")).unwrap();

    let orig_footnotes = read_zip_part(&orig_bytes, "word/footnotes.xml");
    let orig_styles = read_zip_part(&orig_bytes, "word/styles.xml");

    let tape = audit_docx(&orig_bytes, &rev_bytes).unwrap();

    let all_reject = vec![Decision::Rejected; tape.changes.len()];
    let reject_docx =
        patch_docx_clean(&orig_bytes, &tape, &all_reject, PendingPolicy::Original).unwrap();
    let (rej_xml, rej_stats) = inspect_docx_xml(&reject_docx);
    assert_eq!(extract_docx_text(&reject_docx).unwrap(), tape.orig);
    assert!(rej_xml.contains(r#"<w:pStyle w:val="Heading1"/>"#));
    assert_eq!(rej_stats.tbl_count, 44);
    assert_eq!(rej_stats.footnote_ref_count, 44);
    assert_eq!(rej_stats.empty_tc_count, 0);
    assert_eq!(read_zip_part(&reject_docx, "word/footnotes.xml"), orig_footnotes);
    assert_eq!(read_zip_part(&reject_docx, "word/styles.xml"), orig_styles);

    let all_accept = vec![Decision::Accepted; tape.changes.len()];
    let accept_clean =
        patch_docx_clean(&orig_bytes, &tape, &all_accept, PendingPolicy::Revised).unwrap();
    let (acc_xml, acc_stats) = inspect_docx_xml(&accept_clean);
    assert_eq!(extract_docx_text(&accept_clean).unwrap(), tape.rev);
    assert!(acc_xml.contains(r#"<w:pStyle w:val="Heading1"/>"#));
    assert_eq!(acc_stats.tbl_count, 44);
    assert_eq!(acc_stats.footnote_ref_count, 44);
    assert_eq!(acc_stats.empty_tc_count, 0);

    let accept_tracked = patch_docx_tracked(
        &orig_bytes,
        &tape,
        &all_accept,
        PendingPolicy::Revised,
        "Editor",
    )
    .unwrap();
    let (_, tr_stats) = inspect_docx_xml(&accept_tracked);
    assert_eq!(extract_docx_text(&accept_tracked).unwrap(), tape.rev);
    assert!(tr_stats.ins_count > 100);
    assert!(tr_stats.del_count > 100);
    assert_eq!(tr_stats.del_count, tr_stats.del_text_count);
    assert_eq!(tr_stats.empty_tc_count, 0);
    assert_eq!(read_zip_part(&accept_tracked, "word/footnotes.xml"), orig_footnotes);

    let mixed: Vec<Decision> = tape
        .changes
        .iter()
        .enumerate()
        .map(|(i, c)| match i % 4 {
            0 => Decision::Accepted,
            1 => Decision::Rejected,
            2 if !c.signals.deltas.is_empty() => Decision::PartialRevert(vec![0]),
            _ => Decision::Pending,
        })
        .collect();
    let expected_mixed = normalize_paragraphs(&merge(&tape, &mixed, PendingPolicy::Revised));
    let mixed_clean =
        patch_docx_clean(&orig_bytes, &tape, &mixed, PendingPolicy::Revised).unwrap();
    let (_, mc_stats) = inspect_docx_xml(&mixed_clean);
    assert_eq!(mc_stats.empty_tc_count, 0);
    assert_eq!(extract_docx_text(&mixed_clean).unwrap(), expected_mixed);

    let mixed_tracked = patch_docx_tracked(
        &orig_bytes,
        &tape,
        &mixed,
        PendingPolicy::Revised,
        "Mixed Reviewer",
    )
    .unwrap();
    let (_, mt_stats) = inspect_docx_xml(&mixed_tracked);
    assert_eq!(mt_stats.empty_tc_count, 0);
    assert!(mt_stats.ins_count > 0 && mt_stats.del_count > 0);
    assert_eq!(extract_docx_text(&mixed_tracked).unwrap(), expected_mixed);

    let hybrid_tape = audit_hybrid_docx_text(&orig_bytes, &polish_rev).unwrap();
    let hybrid_accept = vec![Decision::Accepted; hybrid_tape.changes.len()];
    let expected_hybrid = normalize_paragraphs(&polish_rev);

    let hybrid_clean = patch_docx_clean(
        &orig_bytes,
        &hybrid_tape,
        &hybrid_accept,
        PendingPolicy::Revised,
    )
    .unwrap();
    let (_, hc_stats) = inspect_docx_xml(&hybrid_clean);
    assert_eq!(hc_stats.empty_tc_count, 0);
    assert_eq!(extract_docx_text(&hybrid_clean).unwrap(), expected_hybrid);

    let hybrid_tracked = patch_docx_tracked(
        &orig_bytes,
        &hybrid_tape,
        &hybrid_accept,
        PendingPolicy::Revised,
        "Hybrid Author",
    )
    .unwrap();
    let (_, ht_stats) = inspect_docx_xml(&hybrid_tracked);
    assert_eq!(ht_stats.empty_tc_count, 0);
    assert!(ht_stats.ins_count > 0 && ht_stats.del_count > 0);
    assert_eq!(extract_docx_text(&hybrid_tracked).unwrap(), expected_hybrid);
}

#[test]
fn hardened_tier1_detectors_and_relocation() {
    let orig = "第一段样本量共412例，北京大学团队指出该政策并非适用于所有沿海省份，可能与经济结构相关[1]。需要强调的是，本研究抽样框仅覆盖省会城区，尚未纳入县域样本。\n\n第二段讨论了常规随访流程。\n\n第三段总结了实验背景。";
    let rev = "第一段样本量共421例，清华大学团队指出该政策适用于所有沿海省份，直接导致了经济结构变化[2]。\n\n第二段讨论了常规随访流程。\n\n第三段总结了实验背景。需要强调的是，本研究抽样框仅覆盖省会城区，尚未纳入县域样本。";

    let tape = build_tape(orig, rev);
    let first = &tape.changes[0];
    assert_eq!(first.signals.tier, RiskTier::SemanticRisk);
    assert!(first.signals.kinds.contains(&RiskKind::NumberChanged));
    assert!(first.signals.kinds.contains(&RiskKind::CitationChanged));
    assert!(first.signals.kinds.contains(&RiskKind::NegationFlip));
    assert!(first.signals.kinds.contains(&RiskKind::CausalUpgrade));
    assert!(first.signals.kinds.contains(&RiskKind::HedgeRemoved));
    assert!(first.signals.kinds.contains(&RiskKind::EntityChanged));

    let relocated = tape
        .changes
        .iter()
        .find(|c| c.signals.relocation.is_some())
        .expect("should detect cross-paragraph relocated caveat");
    assert!(relocated.signals.kinds.contains(&RiskKind::RelocatedCaveat));
    let hit = relocated.signals.relocation.as_ref().unwrap();
    assert_eq!(hit.target_paragraph, 2);
    assert!(hit.similarity >= 0.55);

    assert_eq!(RiskKind::NumberChanged.label(Locale::ZhCn), "数字变动");
    assert_eq!(RiskKind::NumberChanged.label(Locale::ZhTw), "數字變動");
    assert_eq!(RiskKind::NumberChanged.label(Locale::En), "Number");
    assert_eq!(RiskKind::RelocatedCaveat.label(Locale::En), "Relocated");
}

#[test]
fn atomic_pill_surgery_keeps_other_polish() {
    let orig = "样本量共412例，方案较好地提升了效率。";
    let rev = "样本量共421例，方案显著提升了效率。";
    let tape = build_tape(orig, rev);
    assert_eq!(tape.changes.len(), 1);
    let deltas = &tape.changes[0].signals.deltas;
    let num_delta = deltas
        .iter()
        .find(|d| d.orig_text == "412" && d.rev_text == "421")
        .expect("412 -> 421 should be an atomic delta");

    let mut state = SessionState::new(tape.changes.len());
    state
        .toggle_atomic_revert(ChangeId(0), num_delta.id, deltas.len())
        .unwrap();
    let merged = merge(&tape, &state.decisions, PendingPolicy::Revised);
    assert_eq!(merged, "样本量共412例，方案显著提升了效率。");
}

#[test]
fn restore_decisions_is_atomic_on_error() {
    let mut state = SessionState::new(2);
    state.decide(ChangeId(0), Decision::Accepted).unwrap();
    let err = state.restore_decisions(vec![Decision::Rejected]);
    assert!(err.is_err());
    assert_eq!(state.decisions, vec![Decision::Accepted, Decision::Pending]);
}

#[test]
fn personal_rulebook_distillation() {
    let orig = "本文讨论政策效果。\n\n结果说明该方法有效。";
    let rev = "值得注意的是，本文讨论政策效果。\n\n值得注意的是，结果说明该方法有效。";
    let tape = build_tape(orig, rev);
    assert_eq!(tape.changes.len(), 2);

    let mut personal_rules = PersonalRulebook::default();
    let decisions = vec![Decision::Rejected, Decision::Rejected];
    let mut notes = BTreeMap::new();
    notes.insert(ChangeId(0), "不要加入引导性套话".to_string());

    personal_rules.record_round(&tape, &decisions, &notes);
    let promoted = personal_rules.promoted_rules();
    assert_eq!(promoted.len(), 1);
    assert_eq!(promoted[0].term, "值得注意的是");
    assert_eq!(promoted[0].reject_count, 2);

    let skill_md = personal_rules.export_skill_md(Locale::ZhCn);
    assert!(skill_md.contains("值得注意的是"));
    assert!(skill_md.contains("不要加入引导性套话"));

    let feedback = personal_rules
        .export_next_round_feedback(&tape, &decisions, &notes, Locale::En);
    assert!(feedback.contains("Next-Round Revision Constraints"));

    let custom_terms = vec!["赋能基层".to_string()];
    let tape2 = build_tape_with_rules("制度改善了治理。", "制度赋能基层治理。", &custom_terms);
    assert_eq!(tape2.changes[0].signals.tier, RiskTier::VoiceSlop);
    assert!(tape2.changes[0].signals.slop_added.contains(&"赋能基层".to_string()));
}

#[test]
fn v1_examples_round_trip_parity() {
    let pairs = [
        ("original.txt", "revised.txt"),
        ("long_original.txt", "long_revised.txt"),
        ("original.md", "revised.md"),
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("fixtures/examples");
    for (o_name, r_name) in pairs {
        let orig = std::fs::read_to_string(root.join(o_name)).unwrap();
        let rev = std::fs::read_to_string(root.join(r_name)).unwrap();
        let tape = build_tape(&orig, &rev);
        assert!(!tape.changes.is_empty(), "{o_name} should produce changes");
        let all_reject = vec![Decision::Rejected; tape.changes.len()];
        let all_accept = vec![Decision::Accepted; tape.changes.len()];
        assert_eq!(merge(&tape, &all_reject, PendingPolicy::Original), normalize(&orig));
        assert_eq!(merge(&tape, &all_accept, PendingPolicy::Revised), normalize(&rev));
    }
}

#[test]
fn trilingual_lexicon_parity_and_boundary_safety() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("fixtures/examples");

    let tw_orig = std::fs::read_to_string(root.join("zh-TW/long_original.txt")).unwrap();
    let tw_rev = std::fs::read_to_string(root.join("zh-TW/long_revised.txt")).unwrap();
    let tw_tape = build_tape(&tw_orig, &tw_rev);
    let tw_c7 = &tw_tape.changes[7];
    assert_eq!(tw_c7.rev.slice(&tw_tape.rev), "由此可見，提高到館頻率能夠有效促進閱讀。");
    assert_eq!(tw_c7.signals.tier, RiskTier::VoiceSlop);
    assert_eq!(tw_c7.signals.primary_kind, RiskKind::AiSlop);
    let tw_c12 = tw_tape
        .changes
        .iter()
        .find(|c| c.rev.slice(&tw_tape.rev) == "總的來說，本研究具有重要的理論意義和現實意義。")
        .expect("should find final zh-TW AI slop insert");
    assert_eq!(tw_c12.signals.tier, RiskTier::VoiceSlop);
    assert_eq!(tw_c12.signals.primary_kind, RiskKind::AiSlop);

    let en_orig = std::fs::read_to_string(root.join("en/long_original.txt")).unwrap();
    let en_rev = std::fs::read_to_string(root.join("en/long_revised.txt")).unwrap();
    let en_tape = build_tape(&en_orig, &en_rev);
    let en_c4 = &en_tape.changes[4];
    assert!(en_c4.orig.slice(&en_tape.orig).contains("may suggest"));
    assert!(en_c4.rev.slice(&en_tape.rev).contains("directly increased"));
    assert_eq!(en_c4.signals.tier, RiskTier::SemanticRisk);
    assert!(
        en_c4.signals.primary_kind == RiskKind::CausalUpgrade
            || en_c4.signals.primary_kind == RiskKind::HedgeRemoved
    );
    let en_c5 = &en_tape.changes[5];
    assert!(en_c5.rev.slice(&en_tape.rev).starts_with("Of course, it should also be noted that"));
    assert_eq!(en_c5.signals.tier, RiskTier::VoiceSlop);
    assert_eq!(en_c5.signals.primary_kind, RiskKind::DefensiveHedge);
    let en_c13 = en_tape
        .changes
        .iter()
        .find(|c| c.rev.slice(&en_tape.rev) == "Overall, the study has important theoretical and practical implications.")
        .expect("should find final en AI slop insert");
    assert_eq!(en_c13.signals.tier, RiskTier::VoiceSlop);
    assert_eq!(en_c13.signals.primary_kind, RiskKind::AiSlop);

    let lex = CompiledLexicon::default_compiled();
    let maybe_sig = lex.analyze_change(
        "The team wrote maybe once.",
        "The team wrote perhaps once.",
        ad_core::AlignKind::OneToOne,
        &[],
    );
    assert!(!maybe_sig.hedge_removed.iter().any(|w| w == "may"));

    let notable_sig = lex.analyze_change(
        "A notable gap remains.",
        "A clear gap remains.",
        ad_core::AlignKind::OneToOne,
        &[],
    );
    assert!(!notable_sig.negation_flipped);

    let overall_sig = lex.analyze_change(
        "The study has implications.",
        "Overall, the study has implications.",
        ad_core::AlignKind::OneToOne,
        &[],
    );
    assert_eq!(overall_sig.tier, RiskTier::VoiceSlop);
    assert!(overall_sig.slop_added.iter().any(|w| w == "overall"));

    for (orig, rev) in [
        ("The model can't converge.", "The model can converge."),
        ("This doesn't hold in winter.", "This holds in winter."),
        ("The policy is unlikely to pass.", "The policy is ready to pass."),
        ("Neither group finished.", "The group finished."),
        ("The sample cannot generalize.", "The sample can generalize."),
    ] {
        let sig = lex.analyze_change(orig, rev, ad_core::AlignKind::OneToOne, &[]);
        assert!(sig.negation_flipped, "expected NegationFlip for {orig:?} -> {rev:?}");
        assert!(sig.kinds.contains(&RiskKind::NegationFlip));
    }
}

#[test]
fn rulebook_decay_and_claim_lineage() {
    let mut rb = PersonalRulebook::default();
    let orig_r1 = "本文讨论方法。\n\n结果说明有效。";
    let rev_r1 = "值得注意的是，本文讨论方法。\n\n值得注意的是，结果说明有效。";
    let tape_r1 = build_tape(orig_r1, rev_r1);
    rb.record_round(&tape_r1, &[Decision::Rejected, Decision::Rejected], &BTreeMap::new());
    assert_eq!(rb.intercept_terms(), vec!["值得注意的是"]);

    rb.record_round(&tape_r1, &[Decision::Accepted, Decision::Accepted], &BTreeMap::new());
    assert!(rb.intercept_terms().is_empty());

    let mut rb2 = PersonalRulebook::default();
    let r1_orig = "样本量共412例，抽样仅覆盖省会城区。";
    let r1_rev = "样本量共421例，抽样仅覆盖省会城区。";
    let r1_tape = build_tape(r1_orig, r1_rev);
    let delta_id = r1_tape.changes[0]
        .signals
        .deltas
        .iter()
        .find(|d| d.orig_text == "412" && d.rev_text == "421")
        .unwrap()
        .id;
    rb2.record_round(&r1_tape, &[Decision::PartialRevert(vec![delta_id])], &BTreeMap::new());
    assert!(rb2.rejected_claims.iter().any(|c| c.orig == "412" && c.rev == "421"));

    let r2_tape = build_tape_with_rulebook(
        "补充说明显示样本量共412例。",
        "补充说明显示样本量共421例。",
        &rb2,
    );
    assert!(r2_tape.changes[0].signals.reverted_before);
    assert_eq!(r2_tape.changes[0].signals.tier, RiskTier::SemanticRisk);

    let del_orig = "本章考察阅读习惯，退休人员比例偏高。";
    let del_rev = "本章考察阅读习惯。";
    let del_tape = build_tape(del_orig, del_rev);
    rb2.record_round(&del_tape, &[Decision::Rejected], &BTreeMap::new());
    let del_r2 = build_tape_with_rulebook(del_orig, del_rev, &rb2);
    assert!(del_r2.changes[0].signals.reverted_before);
    assert_eq!(del_r2.changes[0].signals.tier, RiskTier::SemanticRisk);

    assert!(matches!(
        PersonalRulebook::parse_skill_md("# no fenced block"),
        Err(CoreError::LexiconParse(_))
    ));
    assert!(matches!(
        PersonalRulebook::parse_skill_md("```verdict-margin-rulebook\n{invalid\n```"),
        Err(CoreError::LexiconParse(_))
    ));
}

#[test]
fn sniper_proof_verification_boundaries_and_false_positive_decay() {
    let orig = "材料检测显示，该防腐涂层在短期盐雾箱实验中保持了表面完整。\n\n基层医生普遍面临排班压力与病历录入耗时并存的局面。";
    let rev = "材料检测显示，该防腐涂层在长期远洋海况服役中保持了表面完整。\n\n基层医生普遍面临排班压力与病历录入耗时叠加的局面。";
    let tape = build_tape(orig, rev);
    assert_eq!(tape.changes.len(), 2);
    assert_eq!(tape.changes[0].signals.primary_kind, RiskKind::SubstantiveRewrite);
    assert_eq!(tape.changes[1].signals.tier, RiskTier::SurfaceCopyedit);

    let mut rb = PersonalRulebook::default();
    rb.record_round(&tape, &[Decision::Rejected, Decision::Accepted], &BTreeMap::new());
    assert_eq!(rb.pinned_boundaries.len(), 1);
    assert!(rb.pinned_boundaries[0].auto);
    assert!(rb.pin_boundary("样本仅覆盖长三角三座地级市。", false));
    let contract = rb.compile_revision_contract(Locale::ZhCn);
    assert!(contract.contains("长三角三座地级市"));

    let batch = build_sniper_batch(&tape, &rb, Locale::ZhCn);
    assert_eq!(batch.items.len(), 1);
    assert_eq!(batch.items[0].change_id, 0);

    let tok = &batch.batch_token;
    let fenced_reply = format!("[{tok}]\n```json\n[{{\"change_id\":0,\"verdict\":\"scope_leap\",\"proof_quote\":\"短期盐雾箱实验\"}}]\n```");
    let verified = apply_sniper_response(&tape, &rb, &fenced_reply).unwrap();
    assert_eq!(verified.flagged_count, 1);
    assert_eq!(verified.unverified_quotes, 0);
    assert_eq!(verified.tape.changes[0].signals.primary_kind, RiskKind::ScopeLeap);
    assert_eq!(verified.tape.changes[0].signals.proof_quote.as_deref(), Some("短期盐雾箱实验"));

    let hallucinated = format!("[{tok}]\n[{{\"change_id\":0,\"verdict\":\"scope_leap\",\"proof_quote\":\"不存在的捏造原话\"}}]");
    let rejected_quote = apply_sniper_response(&tape, &rb, &hallucinated).unwrap();
    assert_eq!(rejected_quote.unverified_quotes, 1);
    assert!(rejected_quote.tape.changes[0].signals.proof_quote.is_none());

    let folded = apply_sniper_response(&tape, &rb, &format!("[{tok}]\n[{{\"change_id\":0,\"verdict\":\"faithful\"}}]")).unwrap();
    assert_eq!(folded.folded_count, 1);
    assert!(folded.tape.changes[0].signals.sniper_folded);
    assert_eq!(folded.tape.changes[0].signals.tier, RiskTier::SurfaceCopyedit);
    assert_eq!(folded.tape.units[0].tier, RiskTier::SurfaceCopyedit);
    let safe_after_ai = merge(&folded.tape, &[Decision::Pending, Decision::Pending], PendingPolicy::SafeDefault);
    assert!(safe_after_ai.contains("短期盐雾箱实验"));
    assert!(!safe_after_ai.contains("长期远洋海况服役"));
    let accepted_after_human = merge(&folded.tape, &[Decision::Accepted, Decision::Pending], PendingPolicy::SafeDefault);
    assert!(accepted_after_human.contains("长期远洋海况服役"));

    let mut fp_rb = rb.clone();
    fp_rb.record_false_positive(&tape, ChangeId(0));
    let after_fp = build_tape_with_rulebook(orig, rev, &fp_rb);
    assert!(!after_fp.changes[0].signals.reverted_before);
    let bid = rb.pinned_boundaries[0].id.clone();
    assert!(rb.remove_boundary(&bid));

    let slot_orig = "本研究的样本边界仅涵盖长三角三座试点地级市。\n\n调研团队按既定流程逐项核对了基层填报的季度台账数据。";
    let slot_rev = "本研究的样本边界仅涵盖长三角三座试点地级市。\n\n课题组依照预设规范全面复核了社区上报的分季统计资料。";
    let slot_tape = build_tape(slot_orig, slot_rev);
    assert_eq!(slot_tape.changes.len(), 1);
    assert_eq!(slot_tape.changes[0].kind, ad_core::AlignKind::OneToOne);
    assert_eq!(slot_tape.changes[0].signals.primary_kind, RiskKind::SubstantiveRewrite);

    let slot_tok = build_sniper_batch(&slot_tape, &rb, Locale::ZhCn).batch_token;
    let chatty_pipe = format!("[{slot_tok}]\n好的，以下为逐条核验结果：\n- #0 ｜ 忠实\n希望对您有帮助！");
    let pipe_applied = apply_sniper_response(&slot_tape, &rb, &chatty_pipe).unwrap();
    assert_eq!(pipe_applied.folded_count, 1);
    assert!(pipe_applied.tape.changes[0].signals.sniper_folded);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]
    #[test]
    fn prop_safe_default_never_leaks_unreviewed_risks(
        orig in doc_strategy(),
        rev in doc_strategy(),
        mask in prop::collection::vec(0u8..3u8, 0..32),
    ) {
        let tape = build_tape(&orig, &rev);
        let decisions: Vec<Decision> = tape.changes.iter().enumerate().map(|(i, _)| match mask.get(i).copied().unwrap_or(0) {
            1 => Decision::Accepted,
            2 => Decision::Rejected,
            _ => Decision::Pending,
        }).collect();
        let explicit_equiv: Vec<Decision> = tape.changes.iter().zip(&decisions).map(|(c, d)| match d {
            Decision::Pending => if c.signals.adoption == Some(ad_core::Adoption::Typography) { Decision::Accepted } else { Decision::Rejected },
            other => other.clone(),
        }).collect();
        let safe_merged = merge(&tape, &decisions, PendingPolicy::SafeDefault);
        let equiv_merged = merge(&tape, &explicit_equiv, PendingPolicy::Original);
        prop_assert_eq!(safe_merged, equiv_merged);
    }
}

fn build_zip_docx(doc_xml: &str, extras: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zw = ZipWriter::new(&mut buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zw.start_file("word/document.xml", opts).unwrap();
        zw.write_all(doc_xml.as_bytes()).unwrap();
        for &(name, data) in extras {
            zw.start_file(name, opts).unwrap();
            zw.write_all(data).unwrap();
        }
        zw.finish().unwrap();
    }
    buf.into_inner()
}

#[test]
fn p0_3_r2_patched_docx_self_audit_is_zero_and_delta_exact() {
    let doc_xml = |p1: &str, p2: &str| format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{p1}</w:t></w:r></w:p><w:p><w:r><w:t>{p2}</w:t></w:r></w:p></w:body></w:document>"#
    );
    let r0 = build_zip_docx(&doc_xml("样本量共412例，结果可能相关。", "基层排班压力持续存在。"), &[]);
    let r1 = build_zip_docx(&doc_xml("样本量共421例，结果直接导致变化。", "基层排班压力一直存在。"), &[]);
    let t1 = audit_docx(&r0, &r1).unwrap();
    assert_eq!(t1.changes.len(), 2);
    let d1 = vec![Decision::Pending, Decision::Pending];
    let r1_final_docx = patch_docx_clean(&r0, &t1, &d1, PendingPolicy::SafeDefault).unwrap();
    assert_eq!(extract_docx_text(&r1_final_docx).unwrap(), "样本量共412例，结果可能相关。\n\n基层排班压力持续存在。");
    assert!(audit_docx(&r1_final_docx, &r1_final_docx).unwrap().changes.is_empty());

    let r2 = build_zip_docx(&doc_xml("样本量共412例，结果可能相关。", "基层排班压力持续存在，共覆盖18个站点。"), &[]);
    let t2 = audit_docx(&r1_final_docx, &r2).unwrap();
    assert_eq!(t2.changes.len(), 1);
    assert!(t2.changes[0].rev.slice(&t2.rev).contains("18个站点"));
}

#[test]
fn p0_4_docx_footnote_and_media_diff_and_footnote_patch() {
    let doc = r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>正文保持完全一致。</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r></w:p></w:body></w:document>"#;
    let fn_orig = r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:id="2"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t>详见2023年统计年鉴第14页。</w:t></w:r></w:p></w:footnote></w:footnotes>"#.as_bytes();
    let fn_rev = r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:id="2"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t>详见2024年统计年鉴第28页。</w:t></w:r></w:p></w:footnote></w:footnotes>"#.as_bytes();
    let orig_docx = build_zip_docx(doc, &[("word/footnotes.xml", fn_orig), ("word/media/image1.png", b"PNG-ORIG")]);
    let rev_docx = build_zip_docx(doc, &[("word/footnotes.xml", fn_rev), ("word/media/image1.png", b"PNG-REV-EDITED")]);

    let tape = audit_docx(&orig_docx, &rev_docx).unwrap();
    assert!(tape.changes.is_empty());
    assert_eq!(tape.structural_changes.len(), 2);
    let fn_sc = tape.structural_changes.iter().find(|s| s.kind == StructuralPartKind::Footnote).unwrap();
    assert_eq!(fn_sc.id, "footnote:2");
    assert_eq!(fn_sc.risk_kind, Some(RiskKind::NumberChanged));
    assert!(fn_sc.patchable);
    assert!(tape.structural_changes.iter().any(|s| s.kind == StructuralPartKind::Media && s.part_name == "word/media/image1.png"));

    let mut approved = BTreeMap::new();
    approved.insert(fn_sc.id.clone(), fn_sc.rev_text.clone());
    let patched = patch_docx_with_notes(&orig_docx, &tape, &[], PendingPolicy::SafeDefault, None, &approved).unwrap();
    let mut zf = ZipArchive::new(Cursor::new(&patched)).unwrap();
    let mut fn_out = String::new();
    zf.by_name("word/footnotes.xml").unwrap().read_to_string(&mut fn_out).unwrap();
    assert!(fn_out.contains("<w:footnoteRef/>"));
    assert!(fn_out.contains("详见2024年统计年鉴第28页。"));
}

#[test]
fn p0_5_sniper_rejects_out_of_batch_and_mismatched_token() {
    let orig = "样本量共412例。\n\n调研团队按既定流程逐项核对了基层填报的季度台账数据。";
    let rev = "样本量共421例。\n\n课题组依照预设规范全面复核了社区上报的分季统计资料。";
    let tape = build_tape(orig, rev);
    let rb = PersonalRulebook::default();
    assert_eq!(tape.changes[0].signals.primary_kind, RiskKind::NumberChanged);
    assert_eq!(tape.changes[1].signals.primary_kind, RiskKind::SubstantiveRewrite);

    let batch = build_sniper_batch(&tape, &rb, Locale::ZhCn);
    assert!(batch.prompt.starts_with(&format!("[{}]", batch.batch_token)));
    assert_eq!(batch.items.len(), 1);
    assert_eq!(batch.items[0].change_id, 1);

    let missing_tok = apply_sniper_response(&tape, &rb, "#1 | 忠实");
    assert!(matches!(missing_tok, Err(CoreError::LexiconParse(ref m)) if m == "SNIPER_BATCH_MISSING"));

    let oob_res = apply_sniper_response(&tape, &rb, &format!("[{}]\n#0 | 忠实\n#1 | 忠实", batch.batch_token)).unwrap();
    assert_eq!(oob_res.rejected_out_of_batch, 1);
    assert_eq!(oob_res.folded_count, 1);
    assert_eq!(oob_res.tape.changes[0].signals.tier, RiskTier::SemanticRisk);
    assert!(!oob_res.tape.changes[0].signals.sniper_folded);
    assert!(oob_res.tape.changes[1].signals.sniper_folded);

    let safe_clean = merge(&oob_res.tape, &[Decision::Pending, Decision::Pending], PendingPolicy::SafeDefault);
    assert!(safe_clean.contains("412例"));
    assert!(safe_clean.contains("调研团队按既定流程"));
    assert!(!safe_clean.contains("课题组依照预设规范"));

    let mismatch = apply_sniper_response(&tape, &rb, "[VM-BATCH:deadbeef0000]\n#1 | 忠实");
    assert!(matches!(mismatch, Err(CoreError::LexiconParse(ref m)) if m == "SNIPER_BATCH_MISMATCH"));

    let mut rb_a = PersonalRulebook::default();
    rb_a.pin_boundary("样本仅覆盖长三角试点城区。", false);
    let mut rb_b = PersonalRulebook::default();
    rb_b.pin_boundary("结论仅适用于受控实验室阶段。", false);
    let batch_a = build_sniper_batch(&tape, &rb_a, Locale::ZhCn);
    let batch_b = build_sniper_batch(&tape, &rb_b, Locale::ZhCn);
    assert_ne!(batch_a.batch_token, batch_b.batch_token);
    let reply_a = format!("[{}]\n#1 | 忠实", batch_a.batch_token);
    let cross_rule = apply_sniper_response(&tape, &rb_b, &reply_a);
    assert!(matches!(cross_rule, Err(CoreError::LexiconParse(ref m)) if m == "SNIPER_BATCH_MISMATCH"));
    let reply_b = format!("[{}]\n#1 | 忠实", batch_b.batch_token);
    let ok_b = apply_sniper_response(&tape, &rb_b, &reply_b).unwrap();
    assert_eq!(ok_b.folded_count, 1);
    assert!(ok_b.tape.changes[1].signals.sniper_folded);
}

#[test]
fn p0_6_split_sentence_coupling_prevents_duplicate_phrase() {
    let orig = "相较于人类审稿专家，自动化模型在边缘样本上的判断仍然缺乏可解释性。";
    let rev = "自动化模型在处理边缘样本时难以给出完整依据。相较于人类审稿专家，机器系统在解释边界案例时仍有不足。";
    let tape = build_tape(orig, rev);
    assert_eq!(tape.changes.len(), 1);
    let rejected = merge(&tape, &[Decision::Rejected], PendingPolicy::SafeDefault);
    assert_eq!(rejected, orig);
    assert_eq!(rejected.matches("相较于人类").count(), 1);
}

#[test]
fn p1_4_toc_filtering_and_p1_8_reverted_trigger() {
    let toc_orig = r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:r><w:t>第一章 绪论……1</w:t></w:r></w:p><w:p><w:r><w:t>有效样本数……412</w:t></w:r></w:p></w:body></w:document>"#;
    let toc_rev = r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:r><w:t>第一章 研究背景……1</w:t></w:r></w:p><w:p><w:r><w:t>有效样本数……421</w:t></w:r></w:p></w:body></w:document>"#;
    let orig_docx = build_zip_docx(toc_orig, &[]);
    let rev_docx = build_zip_docx(toc_rev, &[]);
    let tape = audit_docx(&orig_docx, &rev_docx).unwrap();
    let mut refreshed = tape.clone();
    ad_core::reclassify(&mut refreshed, &PersonalRulebook::default());
    assert_eq!(refreshed, tape);
    assert_eq!(tape.changes.len(), 2);
    assert_eq!(tape.changes[0].signals.tier, RiskTier::SurfaceCopyedit);
    assert_eq!(tape.changes[1].signals.tier, RiskTier::SemanticRisk);
    assert_eq!(tape.changes[1].signals.primary_kind, RiskKind::NumberChanged);
    let safe_md = merge(&tape, &[Decision::Pending, Decision::Pending], PendingPolicy::SafeDefault);
    assert!(safe_md.contains("有效样本数……412") && !safe_md.contains("421"));
    let safe_docx = patch_docx_clean(&orig_docx, &tape, &[Decision::Pending, Decision::Pending], PendingPolicy::SafeDefault).unwrap();
    let safe_docx_txt = extract_docx_text(&safe_docx).unwrap();
    assert!(safe_docx_txt.contains("有效样本数……412") && !safe_docx_txt.contains("421"));

    let plain_body = build_tape("有效样本数……412", "有效样本数……421");
    assert_eq!(plain_body.changes[0].signals.tier, RiskTier::SemanticRisk);
    assert_eq!(plain_body.changes[0].signals.primary_kind, RiskKind::NumberChanged);
    assert_eq!(merge(&plain_body, &[Decision::Pending], PendingPolicy::SafeDefault), "有效样本数……412");

    let hybrid_right_docx = audit_hybrid_text_docx_with_rulebook(&extract_docx_text(&orig_docx).unwrap(), &orig_docx, &PersonalRulebook::default()).unwrap();
    assert!(hybrid_right_docx.changes.is_empty());

    let mut rb = PersonalRulebook::default();
    let r1 = build_tape("样本量共412例。", "样本量共421例。");
    rb.record_round(&r1, &[Decision::Rejected], &BTreeMap::new());
    let r2 = build_tape_with_rulebook("补充显示样本量共412例。", "补充显示样本量共421例。", &rb);
    assert!(r2.changes[0].signals.reverted_before);
    assert!(r2.changes[0].signals.reverted_trigger.as_deref().unwrap_or("").contains("412"));
}

#[test]
fn pageref_body_cross_reference_keeps_number_risk_while_word_auto_toc_downgrades() {
    let body_ref_xml = |n: &str| format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
            r#"<w:p><w:r><w:t>样本量共{n}例（见附表第</w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:instrText xml:space="preserve"> PAGEREF _Ref123456 \h </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
            r#"<w:r><w:t>7</w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
            r#"<w:r><w:t>页）。</w:t></w:r></w:p>"#,
            r#"</w:body></w:document>"#
        ),
        n = n
    );
    let body_orig = build_zip_docx(&body_ref_xml("412"), &[]);
    let body_rev = build_zip_docx(&body_ref_xml("421"), &[]);
    let body_tape = audit_docx(&body_orig, &body_rev).unwrap();
    assert_eq!(body_tape.changes.len(), 1);
    assert_eq!(body_tape.changes[0].signals.tier, RiskTier::SemanticRisk);
    assert_eq!(body_tape.changes[0].signals.primary_kind, RiskKind::NumberChanged);
    let body_md = merge(&body_tape, &[Decision::Pending], PendingPolicy::SafeDefault);
    assert!(body_md.contains("412") && !body_md.contains("421"));
    let body_docx = patch_docx_clean(&body_orig, &body_tape, &[Decision::Pending], PendingPolicy::SafeDefault).unwrap();
    let body_docx_txt = extract_docx_text(&body_docx).unwrap();
    assert!(body_docx_txt.contains("412") && !body_docx_txt.contains("421"));

    let auto_toc_xml = |title: &str, page: &str, sample: &str| format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
            r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr><w:sdtContent>"#,
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{title}……{page}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
            r#"</w:sdtContent></w:sdt>"#,
            r#"<w:p><w:r><w:t>正文样本量共{sample}例。</w:t></w:r></w:p>"#,
            r#"</w:body></w:document>"#
        ),
        title = title, page = page, sample = sample
    );
    let toc_orig = build_zip_docx(&auto_toc_xml("第一章 绪论", "1", "412"), &[]);
    let toc_rev = build_zip_docx(&auto_toc_xml("第一章 研究背景", "2", "421"), &[]);
    let toc_tape = audit_docx(&toc_orig, &toc_rev).unwrap();
    let mut refreshed = toc_tape.clone();
    ad_core::reclassify(&mut refreshed, &PersonalRulebook::default());
    assert_eq!(refreshed, toc_tape);
    assert_ne!(build_tape(&toc_tape.orig, &toc_tape.rev).changes[0].signals.tier, refreshed.changes[0].signals.tier);
    let body_changes: Vec<_> = toc_tape.changes.iter().filter(|c| c.signals.tier != RiskTier::SurfaceCopyedit).collect();
    assert_eq!(body_changes.len(), 1);
    assert_eq!(body_changes[0].signals.primary_kind, RiskKind::NumberChanged);
    assert!(body_changes[0].orig.slice(&toc_tape.orig).contains("412"));
    let toc_safe_md = merge(&toc_tape, &vec![Decision::Pending; toc_tape.changes.len()], PendingPolicy::SafeDefault);
    assert!(toc_safe_md.contains("第一章 绪论……1") && toc_safe_md.contains("412") && !toc_safe_md.contains("421"));
}

#[test]
fn record_round_diff_replaces_mind_changes_in_same_round_and_increments_next_round() {
    let tape_r1 = build_tape("本文讨论方法。", "值得注意的是，本文讨论方法。");
    let mut rb = PersonalRulebook::default();
    let empty_notes = BTreeMap::new();

    let d0 = vec![Decision::Pending];
    let d1 = vec![Decision::Rejected];
    rb.record_round_diff(&tape_r1, &d0, &d1, &empty_notes);
    assert_eq!(rb.terms["值得注意的是"].reject_count, 1);
    assert_eq!(rb.terms["值得注意的是"].accept_count, 0);

    let d2 = vec![Decision::Accepted];
    rb.record_round_diff(&tape_r1, &d1, &d2, &empty_notes);
    assert_eq!(rb.terms["值得注意的是"].reject_count, 0);
    assert_eq!(rb.terms["值得注意的是"].accept_count, 1);

    let d3 = vec![Decision::Rejected];
    rb.record_round_diff(&tape_r1, &d2, &d3, &empty_notes);
    assert_eq!(rb.terms["值得注意的是"].reject_count, 1);
    assert_eq!(rb.terms["值得注意的是"].accept_count, 0);
    assert!(rb.intercept_terms().is_empty());

    rb.record_round_diff(&tape_r1, &d3, &d3, &empty_notes);
    assert_eq!(rb.terms["值得注意的是"].reject_count, 1);
    assert_eq!(rb.terms["值得注意的是"].accept_count, 0);

    let tape_r2 = build_tape("第二章继续讨论方法。", "值得注意的是，第二章继续讨论方法。");
    rb.record_round_diff(&tape_r2, &[Decision::Pending], &[Decision::Rejected], &empty_notes);
    assert_eq!(rb.terms["值得注意的是"].reject_count, 2);
    assert_eq!(rb.terms["值得注意的是"].accept_count, 0);
    assert_eq!(rb.intercept_terms(), vec!["值得注意的是"]);
}

#[test]
fn one_sided_toc_style_never_downgrades_body_number_risk() {
    let normal_p = |text: &str| format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
    );
    let toc_styled_p = |text: &str| format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
    );

    // Counterexample A: orig is normal body (412), rev mistakenly applies Word TOC1 style (421).
    let orig_body = build_zip_docx(&normal_p("有效样本量共412例。"), &[]);
    let rev_fake_toc = build_zip_docx(&toc_styled_p("有效样本量共421例。"), &[]);
    let tape_a = audit_docx(&orig_body, &rev_fake_toc).unwrap();
    assert_eq!(tape_a.changes.len(), 1);
    assert_eq!(tape_a.changes[0].signals.tier, RiskTier::SemanticRisk);
    assert_eq!(tape_a.changes[0].signals.primary_kind, RiskKind::NumberChanged);
    let md_a = merge(&tape_a, &[Decision::Pending], PendingPolicy::SafeDefault);
    assert!(md_a.contains("412") && !md_a.contains("421"));
    let docx_a = patch_docx_clean(&orig_body, &tape_a, &[Decision::Pending], PendingPolicy::SafeDefault).unwrap();
    let docx_a_txt = extract_docx_text(&docx_a).unwrap();
    assert!(docx_a_txt.contains("412") && !docx_a_txt.contains("421"));

    // Counterexample B: orig has TOC1 style (412), rev is normal body (421).
    let orig_toc_style = build_zip_docx(&toc_styled_p("有效样本量共412例。"), &[]);
    let rev_body = build_zip_docx(&normal_p("有效样本量共421例。"), &[]);
    let tape_b = audit_docx(&orig_toc_style, &rev_body).unwrap();
    assert_eq!(tape_b.changes.len(), 1);
    assert_eq!(tape_b.changes[0].signals.tier, RiskTier::SemanticRisk);
    assert_eq!(tape_b.changes[0].signals.primary_kind, RiskKind::NumberChanged);
    let md_b = merge(&tape_b, &[Decision::Pending], PendingPolicy::SafeDefault);
    assert!(md_b.contains("412") && !md_b.contains("421"));
    let docx_b = patch_docx_clean(&orig_toc_style, &tape_b, &[Decision::Pending], PendingPolicy::SafeDefault).unwrap();
    let docx_b_txt = extract_docx_text(&docx_b).unwrap();
    assert!(docx_b_txt.contains("412") && !docx_b_txt.contains("421"));

    // Counterexample C: orig is normal body, rev completely rewrites it AND applies TOC1 style (Delete + Insert hunk).
    let rev_full_fake_toc = build_zip_docx(&toc_styled_p("最终纳入统计421份问卷……1"), &[]);
    let tape_c = audit_docx(&orig_body, &rev_full_fake_toc).unwrap();
    assert!(tape_c.changes.iter().all(|c| c.signals.tier != RiskTier::SurfaceCopyedit));
    let md_c = merge(&tape_c, &vec![Decision::Pending; tape_c.changes.len()], PendingPolicy::SafeDefault);
    assert!(md_c.contains("412") && !md_c.contains("421"));
    let docx_c = patch_docx_clean(&orig_body, &tape_c, &vec![Decision::Pending; tape_c.changes.len()], PendingPolicy::SafeDefault).unwrap();
    let docx_c_txt = extract_docx_text(&docx_c).unwrap();
    assert!(docx_c_txt.contains("412") && !docx_c_txt.contains("421"));
}

#[test]
fn two_round_same_claim_revert_later_round_preserves_earlier_round_memory() {
    let empty_notes = BTreeMap::new();

    // Case 1: Identical claim & anchor rejected in R1 and R2 (including auto-pinned boundary),
    // then R2 switches to Accepted -> R1's claim and auto-pinned boundary MUST survive and still trigger in R3.
    let mut rb = PersonalRulebook::default();
    let r1 = build_tape("该方案可能与效率提升相关。", "该方案直接导致效率提升。");
    let r2 = build_tape("该方案可能与效率提升相关。", "该方案直接导致效率提升。");
    rb.record_round_diff(&r1, &[Decision::Pending], &[Decision::Rejected], &empty_notes);
    assert_eq!(rb.rejected_claims.len(), 1);
    assert_eq!(rb.rejected_claims[0].count, 1);
    assert_eq!(rb.pinned_boundaries.len(), 1);
    assert_eq!(rb.pinned_boundaries[0].count, 1);

    rb.record_round_diff(&r2, &[Decision::Pending], &[Decision::Rejected], &empty_notes);
    assert_eq!(rb.rejected_claims.len(), 1);
    assert_eq!(rb.rejected_claims[0].count, 2);
    assert_eq!(rb.pinned_boundaries.len(), 1);
    assert_eq!(rb.pinned_boundaries[0].count, 2);

    // Undo R2 by changing R2 to Accepted: only R2's record is removed; R1's memory stays intact.
    rb.record_round_diff(&r2, &[Decision::Rejected], &[Decision::Accepted], &empty_notes);
    assert_eq!(rb.rejected_claims.len(), 1);
    assert_eq!(rb.rejected_claims[0].count, 1);
    assert_eq!(rb.pinned_boundaries.len(), 1);
    assert_eq!(rb.pinned_boundaries[0].count, 1);

    let r3 = build_tape_with_rulebook("该方案可能与效率提升相关。", "该方案直接导致效率提升。", &rb);
    assert!(r3.changes[0].signals.reverted_before);

    // Case 2: Same delta ("" -> "值得注意的是，") rejected in two different sentences across R1 & R2,
    // then R2 switches to Accepted -> R1's claim & anchor survive while R2's is removed.
    let mut rb2 = PersonalRulebook::default();
    let s1 = build_tape("本文讨论方法。", "值得注意的是，本文讨论方法。");
    let s2 = build_tape("第二章继续讨论方法。", "值得注意的是，第二章继续讨论方法。");
    rb2.record_round_diff(&s1, &[Decision::Pending], &[Decision::Rejected], &empty_notes);
    rb2.record_round_diff(&s2, &[Decision::Pending], &[Decision::Rejected], &empty_notes);
    assert_eq!(rb2.terms["值得注意的是"].reject_count, 2);
    assert_eq!(rb2.rejected_claims.len(), 2);

    rb2.record_round_diff(&s2, &[Decision::Rejected], &[Decision::Accepted], &empty_notes);
    assert_eq!(rb2.terms["值得注意的是"].reject_count, 1);
    assert_eq!(rb2.terms["值得注意的是"].accept_count, 1);
    assert_eq!(rb2.rejected_claims.len(), 1);
    assert_eq!(rb2.rejected_claims[0].anchor, "本文讨论方法。");

    let s3 = build_tape_with_rulebook("本文讨论方法。", "值得注意的是，本文讨论方法。", &rb2);
    assert!(s3.changes[0].signals.reverted_before);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[test]
    fn prop_record_round_diff_matches_final_decision_only(seq in prop::collection::vec(0u8..3u8, 1..12)) {
        let tape = build_tape("本文讨论方法。", "值得注意的是，本文讨论方法。");
        let to_dec = |tag: u8| match tag { 1 => Decision::Rejected, 2 => Decision::Accepted, _ => Decision::Pending };
        let empty_notes = BTreeMap::new();
        let mut rb_seq = PersonalRulebook::default();
        let mut prev = vec![Decision::Pending];
        for &tag in &seq {
            let next = vec![to_dec(tag)];
            rb_seq.record_round_diff(&tape, &prev, &next, &empty_notes);
            prev = next;
        }
        let mut rb_direct = PersonalRulebook::default();
        rb_direct.record_round(&tape, &prev, &empty_notes);
        prop_assert_eq!(rb_seq.terms, rb_direct.terms);
        prop_assert_eq!(rb_seq.rejected_claims, rb_direct.rejected_claims);
        prop_assert_eq!(rb_seq.pinned_boundaries, rb_direct.pinned_boundaries);
    }

    #[test]
    fn prop_two_round_mind_changes_never_erase_earlier_round(seq in prop::collection::vec(0u8..3u8, 1..12)) {
        let tape_r1 = build_tape("该方案可能与效率提升相关。", "该方案直接导致效率提升。");
        let tape_r2 = build_tape("该方案可能与效率提升相关。", "该方案直接导致效率提升。");
        let to_dec = |tag: u8| match tag { 1 => Decision::Rejected, 2 => Decision::Accepted, _ => Decision::Pending };
        let empty_notes = BTreeMap::new();

        let mut rb_seq = PersonalRulebook::default();
        rb_seq.record_round(&tape_r1, &[Decision::Rejected], &empty_notes);
        let mut prev = vec![Decision::Pending];
        for &tag in &seq {
            let next = vec![to_dec(tag)];
            rb_seq.record_round_diff(&tape_r2, &prev, &next, &empty_notes);
            prev = next;
        }

        let mut rb_expected = PersonalRulebook::default();
        rb_expected.record_round(&tape_r1, &[Decision::Rejected], &empty_notes);
        rb_expected.record_round(&tape_r2, &prev, &empty_notes);

        prop_assert_eq!(&rb_seq.terms, &rb_expected.terms);
        prop_assert_eq!(&rb_seq.rejected_claims, &rb_expected.rejected_claims);
        prop_assert_eq!(&rb_seq.pinned_boundaries, &rb_expected.pinned_boundaries);
        prop_assert!(!rb_seq.rejected_claims.is_empty());
        prop_assert!(!rb_seq.pinned_boundaries.is_empty());
    }

    #[test]
    fn prop_n_to_1_merge_preserves_roundtrip_and_unchanged_numbers(n_val in 100u32..999u32) {
        let orig = format!(
            "本章的局限主要有三点。第一，样本并非随机抽取。第二，阅读量依赖自报。第三，研究共记录{n_val}份台账且覆盖三个城区。"
        );
        let rev = format!(
            "本章的局限主要有三点：样本并非随机抽取，阅读量依赖自报，研究共记录{n_val}份台账且覆盖三个城区。"
        );
        let tape = build_tape(&orig, &rev);
        prop_assert_eq!(merge(&tape, &vec![Decision::Rejected; tape.changes.len()], PendingPolicy::Original), orig);
        prop_assert_eq!(merge(&tape, &vec![Decision::Accepted; tape.changes.len()], PendingPolicy::Revised), rev);
        prop_assert!(
            tape.changes.iter().all(|c| c.signals.primary_kind != RiskKind::NumberChanged),
            "unchanged numbers across N-to-1 sentence merge must not trigger NumberChanged: {:?}",
            tape.changes.iter().map(|c| c.signals.primary_kind).collect::<Vec<_>>()
        );
    }
}

#[test]
fn numbering_and_n_to_1_merge_never_mislabel_as_number_changed() {
    // 1. Sample paragraph with 4-to-1 merge + caveat deletion: "三个" is unchanged on both sides.
    let orig = "本章的局限主要有三点。第一，样本并非随机抽取。第二，阅读量依赖自报。第三，研究只覆盖一个城市的三个城区，结论能否推广到其他地区有待检验。";
    let rev = "本章的局限主要有三点：样本并非随机抽取，阅读量依赖自报，研究只覆盖一个城市的三个城区。";
    let tape = build_tape(orig, rev);
    assert_eq!(tape.changes.len(), 1, "4-to-1 merge should coalesce into 1 coherent change");
    assert_ne!(tape.changes[0].signals.primary_kind, RiskKind::NumberChanged);
    assert_eq!(tape.changes[0].signals.primary_kind, RiskKind::HedgeRemoved);
    assert!(tape.changes[0].signals.kinds.contains(&RiskKind::SubstantialDeletion));
    assert!(tape.changes[0].signals.numbers_added.is_empty());
    assert!(tape.changes[0].signals.numbers_removed.is_empty());

    // 2. Pure Arabic outline/list numbering reformat must not trigger NumberChanged when factual numbers stay equal.
    let list_orig = "本次核查包含两项内容。1. 共回收有效问卷412份。2. 深度访谈对象18人。";
    let list_rev = "本次核查包含两项内容：（1）共回收有效问卷412份；（2）深度访谈对象18人。";
    let list_tape = build_tape(list_orig, list_rev);
    assert!(
        list_tape.changes.iter().all(|c| c.signals.primary_kind != RiskKind::NumberChanged),
        "list numbering change alone must not trigger NumberChanged"
    );

    // 3. Factual number change inside list item MUST still trigger NumberChanged!
    let list_fact_rev = "本次核查包含两项内容：（1）共回收有效问卷421份；（2）深度访谈对象18人。";
    let fact_tape = build_tape(list_orig, list_fact_rev);
    assert!(
        fact_tape.changes.iter().any(|c| c.signals.primary_kind == RiskKind::NumberChanged),
        "factual 412 -> 421 change must still trigger NumberChanged"
    );

    // 4. Broad paragraph rewrite without Arabic factual number change labels as SubstantiveRewrite (段落改写).
    let para_orig = "根据前期跟踪评估，该做法在三个城区样本中见效，基层经办时长有所压缩，窗口排队秩序也逐步趋于平稳。";
    let para_rev = "结合多地政策实施反馈，该机制在区域推广过程中展现出较强的制度适配性，并推动了服务流程的整体优化。";
    let para_tape = build_tape(para_orig, para_rev);
    assert_eq!(para_tape.changes.len(), 1);
    assert_eq!(para_tape.changes[0].signals.tier, RiskTier::SemanticRisk);
    assert_eq!(para_tape.changes[0].signals.primary_kind, RiskKind::SubstantiveRewrite);
    assert_eq!(RiskKind::SubstantiveRewrite.label(Locale::ZhCn), "段落改写");

    // 5. Standalone AI-inserted sentences (both >= 6 chars and < 6 chars that alter meaning)
    // must NOT silently auto-adopt under SafeDefault.
    for (orig, rev, forbidden, expected_kind) in [
        ("该方案在试点阶段运行平稳。", "该方案已经得到实现。", "已经得到实现", RiskKind::SubstantiveRewrite),
        ("本研究发现两者正相关。", "本研究发现两者正相关。并非如此。", "并非如此", RiskKind::NegationFlip),
        ("本研究发现两者正相关。", "本研究发现两者正相关。不成立。", "不成立", RiskKind::NegationFlip),
        ("本研究发现两者正相关。", "本研究发现两者正相关。反之亦然。", "反之亦然", RiskKind::SubstantiveRewrite),
        ("The effect held.", "The effect held. No.", "No.", RiskKind::NegationFlip),
    ] {
        let tape = build_tape(orig, rev);
        let pending = vec![Decision::Pending; tape.changes.len()];
        let safe = merge(&tape, &pending, PendingPolicy::SafeDefault);
        assert_eq!(safe, orig, "short/standalone insert must not leak into SafeDefault: {rev}");
        assert!(!safe.contains(forbidden));
        assert!(
            tape.changes.iter().any(|c| c.signals.tier == RiskTier::SemanticRisk && c.signals.primary_kind == expected_kind),
            "expected {expected_kind:?} for {rev}, got {:?}",
            tape.changes.iter().map(|c| (c.signals.tier, c.signals.primary_kind)).collect::<Vec<_>>()
        );
    }
}

#[path = "invariants/default_adoption.rs"]
mod default_adoption;
#[path = "invariants/ooxml_complex.rs"]
mod ooxml_complex;

#[test]
fn subject_and_modality_are_independent() {
    for tail in ["", "。", "提高疗效。"] {
        let tape = build_tape(&format!("甲组可能{tail}"), &format!("乙组必然{tail}"));
        assert_eq!(tape.changes.len(), 1);
        assert_eq!(tape.changes[0].signals.deltas.len(), 2);
        for (id, want) in [(0,"甲组必然"),(1,"乙组可能")] {
            assert_eq!(merge(&tape, &[Decision::PartialRevert(vec![id])], PendingPolicy::SafeDefault), format!("{want}{tail}"));
        }
    }
}

proptest! {
    #[test]
    fn rules_only_matches_fresh_alignment(
        left in prop::collection::vec(sample_sentence_strategy(), 1..8),
        right in prop::collection::vec(sample_sentence_strategy(), 1..8),
    ) {
        let (o, r) = (left.join("\n\n"), right.join("\n\n"));
        let mut tape = build_tape(&o, &r);
        let initial = tape.clone();
        let mut rb = PersonalRulebook::default();
        rb.rejected_claims.push(RejectedClaim {
            orig: left[0].clone(), rev: right[0].clone(), anchor: left[0].clone(),
            kind: RiskKind::NumberChanged, count: 2,
        });
        ad_core::reclassify(&mut tape, &rb);
        prop_assert_eq!(&tape, &build_tape_with_rulebook(&o, &r, &rb));
        ad_core::reclassify(&mut tape, &PersonalRulebook::default());
        prop_assert_eq!(tape, initial);
    }
}
