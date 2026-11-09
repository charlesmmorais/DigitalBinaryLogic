//! Rough speed check: `cargo run --release -p dbl-core --example throughput`.
//!
//! Builds 32 rings of 1001 NAND inverters (32 032 gates, all inside feedback
//! loops, the worst case for ordering) and times the simulation steps.
#![allow(clippy::expect_used)]

use std::time::Instant;

use dbl_core::sim::Simulator;
use dbl_core::{
    ChipDescription, ChipLibrary, ChipType, Colour, NameDisplayLocation, PinAddress, SubChipDescription, Vec2,
    WireConnectionType, WireDescription,
};

fn wire(from: (i32, i32), to: (i32, i32)) -> WireDescription {
    WireDescription {
        source_pin_address: PinAddress::new(from.0, from.1),
        target_pin_address: PinAddress::new(to.0, to.1),
        connection_type: WireConnectionType::ToPins,
        connected_wire_index: -1,
        connected_wire_segment_index: -1,
        points: Vec::new(),
    }
}

fn sub(name: &str, id: i32) -> SubChipDescription {
    SubChipDescription {
        name: name.into(),
        id,
        label: String::new(),
        position: Vec2::default(),
        rotation: 0,
        output_pin_colour_info: Vec::new(),
        internal_data: None,
    }
}

fn chip(name: &str) -> ChipDescription {
    ChipDescription {
        dbl_version: String::new(),
        name: name.into(),
        name_location: NameDisplayLocation::Centre,
        chip_type: ChipType::Custom,
        size: Vec2::new(1.0, 1.0),
        colour: Colour::rgb(0.5, 0.5, 0.5),
        input_pins: Vec::new(),
        output_pins: Vec::new(),
        sub_chips: Vec::new(),
        wires: Vec::new(),
        displays: Vec::new(),
    }
}

fn main() {
    let mut lib = ChipLibrary::with_builtins();
    let n = 1001;
    let mut ring = chip("RING");
    for i in 0..n {
        ring.sub_chips.push(sub("NAND", i));
        let prev = (i + n - 1) % n;
        ring.wires.push(wire((prev, 2), (i, 0)));
        ring.wires.push(wire((prev, 2), (i, 1)));
    }
    lib.insert(ring);
    let mut top = chip("TOP");
    for r in 0..32 {
        top.sub_chips.push(sub("RING", 10_000 + r));
    }

    let t = Instant::now();
    let mut sim = Simulator::build(&top, &lib, 1).expect("builds");
    let build = t.elapsed();
    let stats = sim.stats();

    let steps = 2000;
    let t = Instant::now();
    for _ in 0..steps {
        sim.step();
    }
    let run = t.elapsed();
    let per_step = run.as_secs_f64() / f64::from(steps);
    println!(
        "{} NANDs, {} nets, {} in loops; compile {:.1} ms",
        stats.nands,
        stats.nets,
        stats.in_loops,
        build.as_secs_f64() * 1e3
    );
    println!(
        "{:.1} µs/step, {:.0} steps/s, {:.0} M gate evaluations/s",
        per_step * 1e6,
        1.0 / per_step,
        stats.nands as f64 / per_step / 1e6
    );
}
