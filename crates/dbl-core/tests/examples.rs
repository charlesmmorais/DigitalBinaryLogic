//! The example library in `examples/`: every file compiles in order, and the
//! clocked chips behave.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use dbl_core::analysis::evaluate;
use dbl_core::netlist::compile;
use dbl_core::sim::Simulator;
use dbl_core::{ChipDescription, ChipLibrary};

/// Example files, in dependency order.
pub const FILES: [&str; 5] = ["gates", "wide", "arithmetic", "storage", "b8"];

fn library() -> ChipLibrary {
    let mut lib = ChipLibrary::with_builtins();
    for f in FILES {
        let path = format!("{}/../../examples/{f}.dbl", env!("CARGO_MANIFEST_DIR"));
        let src = std::fs::read_to_string(&path).expect("example file");
        for c in compile(&src, &lib).unwrap_or_else(|e| panic!("{f}: {e:?}")) {
            lib.insert(c);
        }
    }
    lib
}

/// Drives a clocked chip: inputs by position, the clock at `clk`.
struct Bench {
    sim: Simulator,
    chip: ChipDescription,
    inputs: Vec<u32>,
    clk: usize,
}

impl Bench {
    fn new(lib: &ChipLibrary, name: &str) -> Bench {
        let chip = lib.get(name).expect("chip").clone();
        let clk = chip.input_pins.iter().position(|p| p.name == "CLK").expect("CLK input");
        let mut sim = Simulator::build(&chip, lib, 9).expect("sim");
        sim.steps_per_clock_transition = 0;
        let inputs = vec![0; chip.input_pins.len()];
        Bench { sim, chip, inputs, clk }
    }

    fn set(&mut self, i: usize, v: u32) -> &mut Bench {
        self.inputs[i] = v;
        self
    }

    /// One clock cycle: inputs applied with CLK low, then CLK high, then low.
    /// Returns the first output.
    fn cycle(&mut self) -> u32 {
        let mut out = 0;
        for c in [0, 1, 0] {
            self.inputs[self.clk] = c;
            let (o, settled) = evaluate(&mut self.sim, &self.chip, &self.inputs);
            assert!(settled, "{} did not settle", self.chip.name);
            let w = self.chip.output_pins[0].bit_count.get();
            out = o[0].value(w);
        }
        out
    }

    fn peek(&mut self) -> u32 {
        let (o, _) = evaluate(&mut self.sim, &self.chip, &self.inputs);
        o[0].value(self.chip.output_pins[0].bit_count.get())
    }
}

#[test]
fn every_example_compiles() {
    let lib = library();
    for name in ["XOR", "MUX16", "ADD16", "SUB8", "REG16", "COUNTER16"] {
        assert!(lib.get(name).is_some(), "{name}");
    }
}

#[test]
fn flip_flop_takes_its_input_on_the_rising_edge() {
    let lib = library();
    let mut b = Bench::new(&lib, "DFF");
    assert_eq!(b.set(0, 1).cycle(), 1);
    // D changes while CLK is low: Q holds until the next rising edge.
    b.set(0, 0);
    assert_eq!(b.peek(), 1);
    assert_eq!(b.cycle(), 0);
    assert_eq!(b.cycle(), 0);
}

#[test]
fn register_loads_holds_and_resets() {
    let lib = library();
    let mut b = Bench::new(&lib, "REG8"); // D, LOAD, RESET, CLK
    assert_eq!(b.set(1, 0).set(2, 1).cycle(), 0, "reset");
    assert_eq!(b.set(2, 0).set(0, 0xA5).set(1, 1).cycle(), 0xA5, "load");
    assert_eq!(b.set(0, 0x3C).set(1, 0).cycle(), 0xA5, "hold");
    assert_eq!(b.set(1, 1).cycle(), 0x3C, "load again");
    assert_eq!(b.set(1, 0).set(2, 1).cycle(), 0, "reset");
}

#[test]
fn counter_counts_loads_and_wraps() {
    let lib = library();
    let mut b = Bench::new(&lib, "COUNTER16"); // D, LOAD, INC, RESET, CLK
    assert_eq!(b.set(3, 1).cycle(), 0);
    b.set(3, 0).set(2, 1);
    for i in 1..=5 {
        assert_eq!(b.cycle(), i);
    }
    assert_eq!(b.set(0, 0xFFFE).set(1, 1).cycle(), 0xFFFE, "load");
    b.set(1, 0);
    assert_eq!(b.cycle(), 0xFFFF);
    assert_eq!(b.cycle(), 0, "wraps");
    assert_eq!(b.set(2, 0).cycle(), 0, "holds");
}

#[test]
fn twelve_bit_counter_counts_loads_and_wraps() {
    let lib = library();
    let mut b = Bench::new(&lib, "COUNTER12"); // D, LOAD, INC, RESET, CLK
    assert_eq!(b.set(3, 1).cycle(), 0);
    b.set(3, 0).set(2, 1);
    for i in 1..=3 {
        assert_eq!(b.cycle(), i);
    }
    assert_eq!(b.set(0, 0xFFF).set(1, 1).cycle(), 0xFFF, "load");
    b.set(1, 0);
    assert_eq!(b.cycle(), 0, "wraps at 4096");
    assert_eq!(b.cycle(), 1);
}

#[test]
fn twelve_bit_register_and_mux() {
    let lib = library();
    let mut b = Bench::new(&lib, "REG12"); // D, LOAD, RESET, CLK
    assert_eq!(b.set(2, 1).cycle(), 0);
    assert_eq!(b.set(2, 0).set(0, 0xA5C).set(1, 1).cycle(), 0xA5C);
    assert_eq!(b.set(0, 0x123).set(1, 0).cycle(), 0xA5C, "holds");
    let mux = lib.get("MUX12").expect("MUX12");
    let mut sim = Simulator::build(mux, &lib, 1).expect("sim");
    for (sel, a, bb) in [
        (0, 0xFFF, 0x000),
        (1, 0xFFF, 0x123),
        (0, 0x800, 0x7FF),
        (1, 0x001, 0xABC),
    ] {
        let (o, _) = evaluate(&mut sim, mux, &[sel, a, bb]);
        assert_eq!(o[0].value(12), if sel == 1 { bb } else { a });
    }
}
