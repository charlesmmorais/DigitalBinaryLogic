//! The B8 computer through the MCP tools, as a model would test it:
//! verify_circuit on its combinational parts, then test_circuit on the whole
//! system with a program keyed in on the front panel.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use dbl_mcp::Workspace;
use flymcprust::spec::CallToolResult;
use flymcprust::testing::TestClient;
use serde_json::{Value, json};

const LIBRARY: &str = concat!(
    include_str!("../../../examples/gates.dbl"),
    include_str!("../../../examples/wide.dbl"),
    include_str!("../../../examples/arithmetic.dbl"),
    include_str!("../../../examples/storage.dbl"),
    include_str!("../../../examples/b8.dbl"),
);

fn client() -> TestClient {
    let dir = std::env::temp_dir().join(format!("dbl-mcp-b8-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    TestClient::new(dbl_mcp::server(Workspace::new(dir, None)).unwrap())
}

async fn call(c: &TestClient, tool: &str, args: Value) -> CallToolResult {
    c.call_tool(tool, args).await.unwrap()
}

fn structured(r: &CallToolResult) -> &Value {
    r.structured_content.as_ref().expect("structured content")
}

#[tokio::test]
async fn control_unit_verifies() {
    let c = client();
    let r = call(
        &c,
        "verify_circuit",
        json!({ "source": LIBRARY, "chip": "CONTROL", "rule":
            "LOADA == ((OP >= 1) & (OP != 2) & (OP <= 9)) | (OP == 14); \
             IMM == (OP == 8) | (OP == 9); SW == (OP == 14); STORE == (OP == 2); \
             JUMP == (OP == 10) | ((OP == 11) & Z) | ((OP == 12) & C); OUT == (OP == 13); HLT == (OP == 15)" }),
    )
    .await;
    let s = structured(&r);
    assert_eq!(s["passed"], 64, "{s}");
    let r = call(
        &c,
        "verify_circuit",
        json!({ "source": LIBRARY, "chip": "DEC4", "rule": "Y == 1 << X" }),
    )
    .await;
    assert_eq!(structured(&r)["passed"], 16);
}

#[tokio::test]
async fn one_shot_gives_one_cycle_per_press() {
    let c = client();
    // Latches power up at random: start with the button released.
    let cases = json!([
        { "inputs": { "B": 0 }, "repeat": 2, "expect": { "P": 0 } },
        { "inputs": { "B": 1 }, "expect": { "P": 1 } },
        { "inputs": { "B": 1 }, "expect": { "P": 0 } },
        { "inputs": { "B": 1 }, "repeat": 5, "expect": { "P": 0 } },
        { "inputs": { "B": 0 }, "expect": { "P": 0 } },
        { "inputs": { "B": 1 }, "expect": { "P": 1 } }
    ]);
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": LIBRARY, "chip": "ONESHOT", "clock": "CLK", "cases": cases }),
    )
    .await;
    assert_eq!(structured(&r)["passed"], 6, "{}", structured(&r));
}

/// Cases that key `program` in from address 0 and run it.
fn panel_session(program: &[u8], run_cycles: u32, expect: Value) -> Vec<Value> {
    let mut cases = vec![
        json!({ "inputs": { "RESET": 1 } }),
        json!({ "inputs": { "RESET": 0 } }),
        json!({ "inputs": { "ADDR_SW": 0, "EXAMINE": 1 } }),
        json!({ "inputs": { "EXAMINE": 0 }, "expect": { "PC": 0 } }),
    ];
    for &b in program {
        cases.push(json!({ "inputs": { "DATA_SW": b, "DEPOSIT": 1 } }));
        cases.push(json!({ "inputs": { "DEPOSIT": 0 } }));
    }
    cases.push(json!({ "inputs": { "EXAMINE": 1 } }));
    cases.push(json!({ "inputs": { "EXAMINE": 0 }, "expect": { "PC": 0, "DATA": program[0] } }));
    cases.push(json!({ "inputs": { "RUN": 1 } }));
    cases.push(json!({ "inputs": { "RUN": 0 }, "repeat": run_cycles, "expect": expect }));
    cases
}

#[tokio::test]
async fn sum_program_runs_from_the_front_panel() {
    let c = client();
    let program = [
        0x80, 0x00, 0x20, 0x40, 0x80, 0x0A, 0x20, 0x41, 0x10, 0x40, 0x30, 0x41, 0x20, 0x40, 0x10, 0x41, 0x90, 0xFF,
        0x20, 0x41, 0xB0, 0x18, 0xA0, 0x08, 0x10, 0x40, 0xD0, 0x00, 0xF0, 0x00,
    ];
    let cases = panel_session(&program, 400, json!({ "OUT": 55, "RUNNING": 0, "PC": 0x1E }));
    let r = call(
        &c,
        "test_circuit",
        json!({ "source": LIBRARY, "chip": "B8_SYS", "clock": "CLK", "cases": cases }),
    )
    .await;
    let s = structured(&r);
    assert_eq!(s["failed"], 0, "{s}");
}
