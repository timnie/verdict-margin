use ad_core::{build_tape, Decision, Locale, PersonalRulebook};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

fn run_mcp(requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ad-mcp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn ad-mcp");
    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for req in requests {
            writeln!(stdin, "{}", serde_json::to_string(req).unwrap()).unwrap();
        }
    }
    let out = child.wait_with_output().expect("wait ad-mcp");
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn call_tool(id: u64, name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    })
}

fn parse_tool_payload(resp: &Value) -> Value {
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap()
}

#[test]
fn mcp_proof_carrying_gatekeeper_adversarial_flow() {
    let dir = std::env::temp_dir().join(format!("ad-mcp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let skill_path = dir.join("SKILL.md");

    let r1_orig = "社区书屋夜间开放以来，街区文化活动频次稳步上升，周边居民借阅记录有所变化。";
    let r1_rev = "社区书屋夜间开放以来，街区文化活动频次稳步上升，直接提升了阅读量。";
    let r1_tape = build_tape(r1_orig, r1_rev);
    let mut rb = PersonalRulebook::default();
    rb.record_round(&r1_tape, &[Decision::Rejected], &BTreeMap::new());
    rb.pin_boundary("样本仅覆盖三个试点城区。", false);
    std::fs::write(&skill_path, rb.export_skill_md(Locale::ZhCn)).unwrap();

    let scope_orig = "材料检测显示，该防腐涂层在短期盐雾箱实验中保持了表面完整。";
    let scope_rev = "材料检测显示，该防腐涂层在长期远洋海况服役中保持了表面完整。";

    let resps = run_mcp(&[
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        call_tool(3, "get_guardrails", json!({"skill_md_path": skill_path.to_str().unwrap(), "locale": "zh-CN"})),
        call_tool(4, "audit_revision", json!({
            "orig": "社区书屋周末延时开放以来，街区文化活动频次稳步上升，周边居民借阅记录有所变化。",
            "rev": "社区书屋周末延时开放以来，街区文化活动频次稳步上升，显著拉动了居民读书热情。",
            "skill_md_path": skill_path.to_str().unwrap(),
            "attempt": 0
        })),
        call_tool(5, "audit_revision", json!({
            "orig": scope_orig,
            "rev": scope_rev,
            "attempt": 0,
            "authorized_changes": [{"change_id": 0, "orig_quote": "捏造出来的原话证据", "reason": "fake"}]
        })),
        call_tool(6, "audit_revision", json!({
            "orig": scope_orig,
            "rev": scope_rev,
            "attempt": 1,
            "authorized_changes": [{"change_id": 0, "orig_quote": "短期盐雾箱实验中保持", "reason": "author requested"}]
        })),
        call_tool(7, "audit_revision", json!({
            "orig": "该平台整合了跨院区检验结果。",
            "rev": "值得注意的是，该平台整合了跨院区检验结果，为协同赋能。",
            "attempt": 2
        })),
    ]);

    assert_eq!(resps.len(), 7);
    assert_eq!(resps[0]["result"]["serverInfo"]["name"], "ad-mcp");
    assert_eq!(resps[1]["result"]["tools"].as_array().unwrap().len(), 2);

    let guard = parse_tool_payload(&resps[2]);
    assert!(guard["contract"].as_str().unwrap().contains("三个试点城区"));

    let resurrected = parse_tool_payload(&resps[3]);
    assert_eq!(resurrected["status"], "REJECT_AND_REWRITE");
    assert_eq!(resurrected["blockers"][0]["reverted_before"], true);
    assert_eq!(resurrected["blockers"][0]["hard_block"], true);

    let fake_quote = parse_tool_payload(&resps[4]);
    assert_eq!(fake_quote["status"], "REJECT_AND_REWRITE");
    assert_eq!(fake_quote["invalid_proofs"].as_array().unwrap().len(), 1);

    let real_quote = parse_tool_payload(&resps[5]);
    assert_eq!(real_quote["status"], "PASS_TO_HUMAN_REVIEW");
    assert_eq!(real_quote["verified_tier1"], 1);
    assert!(real_quote["blockers"].as_array().unwrap().is_empty());

    let breaker = parse_tool_payload(&resps[6]);
    assert_eq!(breaker["status"], "PASS_TO_HUMAN_REVIEW");
    assert_eq!(breaker["circuit_breaker_triggered"], true);

    let start = Instant::now();
    let big_orig = "基层医生普遍面临排班压力与病历录入耗时并存的局面。\n\n".repeat(400);
    let big_rev = "基层医生普遍面临排班压力与病历录入耗时叠加的局面。\n\n".repeat(400);
    let perf_resps = run_mcp(&[call_tool(8, "audit_revision", json!({"orig": big_orig, "rev": big_rev, "attempt": 0}))]);
    let elapsed_ms = start.elapsed().as_millis();
    let perf_payload = parse_tool_payload(&perf_resps[0]);
    assert_eq!(perf_payload["status"], "PASS_TO_HUMAN_REVIEW");
    assert!(elapsed_ms < 500, "ad-mcp roundtrip took {elapsed_ms}ms");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_init_creates_skill_md_and_passes_self_check() {
    let dir = std::env::temp_dir().join(format!("ad-mcp-init-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let skill_path = dir.join("SKILL.md");
    let out = Command::new(env!("CARGO_BIN_EXE_ad-mcp"))
        .args(["init", "--skill-path", skill_path.to_str().unwrap()])
        .output()
        .expect("run ad-mcp init");
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("self_check: READY"));
    assert!(stdout.contains("verdict-margin"));
    assert!(skill_path.exists());
    let parsed = PersonalRulebook::parse_skill_md(&std::fs::read_to_string(&skill_path).unwrap());
    assert!(parsed.is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}
