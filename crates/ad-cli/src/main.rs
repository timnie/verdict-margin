use ad_core::{
    audit_docx, audit_hybrid_docx_text, audit_text, audit_hybrid_text_docx_with_rulebook, merge, patch_docx_clean,
    patch_docx_tracked, Decision, DocumentTape, Locale, PendingPolicy, RiskKind, RiskTier,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Display;
use std::path::Path;
use std::str::FromStr;
use std::time::Instant;
use std::{env, fs, process};

#[derive(Serialize)]
struct CliSummary {
    orig_chars: usize, rev_chars: usize, changes: usize, units: usize,
    tier1_semantic: usize, tier2_voice_slop: usize, tier3_surface: usize, relocations: usize,
    merged_chars: usize, repeat: usize, elapsed_ms: f64, per_run_ms: f64,
    risk_breakdown: BTreeMap<String, usize>,
}

fn die(msg: impl Display, code: i32) -> ! { eprintln!("{msg}"); process::exit(code); }

fn usage() -> ! {
    die("usage: ad-cli <orig> <rev> [--repeat N] [--locale zh-CN|zh-TW|en] [--json] [--export-clean <path>] [--export-tracked <path>] [--author <name>]", 2)
}

fn is_docx_bytes(path: &Path, bytes: &[u8]) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("docx")) || bytes.starts_with(b"PK\x03\x04")
}

fn read_utf8<'a>(label: &str, bytes: &'a [u8]) -> Result<&'a str, String> {
    std::str::from_utf8(bytes).map_err(|e| format!("{label} file is not UTF-8: {e}"))
}

fn run_once(orig_path: &Path, orig_bytes: &[u8], rev_path: &Path, rev_bytes: &[u8]) -> Result<DocumentTape, String> {
    match (is_docx_bytes(orig_path, orig_bytes), is_docx_bytes(rev_path, rev_bytes)) {
        (true, true) => audit_docx(orig_bytes, rev_bytes).map_err(|e| e.to_string()),
        (true, false) => audit_hybrid_docx_text(orig_bytes, read_utf8("revised", rev_bytes)?).map_err(|e| e.to_string()),
        (false, false) => Ok(audit_text(read_utf8("original", orig_bytes)?, read_utf8("revised", rev_bytes)?)),
        (false, true) => audit_hybrid_text_docx_with_rulebook(read_utf8("original", orig_bytes)?, rev_bytes, &Default::default()).map_err(|e| e.to_string()),
    }
}

fn main() {
    let (mut positional, mut repeat, mut locale, mut json_out) = (Vec::new(), 1usize, Locale::ZhCn, false);
    let (mut export_clean, mut export_tracked, mut author) = (None, None, "Acceptance Desk".to_string());
    let mut args = env::args().skip(1);
    let next_val = |it: &mut std::iter::Skip<env::Args>| it.next().unwrap_or_else(|| usage());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--repeat" => repeat = next_val(&mut args).parse().ok().filter(|&n| n > 0).unwrap_or_else(|| usage()),
            "--locale" => locale = Locale::from_str(&next_val(&mut args)).unwrap_or_else(|e| die(e, 2)),
            "--export-clean" => export_clean = Some(next_val(&mut args)),
            "--export-tracked" => export_tracked = Some(next_val(&mut args)),
            "--author" => author = next_val(&mut args),
            "--json" => json_out = true,
            "-h" | "--help" => usage(),
            a if a.starts_with('-') => { eprintln!("unknown option: {a}"); usage(); }
            _ => positional.push(arg),
        }
    }
    if positional.len() != 2 { usage(); }

    let (orig_path, rev_path) = (Path::new(&positional[0]), Path::new(&positional[1]));
    let orig_bytes = fs::read(orig_path).unwrap_or_else(|e| die(format!("failed to read {}: {e}", orig_path.display()), 1));
    let rev_bytes = fs::read(rev_path).unwrap_or_else(|e| die(format!("failed to read {}: {e}", rev_path.display()), 1));

    let start = Instant::now();
    let mut tape = None;
    for _ in 0..repeat {
        tape = Some(run_once(orig_path, &orig_bytes, rev_path, &rev_bytes).unwrap_or_else(|e| die(format!("audit failed: {e}"), 1)));
    }
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let tape = tape.expect("repeat >= 1");

    let pending = vec![Decision::Pending; tape.changes.len()];
    let merged = merge(&tape, &pending, PendingPolicy::SafeDefault);
    if !tape.orig.is_empty() && merged.is_empty() { die("merge produced empty output for non-empty original document", 1); }

    if export_clean.is_some() || export_tracked.is_some() {
        if !is_docx_bytes(orig_path, &orig_bytes) { die("--export-clean and --export-tracked require a .docx original file", 1); }
        let write_out = |path: &str, label: &str, res: Result<Vec<u8>, _>| {
            let bytes = res.unwrap_or_else(|e| die(format!("{label} failed: {e}"), 1));
            fs::write(path, bytes).unwrap_or_else(|e| die(format!("failed to write {path}: {e}"), 1));
        };
        if let Some(ref p) = export_clean { write_out(p, "export-clean", patch_docx_clean(&orig_bytes, &tape, &pending, PendingPolicy::SafeDefault)); }
        if let Some(ref p) = export_tracked { write_out(p, "export-tracked", patch_docx_tracked(&orig_bytes, &tape, &pending, PendingPolicy::Revised, &author)); }
    }

    let (mut tiers, mut relocations, mut by_kind) = ([0usize; 3], 0, BTreeMap::<RiskKind, usize>::new());
    for c in &tape.changes {
        tiers[match c.signals.tier { RiskTier::SemanticRisk => 0, RiskTier::VoiceSlop => 1, RiskTier::SurfaceCopyedit => 2 }] += 1;
        relocations += usize::from(c.signals.relocation.is_some());
        *by_kind.entry(c.signals.primary_kind).or_insert(0) += 1;
    }

    let summary = CliSummary {
        orig_chars: tape.orig.chars().count(), rev_chars: tape.rev.chars().count(),
        changes: tape.changes.len(), units: tape.units.len(),
        tier1_semantic: tiers[0], tier2_voice_slop: tiers[1], tier3_surface: tiers[2],
        relocations, merged_chars: merged.chars().count(), repeat, elapsed_ms, per_run_ms: elapsed_ms / repeat as f64,
        risk_breakdown: by_kind.into_iter().map(|(k, v)| (k.label(locale).to_string(), v)).collect(),
    };

    if json_out {
        println!("{}", serde_json::to_string_pretty(&summary).expect("serialize summary"));
    } else {
        println!(
            "chars={}->{} changes={} units={} tier1={} tier2={} tier3={} relocations={} merged_chars={} elapsed={:.2}ms ({:.2}ms/run)",
            summary.orig_chars, summary.rev_chars, summary.changes, summary.units,
            summary.tier1_semantic, summary.tier2_voice_slop, summary.tier3_surface,
            summary.relocations, summary.merged_chars, summary.elapsed_ms, summary.per_run_ms
        );
        for (label, count) in &summary.risk_breakdown { println!("  {label}: {count}"); }
    }
}
