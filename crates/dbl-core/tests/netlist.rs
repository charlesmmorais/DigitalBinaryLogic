//! The `.dbl` text format: compiling, simulating and exporting.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use dbl_core::analysis::{evaluate, format_table, truth_table};
use dbl_core::netlist::{compile, to_text};
use dbl_core::sim::Simulator;
use dbl_core::verify::verify;
use dbl_core::{ChipLibrary, ChipType};

const GATES: &str = r#"
chip NOT
  in  IN
  out OUT
  OUT = NAND(IN, IN)
end

chip AND
  in  A, B
  out OUT
  OUT = NOT(NAND(A, B))
end

chip OR
  in  A, B
  out OUT
  OUT = NAND(NOT(A), NOT(B))
end

chip XOR
  in  A, B
  out OUT
  n = NAND(A, B)
  OUT = NAND(NAND(A, n), NAND(B, n))
end

chip FULL_ADD
  in  A, B, CIN
  out S, COUT
  p = XOR(A, B)
  S = XOR(p, CIN)
  COUT = OR(AND(A, B), AND(p, CIN))
end

chip ADD4
  in  X:4, Y:4, CIN
  out S:4, COUT
  x = 4-1BIT(X)
  y = 4-1BIT(Y)
  a0 = FULL_ADD(x."OUT 0", y."OUT 0", CIN)
  a1 = FULL_ADD(x."OUT 1", y."OUT 1", a0.COUT)
  a2 = FULL_ADD(x."OUT 2", y."OUT 2", a1.COUT)
  a3 = FULL_ADD(x."OUT 3", y."OUT 3", a2.COUT)
  S = 1-4BIT(a3.S, a2.S, a1.S, a0.S)
  COUT = a3.COUT
end
"#;

fn library_with(src: &str) -> ChipLibrary {
    let mut lib = ChipLibrary::with_builtins();
    for c in compile(src, &lib).unwrap_or_else(|e| panic!("{e:?}")) {
        lib.insert(c);
    }
    lib
}

fn errors(src: &str) -> Vec<String> {
    match compile(src, &library_with(GATES)) {
        Ok(_) => Vec::new(),
        Err(e) => e.iter().map(ToString::to_string).collect(),
    }
}

#[test]
fn gates_from_nand() {
    let lib = library_with(GATES);
    let table = |name: &str| -> Vec<u32> {
        truth_table(lib.get(name).expect("chip"), &lib)
            .expect("table")
            .iter()
            .map(|r| r.outputs[0].value(1))
            .collect()
    };
    assert_eq!(table("NOT"), [1, 0]);
    assert_eq!(table("AND"), [0, 0, 0, 1]);
    assert_eq!(table("OR"), [0, 1, 1, 1]);
    assert_eq!(table("XOR"), [0, 1, 1, 0]);
}

#[test]
fn adder_verifies_for_every_input() {
    let lib = library_with(GATES);
    let add = lib.get("ADD4").expect("adder");
    let r = verify(add, &lib, "S + 16*COUT == X + Y + CIN", 5).expect("verify");
    assert_eq!(r.combinations, 512);
    assert_eq!(r.failed, 0, "{r:?}");
    let wrong = verify(add, &lib, "S == X + Y", 5).expect("verify");
    assert!(wrong.failed > 0);
    assert_eq!(wrong.failures.len(), 5);
}

#[test]
fn truth_table_text() {
    let lib = library_with(GATES);
    let fa = lib.get("FULL_ADD").expect("chip");
    let text = format_table(fa, &truth_table(fa, &lib).expect("table"));
    assert!(text.lines().count() == 9, "{text}");
    assert!(
        text.lines().last().is_some_and(|l| l.ends_with("1  |  1     1")),
        "{text}"
    );
}

#[test]
fn round_trip_through_text_keeps_behaviour() {
    let lib = library_with(GATES);
    let add = lib.get("ADD4").expect("adder");
    let text = to_text(add, &lib);
    let mut lib2 = lib.clone();
    lib2.remove("ADD4");
    let again = compile(&text, &lib2).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lib2.insert(again[0].clone());
    let r = verify(&again[0], &lib2, "S + 16*COUT == X + Y + CIN", 1).expect("verify");
    assert_eq!(r.failed, 0, "{text}");
}

#[test]
fn constants_take_their_width_from_where_they_go() {
    let src = r#"
chip K
  in  X:8
  out A:8, B:16, C, D:4, E:8
  one = 1
  big = 0xBEEF:16
  A = 0x3C
  B = big
  C = one
  D = 1-4BIT(1, 0, 1, 1)
  E = 3-STATE-8(0b1010_0101, one)
end
"#;
    let lib = library_with(src);
    let chip = lib.get("K").expect("chip");
    let mut sim = Simulator::build(chip, &lib, 1).expect("sim");
    let (out, settled) = evaluate(&mut sim, chip, &[0]);
    assert!(settled);
    let v: Vec<u32> = out.iter().zip([8, 16, 1, 4, 8]).map(|(s, w)| s.value(w)).collect();
    assert_eq!(v, [0x3C, 0xBEEF, 1, 0b1011, 0xA5]);
    // Constants export back as literals.
    let text = to_text(chip, &lib);
    assert!(text.contains("A = 0x3C"), "{text}");
    assert!(text.contains("B = 0xBEEF"), "{text}");
    assert!(
        text.contains("1-4BIT(1, 0, 1, 1)") || text.contains("D = 0xB"),
        "{text}"
    );
    let mut lib2 = ChipLibrary::with_builtins();
    let again = compile(&text, &lib2).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    lib2.insert(again[0].clone());
    let mut sim = Simulator::build(&again[0], &lib2, 1).expect("sim");
    let (out2, _) = evaluate(&mut sim, &again[0], &[0]);
    assert_eq!(out, out2);
}

#[test]
fn constants_are_built_once() {
    let lib = library_with("chip K\n out A:8, B:8\n A = 0x55\n B = 0x55\nend\n");
    let chip = lib.get("K").expect("chip");
    // One NAND for 1, one for 0, one merge.
    assert_eq!(chip.sub_chips.len(), 3, "{:?}", chip.sub_chips);
}

#[test]
fn feedback_latch_from_text() {
    // Active-low SR latch.
    let lib = library_with("chip SR\n in S, R\n out Q\n q = NAND(S, nq)\n nq = NAND(R, q)\n Q = q\nend\n");
    let chip = lib.get("SR").expect("latch");
    let mut sim = Simulator::build(chip, &lib, 3).expect("sim");
    assert_eq!(evaluate(&mut sim, chip, &[0, 1]).0[0].value(1), 1, "set");
    assert_eq!(evaluate(&mut sim, chip, &[1, 1]).0[0].value(1), 1, "holds");
    assert_eq!(evaluate(&mut sim, chip, &[1, 0]).0[0].value(1), 0, "reset");
    assert_eq!(evaluate(&mut sim, chip, &[1, 1]).0[0].value(1), 0, "holds");
}

#[test]
fn options_and_named_arguments() {
    let src = r#"
chip DEVICE
  in  ADDR:16, A8:8, EN
  out B:8, W:16, K, P
  B = ROM(ADDR) with data=[5, 0xFF, -1]
  W = ROM16(A8) with data=[0xBEEF]
  k = KEY() with key=q
  K = TRISTATE("IN"=k, ENABLE=EN)
  P = PULSE(EN) with width=3
end
"#;
    let lib = library_with(src);
    let chip = lib.get("DEVICE").expect("chip");
    let rom = chip
        .sub_chips
        .iter()
        .find(|s| s.name == ChipType::Rom64K.name())
        .expect("rom");
    assert_eq!(rom.internal_data.as_deref(), Some(&[5, 255, 255][..]));
    let key = chip.sub_chips.iter().find(|s| s.name == "KEY").expect("key");
    assert_eq!(key.internal_data.as_deref(), Some(&[u32::from('Q')][..]));
    let text = to_text(chip, &lib);
    assert!(text.contains("with data=[0x05, 0xFF, 0xFF]"), "{text}");
    assert!(text.contains("with data=[0xBEEF]"), "{text}");
    assert!(text.contains("with key=Q"), "{text}");
    assert!(text.contains("with width=3"), "{text}");
    let mut sim = Simulator::build(chip, &lib, 1).expect("sim");
    let (out, _) = evaluate(&mut sim, chip, &[1, 0, 0]);
    assert_eq!(out[0].value(8), 0xFF);
    assert_eq!(out[1].value(16), 0xBEEF);
}

#[test]
fn helpful_errors() {
    let cases = [
        ("chip A\n in X\n out Y\n Y = FOO(X)\nend\n", "unknown chip 'FOO'"),
        ("chip A\n in X\n out Y\n Y = NAND(X, Z)\nend\n", "unknown signal 'Z'"),
        ("chip A\n in X:4\n out Y\n Y = NOT(X)\nend\n", "width mismatch"),
        ("chip A\n in X\n out Y, Z\n Y = X\n Z = NOT(Y)\nend\n", "cannot be read"),
        ("chip A\n in X\n out Y\nend\n", "never assigned"),
        ("chip A\n in X\n out Y\n Y = NAND(X, X, X)\nend\n", "takes 2 input(s)"),
        (
            "chip A\n in X:16\n out Y\n r = 16-8BIT(X)\n Y = r\nend\n",
            "several outputs",
        ),
        ("chip A\n in X\n out Y\n Y = NOT(X)\n", "has no 'end'"),
        ("chip NAND\n in X\n out Y\n Y = X\nend\n", "built-in"),
        ("chip A\n in X\n out Y\n Y = A(X)\nend\n", "cannot contain itself"),
        (
            "chip A\n in X:3\n out Y\n Y = X\nend\n",
            "width must be 1, 4, 8, 12 or 16",
        ),
        ("chip A\n out Y:4\n Y = 16\nend\n", "does not fit in 4 bit"),
        ("chip A\n out Y:8\n wire 300 -> Y\nend\n", "does not fit in 8"),
    ];
    for (src, expected) in cases {
        let e = errors(src);
        assert!(e.iter().any(|m| m.contains(expected)), "expected '{expected}' in {e:?}");
    }
    let e = errors("chip A\n in X\n out Y\n Y = NOT(X)\n W = FOO()\nend\n");
    assert!(e.iter().any(|m| m.starts_with("line 5:")), "{e:?}");
}

#[test]
fn named_literal_needs_a_width_only_when_it_cannot_be_inferred() {
    // `k` is used in 4-bit inputs, so it is 4 bits there.
    let lib = library_with("chip A\n out Y:8\n k = 5\n Y = 4-8BIT(k, k)\nend\n");
    let chip = lib.get("A").expect("chip");
    let mut sim = Simulator::build(chip, &lib, 1).expect("sim");
    assert_eq!(evaluate(&mut sim, chip, &[]).0[0].value(8), 0x55);
}

#[test]
fn displays_are_shown_on_the_chip() {
    let lib = library_with("chip SHOW\n in A\n out O\n LED(A)\n O = A\nend\n");
    let chip = lib.get("SHOW").expect("chip");
    assert_eq!(chip.displays.len(), 1);
    let led = chip
        .sub_chips
        .iter()
        .find(|s| s.name == ChipType::DisplayLed.name())
        .expect("led");
    assert_eq!(chip.displays[0].sub_chip_id, led.id);
}

#[test]
fn buttons_in_text_show_on_the_chip() {
    let lib = library_with("chip PANEL\n out GO\n go = BUTTON()\n GO = go\nend\n");
    let chip = lib.get("PANEL").expect("chip");
    let button = chip.sub_chips.iter().find(|s| s.name == "BUTTON").expect("button");
    assert_eq!(button.label, "go");
    assert!(chip.displays.iter().any(|d| d.sub_chip_id == button.id));
}

#[test]
fn recompiling_a_chip_keeps_its_pin_ids() {
    // A user chip wired to GATE's outputs must survive GATE gaining an input.
    let mut lib =
        library_with("chip GATE\n in A, B\n out N, A2\n N = NAND(A, B)\n A2 = NAND(NAND(A, B), NAND(A, B))\nend\n");
    for c in compile(
        "chip USER\n in A, B\n out LO, HI\n g = GATE(A, B)\n LO = g.N\n HI = g.A2\nend\n",
        &lib,
    )
    .expect("user")
    {
        lib.insert(c);
    }
    let before = lib.get("GATE").expect("gate").clone();
    // New version: an extra input first, outputs listed in the other order.
    let v2 = "chip GATE\n in EN, A, B\n out A2, N\n N = NAND(A, B)\n A2 = NAND(NAND(A, B), NAND(A, B))\nend\n";
    for c in compile(v2, &lib).expect("gate v2") {
        lib.insert(c);
    }
    let after = lib.get("GATE").expect("gate");
    for p in before.input_pins.iter().chain(&before.output_pins) {
        assert_eq!(after.pin_by_name(&p.name).map(|q| q.id), Some(p.id), "{}", p.name);
    }
    let user = lib.get("USER").expect("user");
    for r in truth_table(user, &lib).expect("table") {
        let (a, b) = (r.inputs[0], r.inputs[1]);
        assert_eq!(r.outputs[0].value(1), u32::from(a & b == 0));
        assert_eq!(r.outputs[1].value(1), a & b);
    }
}

#[test]
fn twelve_bit_pins_and_constants() {
    let src = "chip PAGE\n in PC:12\n out ADDR:16, K:12\n ADDR = 12-16BIT(0, PC)\n K = 0xABC\nend\n";
    let lib = library_with(src);
    let chip = lib.get("PAGE").expect("chip");
    let mut sim = Simulator::build(chip, &lib, 1).expect("sim");
    let (out, _) = evaluate(&mut sim, chip, &[0xFED]);
    assert_eq!(out[0].value(16), 0x0FED);
    assert_eq!(out[1].value(12), 0xABC);
    let text = to_text(chip, &lib);
    assert!(text.contains("in  PC:12"), "{text}");
    assert!(text.contains("K = 0xABC"), "{text}");
    assert!(
        errors("chip A\n in X:12\n out Y:8\n Y = X\nend\n")
            .iter()
            .any(|m| m.contains("width mismatch"))
    );
}
