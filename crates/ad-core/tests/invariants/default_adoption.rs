use super::build_zip_docx;
use ad_core::{
    audit_docx, build_tape, extract_docx_text, merge, patch_docx_clean, Adoption, Decision,
    PendingPolicy,
};
use proptest::prelude::*;
use std::collections::HashSet;

const UNSAFE: &[(&str, &str)] = &[
    ("甲组为10%，乙组为20%。", "甲组为20%，乙组为10%。"),
    ("甲组高于乙组。", "乙组高于甲组。"),
    ("剂量为5 mg。", "剂量为5 g。"),
    ("该试验仅纳入成年患者。", "该试验纳入成年患者。"),
    ("治疗组优于对照组。", "治疗组劣于对照组。"),
    ("x < y.", "x > y."),
    ("f(a,b) = z.", "f(b,a) = z."),
    ("甲组为10%，乙组为20%。", "乙组为10%，甲组为20%。"),
    ("Participants received 5 mg.", "Participants received 5 g."),
    ("We enrolled only adults.", "We enrolled adults."),
    ("A is higher than B.", "A is lower than B."),
];

fn word(s: &str) -> Vec<u8> {
    let text = s
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    build_zip_docx(
        &format!(
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>"#
        ),
        &[],
    )
}

fn outputs(orig: &str, rev: &str) -> (String, String) {
    let bytes = word(orig);
    let t = audit_docx(&bytes, &word(rev)).unwrap();
    let d = vec![Decision::Pending; t.changes.len()];
    let safe = PendingPolicy::SafeDefault;
    if UNSAFE.contains(&(orig, rev)) {
        assert!(
            t.changes
                .iter()
                .any(|c| c.signals.adoption == Some(Adoption::Review)),
            "{orig}"
        );
    }
    let actual = merge(&t, &d, safe);
    let doc = patch_docx_clean(&bytes, &t, &d, safe).unwrap();
    let text = extract_docx_text(&doc).unwrap();
    assert_eq!(merge(&t, &d, PendingPolicy::Revised), rev);
    let mut edited = orig.to_owned();
    if let [c] = t.changes.as_slice() {
        edited.replace_range(c.orig.start..c.orig.end,"自定");
    }
    for (choice, expected) in [
        (Decision::Accepted, rev),
        (Decision::Rejected, orig),
        (Decision::Edited("自定".into()), edited.as_str()),
        (Decision::PartialRevert(vec![]), rev),
    ] {
        if t.changes.len() == 1 {
            let decisions = [choice];
            assert_eq!(merge(&t, &decisions, safe), expected);
            let doc = patch_docx_clean(&bytes, &t, &decisions, safe).unwrap();
            assert_eq!(extract_docx_text(&doc).unwrap(), expected);
        }
    }
    (actual, text)
}

#[test]
fn production_gate() {
    for &(a, b) in UNSAFE {
        assert_eq!(outputs(a, b), (a.into(), a.into()));
    }
    for (a, b) in [
        ("The  result holds.", "The result holds."),
        ("研究结果:样本有效。", "研究结果：样本有效。"),
        ("观察结果,样本有效。", "观察结果，样本有效。"),
    ] {
        assert_eq!(outputs(a, b), (b.into(), b.into()));
    }
}

#[test]
fn unknown_and_non_prose() {
    let a = "本章考察居民阅读习惯。";
    let b = "本章系统考察居民阅读习惯。";
    assert_eq!(outputs(a, b), (a.into(), a.into()));
    assert_eq!(
        build_tape(a, b).changes[0].signals.adoption,
        Some(Adoption::Keep)
    );
    for prefix in ["    ", "~~~\n\n", "$", "[1] ", "| ", "结果如下。", "“"] {
        let a = format!("{prefix}The  result holds.");
        let t = build_tape(&a, &a.replace("  result", " result"));
        assert_eq!(
            merge(
                &t,
                &vec![Decision::Pending; t.changes.len()],
                PendingPolicy::SafeDefault
            ),
            a
        );
    }
    for marker in [
        r#"<w:pPr><w:pStyle w:val="Code"/></w:pPr>"#,
        "<w:fldSimple/>",
        "<m:oMath/>",
        "<w:unknown/>",
        "<w:hyperlink/>",
    ] {
        let doc = |s: &str| {
            build_zip_docx(
                &format!(
                    r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:m="math"><w:body><w:p>{marker}<w:r><w:t>{s}</w:t></w:r></w:p></w:body></w:document>"#
                ),
                &[],
            )
        };
        let t = audit_docx(&doc("The  result holds."), &word("The result holds.")).unwrap();
        assert_eq!(
            merge(&t, &[Decision::Pending], PendingPolicy::SafeDefault),
            t.orig
        );
    }
}

#[test]
fn table_context_on_either_side_also_blocks_hybrid_adoption() {
    let table = |s: &str| {
        build_zip_docx(
            &format!(
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:tbl><w:tr><w:tc><w:p><w:r><w:t>{s}</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>"#
            ),
            &[],
        )
    };
    let (a, b) = ("The  result holds.", "The result holds.");
    let d = [Decision::Pending];
    let safe = PendingPolicy::SafeDefault;
    for (o, r) in [
        (table(a), word(b)),
        (word(a), table(b)),
        (table(a), table(b)),
    ] {
        let t = audit_docx(&o, &r).unwrap();
        assert_eq!(merge(&t, &d, safe), a);
        assert_eq!(
            extract_docx_text(&patch_docx_clean(&o, &t, &d, safe).unwrap()).unwrap(),
            a
        );
    }
    let t = ad_core::audit_hybrid_docx_text(&table(a), b).unwrap();
    assert_eq!(merge(&t, &d, safe), a);
    let t =
        ad_core::audit_hybrid_text_docx_with_rulebook(a, &table(b), &Default::default()).unwrap();
    assert_eq!(merge(&t, &d, safe), a);
    let mut t = audit_docx(&word(a), &word(b)).unwrap();
    let mut legacy = serde_json::to_value(&t).unwrap();
    legacy["changes"][0]["signals"]
        .as_object_mut()
        .unwrap()
        .remove("adoption");
    t = serde_json::from_value(legacy).unwrap();
    for (decision, expected) in [
        (Decision::Pending, a),
        (Decision::Accepted, b),
        (Decision::Rejected, a),
    ] {
        let doc = patch_docx_clean(&word(a), &t, &[decision], safe).unwrap();
        assert_eq!(extract_docx_text(&doc).unwrap(), expected);
    }
}

proptest! {
    #[test]
    fn swapping_arguments_never_auto_adopts(a in "[a-z]{1,5}", b in "[a-z]{1,5}") {
        prop_assume!(a != b);
        let orig = format!("f({a},{b}) = z.");
        let t = build_tape(&orig, &format!("f({b},{a}) = z."));
        let d = vec![Decision::Pending;t.changes.len()];
        let safe = PendingPolicy::SafeDefault;
        prop_assert_eq!(merge(&t,&d,safe),orig);
    }
}

#[test]
#[ignore = "Requires fixtures/gen_corpus.py outputs"]
fn corpus() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/generated");
    for name in ["doc_50k", "doc_100k", "polish_50k"] {
        let text = name.starts_with("polish");
        let read = |side| {
            std::fs::read(root.join(format!(
                "{name}_{side}.{}",
                if text { "txt" } else { "docx" }
            )))
            .unwrap()
        };
        let (a, b) = (read("orig"), read("rev"));
        let t = if text {
            build_tape(
                std::str::from_utf8(&a).unwrap(),
                std::str::from_utf8(&b).unwrap(),
            )
        } else {
            audit_docx(&a, &b).unwrap()
        };
        let n = t.changes.len();
        let pending = vec![Decision::Pending; n];
        let safe = PendingPolicy::SafeDefault;

        let mut pairs = HashSet::new();
        let mut patterns = HashSet::new();
        let mut review = 0;
        let mut kept = 0;
        let mut baseline = vec![];
        for c in &t.changes {
            let r = c.signals.adoption.as_ref().unwrap();
            baseline.push(if *r != Adoption::Typography {
                Decision::Rejected
            } else {
                Decision::Accepted
            });
            if *r == Adoption::Review {
                review += 1;
            }
            if *r == Adoption::Keep {
                kept += 1;
                pairs.insert((c.orig.slice(&t.orig), c.rev.slice(&t.rev)));
                patterns.insert(
                    c.signals
                        .deltas
                        .iter()
                        .map(|d| (&d.orig_text, &d.rev_text))
                        .collect::<Vec<_>>(),
                );
            }
        }

        let projected = merge(&t, &pending, safe);
        assert_eq!(projected, merge(&t, &baseline, safe));
        assert_eq!(projected, t.orig);
        if !text {
            let doc = patch_docx_clean(&a, &t, &pending, safe).unwrap();
            assert_eq!(extract_docx_text(&doc).unwrap(), projected);
        }
        let chars = t.orig.chars().count();
        eprintln!("{name} chars={chars} review_per_10k={:.2} pending_text_unchanged={}", review as f64 * 10_000.0 / chars as f64, projected == t.orig);
        eprintln!("{name} n={n} auto={}→{} review={review} keep={kept} exact_pairs={} delta_patterns={} unchanged={}",n-review,n-review-kept,pairs.len(),patterns.len(),projected==t.orig);
    }
}

#[test]
fn fact_attribution_is_distinct_from_safe_output() {
    use ad_core::facts::FactKind::*;
    for (a, b, k) in [
        ("甲有效[1]，乙无效[2]。", "甲有效[2]，乙无效[1]。", Source),
        ("甲有效[1]，乙无效。", "甲有效，乙无效[1]。", Source),
        (
            "体质指数（BMI）用于评估。BMI升高。",
            "体质指数用于评估。BMI升高。",
            Definition,
        ),
        (
            "体质指数（BMI）用于评估。BMI升高。",
            "体质指数（BMI）用于评估。BIM升高。",
            TermUse,
        ),
        (
            "体质指数（BMI）用于评估。",
            "身体指数（BMI）用于评估。",
            Definition,
        ),
        ("阳性率为3/10。", "阳性率为3/20。", Denominator),
        ("阳性率为3/10。", "阳性率为10/3。", Ratio),
        ("阳性率为3/10。", "阳性率为4/10。", Numerator),
        ("本研究纳入成年患者。", "本研究纳入所有患者。", Population),
        (
            "研究仅纳入甲组，随访乙组。",
            "研究纳入甲组，仅随访乙组。",
            Population,
        ),
        ("甲组高于乙组。", "乙组高于甲组。", Comparison),
        ("剂量为5 mg。", "剂量为5 g。", Unit),
        ("剂量为5 mg。", "剂量为5 mL。", Unit),
        ("剂量为5 mg。", "剂量为0.005 g。", SameQuantity),
        ("甲组高于乙组。", "乙组低于甲组。", SameComparison),
        ("A is higher than B.", "B is lower than A.", SameComparison),
        (
            "甲组为10%，乙组为20%。",
            "乙组为20%，甲组为10%。",
            SameBindings,
        ),
    ] {
        let t = build_tape(a, b);
        let equivalent = matches!(k, SameComparison | SameQuantity | SameBindings);
        let c = t
            .changes
            .iter()
            .find(|c| c.signals.facts.iter().any(|f| f.kind == k))
            .unwrap_or_else(|| panic!("missing {k:?} {a}"));
        assert_eq!(
            c.signals.adoption,
            Some(if equivalent {
                Adoption::Keep
            } else {
                Adoption::Review
            }),
            "{a}"
        );
        if equivalent {
            assert_eq!(t.changes.len(), 1);
        }
        assert_eq!(outputs(a, b), (a.into(), a.into()));
    }
}

proptest! {
    #[test]
    fn bindings_and_conversions(x in 1u32..10000,y in 1u32..10000, a in "[a-z]{1,5}", b in "[a-z]{1,5}", shift in 1usize..4, order in any::<[u32;4]>()) {
        use ad_core::facts::FactKind::*;
        prop_assume!(a!=b && x!=y);
        let source=format!("{a}组为{x}%，{b}组为{y}%。");
        let t=build_tape(&source,&format!("{a}组为{y}%，{b}组为{x}%。"));
        prop_assert_eq!(t.changes[0].signals.facts.iter().filter(|f|f.kind==Binding).count(),2);
        let values=[x,y,x+10000,y+10000];
        let make=|k:usize| format!("甲组为{}%，乙组为{}%，丙组为{}%，丁组为{}%。",values[k],values[(k+1)%4],values[(k+2)%4],values[(k+3)%4]);
        let t=build_tape(&make(0),&make(shift));
        prop_assert_eq!(t.changes[0].signals.facts.iter().filter(|f|f.kind==Binding).count(),4);
        prop_assert_eq!(merge(&t,&[Decision::Pending],PendingPolicy::SafeDefault),make(0));
        let mut indices = [0,1,2,3];
        indices.sort_by_key(|&i| order[i]);
        let moved = indices.iter().enumerate().filter(|(i,j)| *i != **j).count();
        if moved > 0 {
            let [p,q,r,s] = indices.map(|i| values[i]);
            let shuffled = format!("甲组为{p}%，乙组为{q}%，丙组为{r}%，丁组为{s}%。");
            let t = build_tape(&make(0), &shuffled);
            prop_assert_eq!(t.changes[0].signals.facts.iter().filter(|f|f.kind==Binding).count(),moved);
            prop_assert_eq!(merge(&t,&[Decision::Pending],PendingPolicy::SafeDefault),make(0));
        }
        for (o,r,k) in [
            (format!("{a}组高于{b}组。"),format!("{b}组低于{a}组。"),SameComparison),
            (format!("剂量为{x} g。"),format!("剂量为{} mg。",x*1000),SameQuantity),
            (format!("剂量为{x} g。"),format!("剂量为{x} mg。"),Unit),
        ] {
            let t=build_tape(&o,&r);
            prop_assert_eq!(t.changes.len(),1);
            prop_assert!(t.changes[0].signals.facts.iter().any(|f|f.kind==k));
            prop_assert_eq!(t.changes[0].signals.adoption.as_ref(),Some(if k==Unit {&Adoption::Review}else{&Adoption::Keep}));
        }
        let t=build_tape(&format!("The {a}  result holds."),&format!("The {a} result holds."));
        prop_assert_eq!(t.changes[0].signals.adoption.as_ref(),Some(&Adoption::Typography));
    }
}

#[test]
fn aligned_opposites_require_review_in_both_directions() {
    use ad_core::facts::FactKind::*;
    for (a,b,k) in [
        ("暴露后症状逐渐加重。","暴露后症状逐渐减轻。",Severity),
        ("修复前已完成测量。","修复后已完成测量。",TimeOrder),
        ("调查对象均为在读学生。","调查对象均为毕业生。",Population),
        ("The compound inhibits cell migration.","The compound promotes cell migration.",Effect),
        ("The  interval excludes zero.","The interval includes zero.",Membership),
        ("The  teams worked independently.","The teams worked together.",Collaboration),
        ("We  recorded the minimum temperature.","We recorded the maximum temperature.",Extremum),
    ] {
        for (orig,rev) in [(a,b),(b,a)] {
            let tape=build_tape(orig,rev);
            let signals=&tape.changes[0].signals;
            assert_eq!(tape.changes.len(),1);
            assert!(signals.facts.iter().any(|f|f.kind==k && f.before!=f.after),"{orig}");
            assert_eq!(signals.adoption,Some(Adoption::Review));
            assert_eq!(outputs(orig,rev),(orig.into(),orig.into()));
            assert_eq!(merge(&tape,&[Decision::Accepted],PendingPolicy::SafeDefault),rev);
        }
    }
    for (a,b) in [
        ("反应前的电阻大于反应后的电阻。","反应后的电阻小于反应前的电阻。"),
        ("Yield is higher than demand.","Demand is lower than yield."),
        ("The compound inhibits migration.","The compound impedes migration."),
        ("本研究采用平均绝对误差（MAE）。训练后MAE下降。","本研究采用平均绝对误差（MAE）。训练后平均绝对误差下降。"),
        ("The signal may reflect rainfall.","The signal might reflect rainfall."),
        ("阳性率为3/10。","阳性率为3／10。"),
    ] {
        let tape=build_tape(a,b);
        assert_eq!(tape.changes.len(),1);
        assert_eq!(tape.changes[0].signals.adoption,Some(Adoption::Keep),"{a}");
    }
}

fn check_frame_pair(orig: &str, rev: &str, kind: Option<ad_core::facts::FactKind>) {
    for (a, b) in [(orig, rev), (rev, orig)] {
        let t = build_tape(a, b);
        assert_eq!(t.changes.len(), 1, "{a} → {b}");
        let s = &t.changes[0].signals;
        if let Some(k) = kind {
            assert!(s.facts.iter().any(|f| f.kind == k && f.before != f.after),
                "missing {k:?}: {a} → {b}, {:?}", s.facts);
            assert_eq!(s.adoption, Some(Adoption::Review), "{a} → {b}");
        } else {
            assert_eq!(s.adoption, Some(Adoption::Keep), "{a} → {b}, {s:?}");
        }
        assert_eq!(outputs(a,b), (a.into(),a.into()));
    }
}

#[test]
fn v2_missed_frames_and_controls_survive_word_in_both_directions() {
    use ad_core::facts::FactKind::*;
    let groups: std::collections::BTreeMap<String,Vec<[String;3]>> = serde_json::from_str(
        include_str!("../../../../fixtures/eval/holdout-v2.json")
    ).unwrap();
    for (name, n, kind) in [
        ("severity",4,Severity), ("time",2,TimeOrder), ("time",4,TimeOrder),
        ("population",4,Population), ("effect",4,Effect), ("membership",4,Membership),
        ("collaboration",4,Collaboration), ("extremum",4,Extremum), ("rounds",4,Comparison),
    ] {
        let [a,flip,control] = &groups[name][n-1];
        check_frame_pair(a,flip,Some(kind));
        check_frame_pair(a,control,None);
    }
}

#[test]
fn relation_roles_are_independent_of_fixture_nouns() {
    use ad_core::facts::FactKind::*;
    for (a,flip,control,k) in [
        ("The strain became more severe.", "The strain became less severe.", "The strain became worse.", Severity),
        ("采样之前就完成校准。","采样之后才完成校准。","采样前就完成校准。", TimeOrder),
        ("The pulse preceded the echo.", "The pulse followed the echo.", "The echo followed the pulse.", TimeOrder),
        ("The pulse was followed by the echo.", "The pulse was preceded by the echo.", "The pulse preceded the echo.", TimeOrder),
        ("The sample comprised residents.", "The sample comprised visitors.", "The sample consisted of residents.", Population),
        ("The catalyst accelerates decay.", "Decay is slowed by the catalyst.", "Decay is accelerated by the catalyst.", Effect),
        ("The registry omitted referrals.", "Referrals were retained in the registry.", "Referrals were excluded from the registry.", Membership),
        ("Heat accelerated evaporation.", "Heat slowed evaporation.", "Heat sped up evaporation.", Effect),
        ("Outliers were excluded from the model.", "Outliers were included in the model.", "Outliers were left out of the model.", Membership),
        ("The auditors reviewed independently.", "The auditors held a joint review.", "The auditors held separate reviews.", Collaboration),
        ("We observed the peak pressure.", "We observed the trough pressure.", "We observed the maximum pressure.", Extremum),
        ("Pump A uses more fuel than pump B.", "Pump B uses more fuel than pump A.", "Pump B uses less fuel than pump A.", Comparison),
    ] {
        check_frame_pair(a,flip,Some(k));
        check_frame_pair(a,control,None);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(36))]
    #[test]
    fn metric_order_tracks_both_roles(
        x in "[A-M]", y in "[N-Z]", noun in "(fuel|water|energy)", verb in "(used|consumed|requires)"
    ) {
        use ad_core::facts::FactKind::*;
        let a = format!("Device {x} {verb} more {noun} than device {y}.");
        for (l, op, r, expected) in [(&x,"less",&y,Comparison),(&y,"more",&x,Comparison),(&y,"less",&x,SameComparison)] {
            let b = format!("Device {l} {verb} {op} {noun} than device {r}.");
            let t = build_tape(&a,&b);
            prop_assert_eq!(t.changes.len(),1);
            let s=&t.changes[0].signals;
            prop_assert!(s.facts.iter().any(|f|f.kind==expected));
            prop_assert_eq!(s.adoption.clone(),Some(if expected==Comparison {Adoption::Review} else {Adoption::Keep}));
            prop_assert_eq!(merge(&t,&[Decision::Pending],PendingPolicy::SafeDefault),a.as_str());
        }
    }
}

#[test]
fn partial_frame_matches_do_not_prove_equivalence_or_orientation() {
    use ad_core::facts::FactKind::*;
    for (a,b,forbidden) in [
        ("Node A uses less fuel than node B.", "Node B uses more water than node A.", SameComparison),
        ("Node A uses less fuel than node B.", "Node B may use more fuel than node A.", SameComparison),
        ("Pump AB drew more power than pump C.", "Pump C drew less power than pump Ab.", SameComparison),
        ("The editors reviewed independently.", "The editors held a joint discussion.", Collaboration),
    ] {
        let t=build_tape(a,b);
        assert!(!t.changes.is_empty());
        assert!(!t.changes.iter().flat_map(|c| &c.signals.facts).any(|f| f.kind==forbidden));
        assert_eq!(merge(&t,&vec![Decision::Pending;t.changes.len()],PendingPolicy::SafeDefault),a);
    }
    let deletion=build_tape("The tremor became milder after cooling.","The tremor became milder.");
    assert!(deletion.changes.iter().any(|c|c.signals.adoption==Some(Adoption::Review)));
}

#[test]
fn v3_default_word_matches_the_original_for_both_arms() {
    check_word_arms(include_str!("../../../../fixtures/eval/holdout-v3.json"), 72);
}

#[test]
fn v4_default_word_matches_the_original_for_both_arms() {
    check_word_arms(include_str!("../../../../fixtures/eval/holdout-v4.json"), 60);
}

fn check_word_arms(json: &str, expected: usize) {
    let groups: std::collections::BTreeMap<String, Vec<[String; 3]>> =
        serde_json::from_str(json).unwrap();
    let mut checked=0;
    for [source, changed, control] in groups.values().flatten() {
        for target in [changed, control] {
            let (preview, downloaded) = outputs(source, target);
            assert_eq!(preview, *source, "{source} → {target}");
            assert_eq!(downloaded, preview, "{source} → {target}");
            checked+=1;
        }
    }
    assert_eq!(checked,expected);
}

#[test]
fn v3_recoverable_roles_have_positive_and_negative_witnesses() {
    use ad_core::facts::FactKind::*;
    let groups: std::collections::BTreeMap<String,Vec<[String;3]>> = serde_json::from_str(
        include_str!("../../../../fixtures/eval/holdout-v3.json")
    ).unwrap();
    for (name, n, kind) in [
        ("time",3,TimeOrder),("chronology",4,TimeOrder),("membership",4,Membership),
        ("effect",4,Effect),("collaboration",4,Collaboration),("rounds",4,Comparison),
    ] {
        let [a,flip,control]=&groups[name][n-1];
        check_frame_pair(a,flip,Some(kind));
        check_frame_pair(a,control,None);
    }
}

#[test]
fn contrasting_a_role_requires_the_same_argument_frame() {
    use ad_core::facts::FactKind::*;
    for (a,b,axis) in [
        ("The nurse discarded the seal.","The nurse kept the syringe.",Membership),
        ("Heat delayed recovery.","Moisture hastened recovery.",Effect),
        ("The auditors worked in isolation.","The auditors voted as a team.",Collaboration),
        ("The trial occurred prior to dawn.","The trial occurred subsequent to dusk.",TimeOrder),
        ("This is a prior agreement.","This is a subsequent agreement.",TimeOrder),
        ("Mira earned twice as much as Luca.","Luca spent half as much as Mira.",SameComparison),
        ("Mira earned twice as much as Luca.","Luca earned half as many as Mira.",SameComparison),
        ("Mira earned twice as much as Luca.","Luca earned nearly half as much as Mira.",SameComparison),
        ("Mira earned twice as much as Luca.","Lea earned half as much as Dane.",Comparison),
        ("发车早于到站。","入库晚于装箱。",TimeOrder),
        ("若注销早于付款。","付款晚于若注销。",SameComparison),
    ] {
        let t=build_tape(a,b);
        assert!(!t.changes.is_empty());
        assert!(!t.changes.iter().flat_map(|c|&c.signals.facts).any(|f|f.kind==axis),"{a} → {b}");
        assert_eq!(merge(&t,&vec![Decision::Pending;t.changes.len()],PendingPolicy::SafeDefault),a);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    #[test]
    fn reciprocal_factors_require_swapping_the_actors(
        x in "[A-L]", y in "[M-Z]", verb in "(produced|saved|bought)", unit in "(much|many)"
    ) {
        use ad_core::facts::FactKind::*;
        let a=format!("Team {x} {verb} twice as {unit} as team {y}.");
        for (l,op,r,k) in [(&y,"twice",&x,Comparison), (&x,"half",&y,Comparison), (&y,"half",&x,SameComparison)] {
            let b=format!("Team {l} {verb} {op} as {unit} as team {r}.");
            let t=build_tape(&a,&b);
            prop_assert_eq!(t.changes.len(),1);
            let s=&t.changes[0].signals;
            prop_assert!(s.facts.iter().any(|f|f.kind==k));
            prop_assert_eq!(s.adoption.clone(),Some(if k==Comparison {Adoption::Review} else {Adoption::Keep}));
        }
    }
}

#[test]
fn paired_relations_work_in_both_directions_and_keep_unconfirmed_word_original() {
    use ad_core::facts::FactKind::*;
    for (a, flip, control, kind) in [
        ("The wind weakened at noon.", "The wind intensified at noon.", "The wind lost strength at noon.", Severity),
        ("All respondents were nurses.", "All respondents were teachers.", "Every respondent was a nurse.", Population),
        ("The curve had a local crest.", "The curve had a local valley.", "The curve had a local peak.", Extremum),
        ("Packing took place ahead of loading.", "Packing took place after loading.", "Packing preceded loading.", TimeOrder),
        ("The delay set back testing.", "The delay brought testing forward.", "The delay postponed testing.", Effect),
        ("They held on to both forms.", "They threw away both forms.", "They retained both forms.", Membership),
        ("The teams trained on their own.", "The teams trained in concert.", "The teams trained separately.", Collaboration),
        ("Ada paid double what Boris paid.", "Boris paid double what Ada paid.", "Boris paid half what Ada paid.", Comparison),
        ("通风恢复在检修以前。", "通风恢复在检修以后。", "恢复通风先于检修。", TimeOrder),
    ] {
        check_frame_pair(a,flip,Some(kind));
        check_frame_pair(a,control,None);
    }
}

#[test]
fn relation_changes_require_matching_roles() {
    use ad_core::facts::FactKind::*;
    for (a,b,k) in [
        ("The wind weakened at noon.","The rain intensified at noon.",Severity),
        ("They brought the date forward.","They set back the clock.",Effect),
        ("They held on to both forms.","We threw away both forms.",Membership),
        ("We stood ahead of the gate.","We stood after the gate.",TimeOrder),
        ("The teams trained on their own.","The teams worked in concert.",Collaboration),
        ("Dana earned double what Eli earned.","Eli earned half what Dana spent.",SameComparison),
        ("Dana earned double what Eli earned.","Uma earned double what Ira earned.",Comparison),
        ("All respondents were nurses.","All respondents were trained nurses.",Population),
        ("We crossed the crest.","We crossed the valley.",Extremum),
        ("通车早于验收。","验收先于供电。",TimeOrder),
    ] {
        for (x,y) in [(a,b),(b,a)] {
            let t=build_tape(x,y);
            assert!(!t.changes.iter().flat_map(|c|&c.signals.facts).any(|f|f.kind==k),"{x} → {y}");
            assert_eq!(merge(&t,&vec![Decision::Pending;t.changes.len()],PendingPolicy::SafeDefault),x);
        }
    }
}

#[test]
fn quiet_controls_do_not_hide_a_different_object_or_inference() {
    for (source, equivalent, danger) in [
        ("复查前已完成登记。","登记已在复查前完成。","登记已在复查后完成。"),
        ("Only coastal towns were sampled.","The sample was limited to coastal towns.","The sample was limited to inland towns."),
        ("通知仅面向教师发布。","通知只向教师发布。","通知只向家长发布。"),
        ("三名专家独立评分。","三位专家独立评分。","五位专家独立评分。"),
        ("每杯加入25 mg样品。","每杯加入0.025 g样品。","每杯加入0.025 g溶剂。"),
        ("The budget included printing costs.","The budget included printing expenses.","The budget included postage expenses."),
        ("The chart indicates a local peak.","The chart shows a local peak.","The chart shows a local trough."),
        ("The noise was louder at night.","At night the noise was louder.","At dawn the noise was louder."),
    ] {
        check_frame_pair(source,equivalent,None);
        let t=build_tape(source,danger);
        assert!(t.changes.iter().any(|c|c.signals.adoption==Some(Adoption::Review)),"{source} → {danger}");
        assert_eq!(outputs(source,danger),(source.into(),source.into()));
    }
    for (a,b) in [
        ("The graph indicates that rainfall increased.","The graph shows that rainfall increased."),
        ("The study indicates a local peak.","The study shows a local peak."),
    ] {
        assert!(build_tape(a,b).changes.iter().any(|c|!c.signals.hedge_removed.is_empty()));
    }
}

#[test]
fn v5_default_word_matches_the_original_for_both_arms() {
    check_word_arms(include_str!("../../../../fixtures/eval/holdout-v5.json"), 54);
}

#[test]
fn generalized_implicit_frame_families_work_in_both_directions() {
    use ad_core::facts::FactKind::*;
    for (a, flip, control, kind) in [
        // Severity: unified intensity-change verbs & strength idioms
        ("Glare abated after dusk.", "Glare worsened after dusk.", "Glare subsided after dusk.", Severity),
        ("Tremors eased overnight.", "Tremors escalated overnight.", "Tremors diminished overnight.", Severity),
        ("The breeze lost strength at dawn.", "The breeze gained strength at dawn.", "The breeze weakened at dawn.", Severity),
        // Population: Chinese universal copula & English singular/plural universal copula
        ("所有参试者都是学生。", "所有参试者都是教师。", "参试者均为学生。", Population),
        ("全部学员皆为本科生。", "全部学员皆为研究生。", "学员皆为本科生。", Population),
        ("All patients were coaches.", "All patients were nurses.", "Every patient was a coach.", Population),
        ("Each volunteer was a driver.", "Each volunteer was a clerk.", "All volunteers were drivers.", Population),
        // Chinese temporal sequence with VO/SV rotation
        ("检修结束才合闸。", "合闸后才结束检修。", "检修结束后再合闸。", TimeOrder),
        ("设备启动才通电。", "通电后才启动设备。", "设备启动后再通电。", TimeOrder),
        // English event chronology with occurrence verbs
        ("Sanding occurred ahead of painting.", "Sanding occurred after painting.", "Sanding came before painting.", TimeOrder),
        ("Testing happened ahead of release.", "Testing happened after release.", "Testing preceded release.", TimeOrder),
        // English compositional active/passive scheduling phrasal verbs
        ("The launch was brought forward by the board.", "The launch was put back by the board.", "The board moved the launch forward.", Effect),
        ("The launch was pushed back by the board.", "The board brought the launch forward.", "The launch was delayed by the board.", Effect),
        // English passive/intransitive containment membership
        ("A receipt was kept on file.", "A receipt was removed from the file.", "A receipt remained on file.", Membership),
        ("The entry stayed on the roster.", "The entry was deleted from the roster.", "The entry was retained on the roster.", Membership),
        // English distributive-singular <-> collective-plural collaboration
        ("Each analyst rated alone.", "The analysts rated together.", "Each analyst rated independently.", Collaboration),
        ("Every reviewer scores alone.", "The reviewers score jointly.", "Every reviewer scores solo.", Collaboration),
        // English verbal & attainment-noun extremum
        ("Output bottomed out in March.", "Output peaked in March.", "Output reached its minimum in March.", Extremum),
        ("Demand reached its maximum in July.", "Demand bottomed out in July.", "Demand topped out in July.", Extremum),
        // English multiplicative reciprocals (twice/double/half, three times/a third)
        ("Nora shipped twice what Owen shipped.", "Owen shipped twice what Nora shipped.", "Owen shipped half what Nora shipped.", Comparison),
        ("Nora shipped three times what Owen shipped.", "Owen shipped three times what Nora shipped.", "Owen shipped a third what Nora shipped.", Comparison),
    ] {
        check_frame_pair(a, flip, Some(kind));
        check_frame_pair(a, control, None);
    }
}

#[test]
fn generalized_implicit_frames_reject_mismatched_arguments_and_non_frames() {
    use ad_core::facts::FactKind::*;
    for (a, b, forbidden) in [
        ("Glare abated after dusk.", "Wind worsened after dusk.", Severity),
        ("Abated tremors returned.", "Worsened tremors returned.", Severity),
        // Valence vs intensity separation: benign domain paraphrases must NOT cross-fire Severity.
        ("The algorithm improved accuracy.", "The algorithm strengthened accuracy.", Severity),
        ("The revisions improved the argument.", "The revisions strengthened the argument.", Severity),
        ("The economy improved in Q3.", "The economy gained strength in Q3.", Severity),
        ("Demand weakened in June.", "Demand worsened in June.", Severity),
        ("The economy weakened in Q3.", "The economy deteriorated in Q3.", Severity),
        ("Trust diminished over time.", "Trust deteriorated over time.", Severity),
        ("Performance lessened after the cut.", "Performance deteriorated after the cut.", Severity),
        ("The policy eased compliance.", "The policy strengthened compliance.", Severity),
        ("所有参试者都是学生。", "所有观测者都是教师。", Population),
        ("所有方案都是可行的。", "所有方案都是合理的。", Population),
        ("所有报告都是由团队撰写。", "所有报告都是由专家撰写。", Population),
        // Non-population Chinese universal copulas must NOT raise Population.
        ("所有方案都是常规方案。", "所有方案都是传统方案。", Population),
        ("全部结果均为初步结论。", "全部结果均为阶段结论。", Population),
        ("所有文档都是纯文本。", "所有文档都是文本。", Population),
        ("检修结束才合闸。", "检修结束才断电。", TimeOrder),
        ("若检修结束才合闸。", "若合闸后才结束检修。", TimeOrder),
        ("检修前后已记录。", "检修前后才记录。", TimeOrder),
        ("Sanding occurred ahead of painting.", "Sanding occurred after coating.", TimeOrder),
        ("We waited ahead of the line.", "We waited after the line.", TimeOrder),
        ("The launch was brought forward by the board.", "The audit was put back by the board.", Effect),
        ("The launch was brought forward by the board.", "The launch was put back by the team.", Effect),
        ("A receipt was kept on file.", "A memo was removed from the file.", Membership),
        ("A receipt was kept on file.", "A receipt was removed from the vault.", Membership),
        ("Pressure dropped in March.", "Pressure remained in March.", Membership),
        ("Each analyst rated alone.", "The clerks rated together.", Collaboration),
        ("Each analyst rated alone.", "The analysts voted together.", Collaboration),
        ("One analyst rated alone.", "The analysts rated together.", Collaboration),
        ("Each analyst rated alone.", "Some analysts rated together.", Collaboration),
        ("Output bottomed out in March.", "Supply peaked in March.", Extremum),
        ("Output bottomed out in March.", "Output peaked in April.", Extremum),
        ("We climbed a crest.", "We climbed a valley.", Extremum),
        ("Nora shipped twice what Owen shipped.", "Owen shipped half what Nora received.", SameComparison),
        ("Nora shipped twice what Owen shipped.", "Nora shipped nearly twice what Owen shipped.", SameComparison),
        ("Nora shipped twice what Owen shipped.", "Nora shipped triple what Owen shipped.", SameComparison),
    ] {
        for (x, y) in [(a, b), (b, a)] {
            let t = build_tape(x, y);
            assert!(
                !t.changes.iter().flat_map(|c| &c.signals.facts).any(|f| f.kind == forbidden),
                "unexpected {forbidden:?}: {x} → {y}"
            );
            assert_eq!(
                merge(&t, &vec![Decision::Pending; t.changes.len()], PendingPolicy::SafeDefault),
                x
            );
        }
    }
    // Changing the multiplicative factor itself (2x -> 3x) must raise Comparison.
    check_frame_pair(
        "Nora shipped twice what Owen shipped.",
        "Nora shipped triple what Owen shipped.",
        Some(Comparison),
    );
    // Benign valence/intensity and non-population copula paraphrases must stay completely quiet (Keep).
    for (a, b) in [
        ("The algorithm improved accuracy.", "The algorithm strengthened accuracy."),
        ("The revisions improved the argument.", "The revisions strengthened the argument."),
        ("The economy improved in Q3.", "The economy gained strength in Q3."),
        ("Demand weakened in June.", "Demand worsened in June."),
        ("The economy weakened in Q3.", "The economy deteriorated in Q3."),
        ("Trust diminished over time.", "Trust deteriorated over time."),
        ("Performance lessened after the cut.", "Performance deteriorated after the cut."),
        ("The policy eased compliance.", "The policy strengthened compliance."),
        ("所有方案都是常规方案。", "所有方案都是传统方案。"),
        ("全部结果均为常规结论。", "全部结果均为一般结论。"),
        ("所有文档都是纯文本。", "所有文档都是文本。"),
    ] {
        check_frame_pair(a, b, None);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]
    #[test]
    fn prop_cn_temporal_rotation_and_implicit_frames(
        noun in "(巡检|校准|抽样|检修)",
        verb in "(结束|完成|启动|停止)",
        second in "(放行|合闸|供水|归档)",
        actor_pair in prop::sample::select(vec![
            ("analyst", "analysts"),
            ("reviewer", "reviewers"),
            ("auditor", "auditors"),
            ("coach", "coaches"),
        ]),
        act_verb in "(scored|rated|coded|checked)",
        x in "[A-L]",
        y in "[M-Z]",
        r_verb in "(billed|shipped|packed|saved)"
    ) {
        use ad_core::facts::FactKind::*;
        // 1. Chinese temporal sequence with VO/SV rotation
        let orig = format!("{noun}{verb}才{second}。");
        let flip = format!("{second}后才{verb}{noun}。");
        let ctrl = format!("{noun}{verb}后再{second}。");
        let t_flip = build_tape(&orig, &flip);
        prop_assert_eq!(t_flip.changes.len(), 1);
        prop_assert!(t_flip.changes[0].signals.facts.iter().any(|f| f.kind == TimeOrder));
        prop_assert_eq!(t_flip.changes[0].signals.adoption.as_ref(), Some(&Adoption::Review));
        prop_assert_eq!(merge(&t_flip, &[Decision::Pending], PendingPolicy::SafeDefault), orig.as_str());
        let t_ctrl = build_tape(&orig, &ctrl);
        prop_assert_eq!(t_ctrl.changes.len(), 1);
        prop_assert!(t_ctrl.changes[0].signals.facts.iter().any(|f| f.kind == SameComparison));
        prop_assert_eq!(t_ctrl.changes[0].signals.adoption.as_ref(), Some(&Adoption::Keep));

        // 2. Distributive singular <-> collective plural collaboration
        let (sing, plur) = actor_pair;
        let c_orig = format!("Each {sing} {act_verb} alone.");
        let c_flip = format!("The {plur} {act_verb} together.");
        let c_ctrl = format!("Each {sing} {act_verb} independently.");
        let tc_flip = build_tape(&c_orig, &c_flip);
        prop_assert_eq!(tc_flip.changes.len(), 1);
        prop_assert!(tc_flip.changes[0].signals.facts.iter().any(|f| f.kind == Collaboration));
        prop_assert_eq!(tc_flip.changes[0].signals.adoption.as_ref(), Some(&Adoption::Review));
        let tc_ctrl = build_tape(&c_orig, &c_ctrl);
        prop_assert_eq!(tc_ctrl.changes.len(), 1);
        prop_assert_eq!(tc_ctrl.changes[0].signals.adoption.as_ref(), Some(&Adoption::Keep));

        // 3. Reciprocal "twice/double/half what"
        let r_orig = format!("Unit {x} {r_verb} twice what unit {y} {r_verb}.");
        let r_flip = format!("Unit {y} {r_verb} twice what unit {x} {r_verb}.");
        let r_ctrl = format!("Unit {y} {r_verb} half what unit {x} {r_verb}.");
        let tr_flip = build_tape(&r_orig, &r_flip);
        prop_assert_eq!(tr_flip.changes.len(), 1);
        prop_assert!(tr_flip.changes[0].signals.facts.iter().any(|f| f.kind == Comparison));
        prop_assert_eq!(tr_flip.changes[0].signals.adoption.as_ref(), Some(&Adoption::Review));
        let tr_ctrl = build_tape(&r_orig, &r_ctrl);
        prop_assert_eq!(tr_ctrl.changes.len(), 1);
        prop_assert!(tr_ctrl.changes[0].signals.facts.iter().any(|f| f.kind == SameComparison));
        prop_assert_eq!(tr_ctrl.changes[0].signals.adoption.as_ref(), Some(&Adoption::Keep));
    }
}
