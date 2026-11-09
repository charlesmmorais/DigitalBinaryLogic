//! How fast the B8 computer runs: `cargo run --release -p dbl-core --example b8_speed`.
//!
//! Loads the example library, runs B8_SYS with random memory, and reports the
//! netlist size, the simulation speed and how many steps each clock edge
//! needs to settle (the smallest usable `clock` setting in the app).
#![allow(clippy::expect_used, clippy::panic)]

use std::time::Instant;

use dbl_core::bits::PinState;
use dbl_core::netlist::compile;
use dbl_core::sim::Simulator;
use dbl_core::{ChipLibrary, PinAddress};

fn main() {
    let mut lib = ChipLibrary::with_builtins();
    for f in ["gates", "wide", "arithmetic", "storage", "b8"] {
        let path = format!("{}/../../examples/{f}.dbl", env!("CARGO_MANIFEST_DIR"));
        let src = std::fs::read_to_string(&path).expect("example file");
        for c in compile(&src, &lib).unwrap_or_else(|e| panic!("{f}: {e:?}")) {
            lib.insert(c);
        }
    }
    let chip = lib.get("B8_SYS").expect("B8_SYS").clone();
    let t = Instant::now();
    let mut sim = Simulator::build(&chip, &lib, 7).expect("sim");
    let compile_ms = t.elapsed().as_secs_f64() * 1e3;
    sim.steps_per_clock_transition = 0;
    let stats = sim.stats();
    let pin = |name: &str| {
        chip.input_pins
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.id)
            .expect("input")
    };
    let (clk, run) = (pin("CLK"), pin("RUN"));

    // Steps for the whole circuit to stop changing after an edge.
    let settle = |sim: &mut Simulator| {
        let mut last = sim.fingerprint();
        for n in 1..=1000 {
            sim.step();
            let now = sim.fingerprint();
            if now == last {
                return n;
            }
            last = now;
        }
        1000
    };
    let mut worst = 0;
    let mut cycle = |sim: &mut Simulator, run_pressed: bool| {
        sim.set_dev_input(run, PinState::bit_state(run_pressed));
        for level in [true, false] {
            sim.set_dev_input(clk, PinState::bit_state(level));
            worst = worst.max(settle(sim));
        }
    };
    cycle(&mut sim, true);
    cycle(&mut sim, false);
    for _ in 0..3000 {
        cycle(&mut sim, false);
    }
    let running = sim
        .pin_state(sim.root(), PinAddress::dev_pin(chip.output_pins[4].id))
        .map(|s| s.is_high());

    // Raw speed with a free-running clock.
    sim.steps_per_clock_transition = worst as u32;
    let steps = 200_000;
    let t = Instant::now();
    for _ in 0..steps {
        sim.step();
    }
    let per_step = t.elapsed().as_secs_f64() / f64::from(steps);
    let cycle_steps = 2 * worst;
    println!(
        "B8_SYS: {} NANDs, {} other built-ins, {} nets, {} gates in loops; compile {compile_ms:.1} ms",
        stats.nands, stats.builtins, stats.nets, stats.in_loops
    );
    println!("worst settle after a clock edge: {worst} steps (still running after 3000 random cycles: {running:?})");
    println!(
        "{:.2} µs/step, {:.0} steps/s; at clock {worst} steps: {:.0} clock cycles/s, {:.0} instructions/s",
        per_step * 1e6,
        1.0 / per_step,
        1.0 / per_step / cycle_steps as f64,
        1.0 / per_step / cycle_steps as f64 / 3.0
    );
}
