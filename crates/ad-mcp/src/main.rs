use ad_core::{
    audit_docx_with_rulebook, audit_hybrid_docx_text_with_rulebook, audit_text_with_rulebook,
    DocumentTape, Locale, PersonalRulebook, RiskKind, RiskTier,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;

#[derive(Deserialize)]
struct AuthChange { change_id: Option<usize>, #[serde(default)] reason: String, orig_quote: String }
#[derive(Deserialize)]
struct AuditArgs {
    orig: Option<String>, rev: Option<String>, orig_path: Option<String>, rev_path: Option<String>,
    skill_md_path: Option<String>, #[serde(default)] attempt: u32, locale: Option<String>,
    #[serde(default)] authorized_changes: Vec<AuthChange>,
}
#[derive(Serialize)]
struct Blocker { change_id: usize, kind: String, hard_block: bool, reverted_before: bool, orig: String, rev: String }
#[derive(Serialize)]
struct InvalidProof { change_id: Option<usize>, orig_quote: String, reason: String }

fn load_rulebook(explicit: Option<&str>) -> Result<PersonalRulebook, String> {
    let default_path = || std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".verdict-margin").join("SKILL.md"));
    let path = match explicit.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => match default_path().filter(|p| p.exists()) { Some(p) => p, None => return Ok(PersonalRulebook::default()) },
    };
    PersonalRulebook::parse_skill_md(&fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?)
        .map_err(|e| e.to_string())
}

fn is_docx(p: &str) -> bool { Path::new(p).extension().is_some_and(|e| e.eq_ignore_ascii_case("docx")) }

fn read_side(text: Option<&str>, path: Option<&str>, label: &str) -> Result<String, String> {
    match (text, path) {
        (Some(t), _) => Ok(t.to_string()),
        (_, Some(p)) => fs::read_to_string(p).map_err(|e| e.to_string()),
        _ => Err(format!("missing {label} or {label}_path")),
    }
}

fn run_audit_tape(args: &AuditArgs, rb: &PersonalRulebook) -> Result<DocumentTape, String> {
    match (args.orig_path.as_deref(), args.rev_path.as_deref()) {
        (Some(op), Some(rp)) if is_docx(op) && is_docx(rp) => {
            audit_docx_with_rulebook(&fs::read(op).map_err(|e| e.to_string())?, &fs::read(rp).map_err(|e| e.to_string())?, rb).map_err(|e| e.to_string())
        }
        (Some(op), _) if is_docx(op) => {
            let rev = read_side(args.rev.as_deref(), args.rev_path.as_deref(), "rev")?;
            audit_hybrid_docx_text_with_rulebook(&fs::read(op).map_err(|e| e.to_string())?, &rev, rb).map_err(|e| e.to_string())
        }
        _ => {
            let orig = read_side(args.orig.as_deref(), args.orig_path.as_deref(), "orig")?;
            let rev = read_side(args.rev.as_deref(), args.rev_path.as_deref(), "rev")?;
            Ok(audit_text_with_rulebook(&orig, &rev, rb))
        }
    }
}

fn handle_audit_revision(raw_args: Value) -> Result<Value, String> {
    let args: AuditArgs = serde_json::from_value(raw_args).map_err(|e| e.to_string())?;
    let locale = args.locale.as_deref().map_or(Ok(Locale::ZhCn), Locale::from_str).map_err(|e| e.to_string())?;
    let rb = load_rulebook(args.skill_md_path.as_deref())?;
    let tape = run_audit_tape(&args, &rb)?;

    let (mut verified_ids, mut invalid_proofs) = (HashSet::<usize>::new(), Vec::<InvalidProof>::new());
    for auth in &args.authorized_changes {
        let q = auth.orig_quote.trim();
        let valid_len = q.chars().count() >= 6;
        if let Some(cid) = auth.change_id {
            if valid_len && tape.changes.get(cid).is_some_and(|c| c.orig.slice(&tape.orig).contains(q) || tape.orig.contains(q)) {
                verified_ids.insert(cid);
            } else {
                let reason = if auth.reason.is_empty() { "quote_not_found_in_original".into() } else { format!("unverified_quote: {}", auth.reason) };
                invalid_proofs.push(InvalidProof { change_id: Some(cid), orig_quote: q.to_string(), reason });
            }
        } else if valid_len && tape.orig.contains(q) {
            for c in &tape.changes { if c.orig.slice(&tape.orig).contains(q) { verified_ids.insert(c.id.0); } }
        } else {
            invalid_proofs.push(InvalidProof { change_id: None, orig_quote: q.to_string(), reason: "quote_not_found_in_original".into() });
        }
    }

    let (mut blockers, mut verified_tier1, mut surface_count) = (Vec::new(), 0usize, 0usize);
    for c in &tape.changes {
        let is_hard = c.signals.reverted_before || c.signals.kinds.iter().any(|k| matches!(k, RiskKind::AiSlop | RiskKind::DefensiveHedge));
        let push_blocker = |list: &mut Vec<Blocker>, hard_block: bool| list.push(Blocker {
            change_id: c.id.0, kind: c.signals.primary_kind.label(locale).to_string(), hard_block,
            reverted_before: c.signals.reverted_before, orig: c.orig.slice(&tape.orig).to_string(), rev: c.rev.slice(&tape.rev).to_string(),
        });
        if is_hard { push_blocker(&mut blockers, true); }
        else if c.signals.tier == RiskTier::SemanticRisk {
            if verified_ids.contains(&c.id.0) { verified_tier1 += 1; } else { push_blocker(&mut blockers, false); }
        } else { surface_count += 1; }
    }

    let has_issues = !blockers.is_empty() || !invalid_proofs.is_empty();
    Ok(json!({
        "status": if has_issues && args.attempt < 2 { "REJECT_AND_REWRITE" } else { "PASS_TO_HUMAN_REVIEW" },
        "attempt": args.attempt, "circuit_breaker_triggered": has_issues && args.attempt >= 2,
        "total_changes": tape.changes.len(), "surface_copyedits": surface_count, "verified_tier1": verified_tier1,
        "blockers": blockers, "invalid_proofs": invalid_proofs, "pinned_boundaries": rb.pinned_boundaries,
    }))
}

fn handle_get_guardrails(raw_args: Value) -> Result<Value, String> {
    let locale = raw_args.get("locale").and_then(Value::as_str).map_or(Ok(Locale::ZhCn), Locale::from_str).map_err(|e| e.to_string())?;
    let rb = load_rulebook(raw_args.get("skill_md_path").and_then(Value::as_str))?;
    Ok(json!({
        "contract": rb.compile_revision_contract(locale), "blocked_terms": rb.intercept_terms(),
        "pinned_boundaries": rb.pinned_boundaries, "rejected_claims_count": rb.rejected_claims.len(),
    }))
}

fn tools_schema() -> Value {
    json!({ "tools": [
        {
            "name": "audit_revision",
            "description": "Pre-flight proof-carrying audit blocking AI slop, reverted claims, and unverified Tier-1 mutations unless backed by verbatim orig_quote verified in Rust. Enforces attempt >= 2 circuit breaker.",
            "inputSchema": { "type": "object", "properties": {
                "orig": { "type": "string" }, "rev": { "type": "string" },
                "orig_path": { "type": "string" }, "rev_path": { "type": "string" },
                "skill_md_path": { "type": "string" }, "attempt": { "type": "integer", "minimum": 0 },
                "locale": { "type": "string", "enum": ["zh-CN", "zh-TW", "en"] },
                "authorized_changes": { "type": "array", "items": { "type": "object", "required": ["orig_quote"],
                    "properties": { "change_id": { "type": "integer" }, "reason": { "type": "string" }, "orig_quote": { "type": "string" } } } }
            } }
        },
        {
            "name": "get_guardrails",
            "description": "Return compiled anti-drift revision contract, pinned boundaries, and blocked phrases from SKILL.md.",
            "inputSchema": { "type": "object", "properties": {
                "skill_md_path": { "type": "string" }, "locale": { "type": "string", "enum": ["zh-CN", "zh-TW", "en"] }
            } }
        }
    ] })
}

fn dispatch(req: &Value) -> Option<Value> {
    let id = req.get("id")?.clone();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    let ok = |res: Value| Some(json!({ "jsonrpc": "2.0", "id": id, "result": res }));
    let err = |code: i64, msg: String| Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } }));
    match method {
        "initialize" => ok(json!({ "protocolVersion": "2024-11-05", "capabilities": { "tools": {} }, "serverInfo": { "name": "ad-mcp", "version": env!("CARGO_PKG_VERSION") } })),
        "ping" => ok(json!({})),
        "tools/list" => ok(tools_schema()),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let res = match name {
                "audit_revision" => handle_audit_revision(args),
                "get_guardrails" => handle_get_guardrails(args),
                _ => return err(-32601, format!("unknown tool: {name}")),
            };
            match res {
                Ok(data) => ok(json!({ "content": [{ "type": "text", "text": serde_json::to_string(&data).unwrap_or_default() }], "structuredContent": data, "isError": false })),
                Err(msg) => ok(json!({ "content": [{ "type": "text", "text": msg }], "isError": true })),
            }
        }
        _ => err(-32601, format!("method not found: {method}")),
    }
}

fn run_init(args: &[String]) -> io::Result<()> {
    let write_cfg = args.iter().any(|a| a == "--write");
    let custom_skill = args.windows(2).find(|w| w[0] == "--skill-path").map(|w| PathBuf::from(&w[1]));
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let skill_path = custom_skill.unwrap_or_else(|| home.join(".verdict-margin").join("SKILL.md"));
    if !skill_path.exists() {
        if let Some(parent) = skill_path.parent() { fs::create_dir_all(parent)?; }
        fs::write(&skill_path, PersonalRulebook::default().export_skill_md(Locale::ZhCn))?;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ad-mcp"));
    let snippet = json!({ "mcpServers": { "verdict-margin": { "command": exe.to_string_lossy() } } });
    let ping_ok = dispatch(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})).is_some()
        && dispatch(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).is_some();
    if write_cfg {
        for target in [home.join(".cursor").join("mcp.json"), home.join(".claude.json")] {
            if !target.parent().is_some_and(Path::exists) { continue; }
            let mut doc: Value = fs::read_to_string(&target).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}));
            if let Some(obj) = doc.as_object_mut() {
                let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
                if let Some(map) = servers.as_object_mut() {
                    map.insert("verdict-margin".into(), json!({ "command": exe.to_string_lossy() }));
                    let _ = fs::write(&target, serde_json::to_string_pretty(&doc).unwrap_or_default());
                    println!("updated: {}", target.display());
                }
            }
        }
    }
    println!("skill_md: {}", skill_path.display());
    println!("self_check: {}", if ping_ok { "READY" } else { "FAILED" });
    println!("{}", serde_json::to_string_pretty(&snippet).unwrap_or_default());
    Ok(())
}

fn main() -> io::Result<()> {
    let cli: Vec<String> = std::env::args().skip(1).collect();
    if cli.first().is_some_and(|a| a == "init") { return run_init(&cli[1..]); }
    let (stdin, stdout) = (io::stdin(), io::stdout());
    let mut out = io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let raw = line?;
        if let Ok(req) = serde_json::from_str::<Value>(raw.trim()) {
            if let Some(resp) = dispatch(&req) { writeln!(out, "{}", serde_json::to_string(&resp).unwrap_or_default())?; out.flush()?; }
        }
    }
    Ok(())
}
