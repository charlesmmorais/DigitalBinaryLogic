//! The MCP server through FlyMCPRust's in-process test client.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use dbl_mcp::{GATES, Workspace};
use flymcprust::spec::{CallToolResult, ContentBlock};
use flymcprust::testing::TestClient;
use serde_json::{Value, json};

/// Every example chip up to the registers, in dependency order.
const LIBRARY: &str = concat!(
    include_str!("../../../examples/gates.dbl"),
    include_str!("../../../examples/wide.dbl"),
    include_str!("../../../examples/arithmetic.dbl"),
    include_str!("../../../examples/storage.dbl"),
);

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dbl-mcp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn client(tag: &str) -> (TestClient, PathBuf) {
    let dir = temp_dir(tag);
    let ws = Workspace::new(dir.clone(), None);
    (TestClient::new(dbl_mcp::server(ws).unwrap()), dir)
}

fn text(r: &CallToolResult) -> &str {
    match r.content.first() {
        Some(ContentBlock::TextContent(t)) => &t.text,
        other => panic!("expected text, got {other:?}"),
    }
}

fn structured(r: &CallToolResult) -> &Value {
    r.structured_content.as_ref().expect("structured content")
}

async fn call(c: &TestClient, tool: &str, args: Value) -> CallToolResult {
    c.call_tool(tool, args).await.unwrap()
}

const AND: &str = "chip AND2\n  in A, B\n  out OUT\n  n = NAND(A, B)\n  OUT = NAND(n, n)\nend\n";

#[tokio::test]
async fn advertises_tools_resources_and_prompt() {
    let (c, _) = client("list");
    let tools = c.list_tools().await.unwrap().tools;
    let mut names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "check_circuit",
            "create_project",
            "delete_chip",
            "get_chip",
            "list_chips",
            "list_projects",
            "save_circuit",
            "test_circuit",
            "truth_table",
            "verify_circuit"
        ]
    );
    assert!(
        tools
            .iter()
            .all(|t| t.description.as_deref().is_some_and(|d| !d.is_empty()))
    );
    let resources = c.list_resources().await.unwrap().resources;
    for uri in [
        "dbl://docs/format",
        "dbl://examples/gates",
        "dbl://examples/wide",
        "dbl://examples/arithmetic",
        "dbl://examples/storage",
        "dbl://examples/b8",
        "dbl://docs/b8",
    ] {
        assert!(resources.iter().any(|r| r.uri == uri), "{uri}");
    }
    let prompts = c.list_prompts().await.unwrap().prompts;
    assert!(prompts.iter().any(|p| p.name == "design_chip"));
}

#[tokio::test]
async fn format_reference_is_readable() {
    let (c, _) = client("res");
    let r = c.read_resource("dbl://docs/format").await.unwrap();
    let body = serde_json::to_string(&r).unwrap();
    assert!(body.contains("The `.dbl` circuit format"));
}

#[tokio::test]
async fn lists_builtin_chips() {
    let (c, _) = client("chips");
    let r = call(&c, "list_chips", json!({})).await;
    let chips = structured(&r)["chips"].as_array().unwrap();
    let nand = chips.iter().find(|c| c["name"] == "NAND").unwrap();
    assert_eq!(nand["signature"], "NAND(A, B) -> OUT");
    let ram = chips.iter().find(|c| c["name"] == "RAM-64K").unwrap();
    assert_eq!(
        ram["signature"],
        "RAM-64K(ADDRESS:16, DATA:8, WRITE, RESET, CLOCK) -> OUT:8"
    );
    assert!(chips.iter().all(|c| c["kind"] == "builtin"));
}

#[tokio::test]
async fn check_reports_errors_with_lines() {
    let (c, _) = client("check");
    let ok = call(&c, "check_circuit", json!({ "source": AND })).await;
    assert_eq!(structured(&ok)["ok"], true);
    assert_eq!(structured(&ok)["chips"][0]["signature"], "AND2(A, B) -> OUT");

    let bad = call(
        &c,
        "check_circuit",
        json!({ "source": "chip X\n in A\n out Y\n Y = NAND(A, Q)\nend\n" }),
    )
    .await;
    let s = structured(&bad);
    assert_eq!(s["ok"], false);
    assert_eq!(s["errors"][0]["line"], 4);
    assert!(
        s["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("unknown signal 'Q'")
    );
}

#[tokio::test]
async fn truth_table_of_a_source() {
    let (c, _) = client("table");
    let r = call(&c, "truth_table", json!({ "source": AND })).await;
    assert_eq!(r.is_error, None, "{}", text(&r));
    let t = text(&r);
    assert!(t.starts_with("AND2(A, B) -> OUT"));
    // 4 rows plus header and signature.
    assert_eq!(t.lines().count(), 6, "{t}");

    let r = call(&c, "truth_table", json!({ "source": LIBRARY, "chip": "ADD8" })).await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).contains("verify_circuit"), "{}", text(&r));
}

#[tokio::test]
async fn test_circuit_checks_a_full_adder() {
    let (c, _) = client("test");
    let mut cases = Vec::new();
    for a in 0..=1 {
        for b in 0..=1 {
            for cin in 0..=1 {
                let sum = a + b + cin;
                cases.push(
                    json!({ "inputs": { "A": a, "B": b, "CIN": cin }, "expect": { "S": sum % 2, "COUT": sum / 2 } }),
                );
            }
        }
    }
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": LIBRARY, "chip": "FULL_ADD", "cases": cases }),
    )
    .await;
    assert_eq!(r.is_error, None, "{}", text(&r));
    let s = structured(&r);
    assert_eq!(s["passed"], 8, "{s}");
    assert_eq!(s["failed"], 0);

    // A wrong expectation is reported, with hex for bytes.
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": LIBRARY, "chip": "ADD8",
                "cases": [ { "inputs": { "X": 200, "Y": 100 }, "expect": { "S": 0x2D } } ] }),
    )
    .await;
    let s = structured(&r);
    assert_eq!(s["failed"], 1);
    assert!(
        s["results"][0]["mismatches"][0]
            .as_str()
            .unwrap()
            .contains("expected 0x2D (45), got 0x2C (44)"),
        "{s}"
    );
    // Values must fit their pins.
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": AND, "cases": [ { "inputs": { "A": 2 } } ] }),
    )
    .await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).contains("from 0 to 1"), "{}", text(&r));
}

#[tokio::test]
async fn sequential_test_carries_state() {
    let (c, _) = client("seq");
    let latch = "chip SR\n in S, R\n out Q\n q = NAND(S, nq)\n nq = NAND(R, q)\n Q = q\nend\n";
    let cases = json!([
        { "inputs": { "S": 0, "R": 1 }, "expect": { "Q": 1 } },
        { "inputs": { "S": 1 }, "expect": { "Q": 1 } },
        { "inputs": { "R": 0 }, "expect": { "Q": 0 } },
        { "inputs": { "R": 1 }, "expect": { "Q": 0 } }
    ]);
    let r = call(&c, "test_circuit", json!({ "source": latch, "cases": cases })).await;
    assert_eq!(structured(&r)["passed"], 4, "{}", structured(&r));
}

#[tokio::test]
async fn save_use_export_and_delete() {
    let (c, dir) = client("save");
    let r = call(&c, "create_project", json!({ "name": "Lab" })).await;
    assert_eq!(r.is_error, None, "{}", text(&r));
    let r = call(&c, "create_project", json!({ "name": "Lab" })).await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).contains("already exists"));

    let r = call(
        &c,
        "save_circuit",
        json!({ "source": GATES, "file": "gates", "project": "Lab" }),
    )
    .await;
    assert_eq!(r.is_error, None, "{}", text(&r));
    assert_eq!(structured(&r)["saved"][0], "NOT");
    assert_eq!(structured(&r)["project"], "Lab");
    assert!(dir.join("Lab/Circuits/gates.dbl").is_file());
    assert!(dir.join("Lab/Chips/XOR.json").is_file());

    // The saved chips can be used by later circuits.
    let uses = "chip XNOR2\n in A, B\n out Y\n Y = NOT(XOR(A, B))\nend\n";
    let r = call(
        &c,
        "verify_circuit",
        json!({ "source": uses, "project": "Lab", "rule": "Y == !(A ^ B)" }),
    )
    .await;
    assert_eq!(r.is_error, None, "{}", text(&r));
    assert_eq!(structured(&r)["passed"], 4);

    let r = call(&c, "get_chip", json!({ "name": "xor", "project": "Lab" })).await;
    assert!(text(&r).contains("n = NAND(A, B)"), "{}", text(&r));
    let r = call(&c, "get_chip", json!({ "name": "ram", "project": "Lab" })).await;
    assert!(text(&r).starts_with("built-in chip: RAM-64K("), "{}", text(&r));

    let r = call(&c, "list_chips", json!({ "project": "Lab" })).await;
    assert!(
        structured(&r)["chips"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "XOR" && c["kind"] == "custom")
    );

    let r = call(&c, "delete_chip", json!({ "name": "XNOR", "project": "Lab" })).await;
    assert_eq!(r.is_error, None, "{}", text(&r));
    assert!(!dir.join("Lab/Chips/XNOR.json").exists());
    let r = call(&c, "delete_chip", json!({ "name": "NAND", "project": "Lab" })).await;
    assert_eq!(r.is_error, Some(true));
}

#[tokio::test]
async fn rejects_paths_and_unknown_projects() {
    let (c, _) = client("paths");
    for project in ["../escape", "a/b", "C:\\x", "missing"] {
        let r = call(&c, "list_chips", json!({ "project": project })).await;
        assert_eq!(r.is_error, Some(true), "{project}");
    }
    let r = call(&c, "save_circuit", json!({ "source": AND })).await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).contains("no project selected"));
    let r = call(&c, "create_project", json!({ "name": "../evil" })).await;
    assert_eq!(r.is_error, Some(true));
}

#[tokio::test]
async fn test_case_schema_is_inline() {
    // Some clients drop `$ref`, so the case schema must be spelled out in place.
    let (c, _) = client("schema");
    let tools = c.list_tools().await.unwrap().tools;
    let t = tools.iter().find(|t| t.name == "test_circuit").unwrap();
    let schema = serde_json::to_value(&t.input_schema).unwrap();
    let items = &schema["properties"]["cases"]["items"];
    assert!(items["properties"]["inputs"].is_object(), "{schema}");
    assert!(items["properties"]["expect"].is_object(), "{schema}");
    assert!(items["properties"]["repeat"].is_object(), "{schema}");
    assert!(schema["properties"]["clock"].is_object(), "{schema}");
    assert!(!schema.to_string().contains("$ref"), "{schema}");
}

#[tokio::test]
async fn test_report_says_what_it_left_out() {
    let (c, _) = client("omitted");
    let cases: Vec<Value> = (0..30)
        .map(|_| json!({ "inputs": { "A": 1, "B": 1 }, "expect": { "OUT": 1 } }))
        .collect();
    let r = call(&c, "test_circuit", json!({ "source": AND, "cases": cases })).await;
    let s = structured(&r);
    assert_eq!(s["passed"], 30);
    assert_eq!(s["results"].as_array().unwrap().len(), 20);
    assert_eq!(s["omitted_passing"], 10);
}

#[tokio::test]
async fn verify_checks_every_combination() {
    let (c, _) = client("verify");
    let r = call(
        &c,
        "verify_circuit",
        json!({ "source": LIBRARY, "chip": "ADD8", "rule": "S + 256*COUT == X + Y + CIN" }),
    )
    .await;
    assert_eq!(r.is_error, None, "{}", text(&r));
    let s = structured(&r);
    assert_eq!(s["combinations"], 131072);
    assert_eq!(s["passed"], 131072);

    // A wrong rule names the failing combination.
    let r = call(
        &c,
        "verify_circuit",
        json!({ "source": AND, "rule": "OUT == A | B; OUT != 2" }),
    )
    .await;
    let s = structured(&r);
    assert_eq!(s["failed"], 2, "{s}");
    assert_eq!(s["shown"], 2, "{s}");
    assert!(
        s["failures"][0]["message"]
            .as_str()
            .unwrap()
            .contains("OUT == A | B is false")
    );

    // Unknown pins are reported with the list of real ones.
    let r = call(&c, "verify_circuit", json!({ "source": AND, "rule": "Q == A" })).await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).contains("unknown pin 'Q'"), "{}", text(&r));
}

#[tokio::test]
async fn clock_option_runs_one_cycle_per_case() {
    let (c, _) = client("clock");
    let cases = json!([
        { "inputs": { "D": 0xA5, "LOAD": 1 }, "expect": { "Q": 0xA5 } },
        { "inputs": { "D": 0x3C, "LOAD": 0 }, "expect": { "Q": 0xA5 } },
        { "inputs": { "LOAD": 1 }, "expect": { "Q": 0x3C } },
        { "inputs": { "RESET": 1 }, "expect": { "Q": 0 } }
    ]);
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": LIBRARY, "chip": "REG8", "clock": "CLK", "cases": cases }),
    )
    .await;
    assert_eq!(r.is_error, None, "{}", text(&r));
    let s = structured(&r);
    assert_eq!(s["passed"], 4, "{s}");

    // `repeat` runs many cycles in one case.
    let cases = json!([
        { "inputs": { "RESET": 1 }, "expect": { "Q": 0 } },
        { "inputs": { "RESET": 0, "INC": 1 }, "repeat": 1000, "expect": { "Q": 1000 } }
    ]);
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": LIBRARY, "chip": "COUNTER16", "clock": "CLK", "cases": cases }),
    )
    .await;
    assert_eq!(structured(&r)["passed"], 2, "{}", structured(&r));

    // The clock is driven by the tool, not by the cases.
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": LIBRARY, "chip": "REG1", "clock": "CLK", "cases": [ { "inputs": { "CLK": 1 } } ] }),
    )
    .await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).contains("is the clock"), "{}", text(&r));

    let r = call(
        &c,
        "test_circuit",
        json!({ "source": LIBRARY, "chip": "REG1", "clock": "TICK", "cases": [ {} ] }),
    )
    .await;
    assert_eq!(r.is_error, Some(true));
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": AND, "cases": [ { "repeat": 3 } ] }),
    )
    .await;
    assert_eq!(r.is_error, Some(true));
    assert!(text(&r).contains("needs `clock`"), "{}", text(&r));
}
