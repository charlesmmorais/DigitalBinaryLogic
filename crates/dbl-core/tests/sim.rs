//! Simulator tests on chips built directly as descriptions.
#![allow(clippy::expect_used)]

use dbl_core::builtins::{TERMINAL_COLS, terminal};
use dbl_core::sim::Simulator;
use dbl_core::{
    BitCount, ChipDescription, ChipLibrary, ChipType, Colour, NameDisplayLocation, PinAddress, PinColour,
    PinDescription, PinState, PinValueDisplayMode, SubChipDescription, Vec2, WireConnectionType, WireDescription,
};

/// A chip under construction.
struct Chip(ChipDescription);

fn pin(name: &str, id: i32, bits: BitCount) -> PinDescription {
    PinDescription {
        name: name.into(),
        id,
        position: Vec2::default(),
        bit_count: bits,
        colour: PinColour::Red,
        value_display_mode: PinValueDisplayMode::Unsigned,
    }
}

impl Chip {
    fn new(name: &str) -> Chip {
        Chip(ChipDescription {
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
        })
    }
    fn input(mut self, name: &str, id: i32, bits: BitCount) -> Chip {
        self.0.input_pins.push(pin(name, id, bits));
        self
    }
    fn output(mut self, name: &str, id: i32, bits: BitCount) -> Chip {
        self.0.output_pins.push(pin(name, id, bits));
        self
    }
    fn sub(self, name: &str, id: i32) -> Chip {
        self.sub_data(name, id, None)
    }
    fn sub_data(mut self, name: &str, id: i32, data: Option<Vec<u32>>) -> Chip {
        self.0.sub_chips.push(SubChipDescription {
            name: name.into(),
            id,
            label: String::new(),
            position: Vec2::default(),
            rotation: 0,
            output_pin_colour_info: Vec::new(),
            internal_data: data,
        });
        self
    }
    /// Wire from `(owner, pin)` to `(owner, pin)`; dev pins use `(id, 0)`.
    fn wire(mut self, from: (i32, i32), to: (i32, i32)) -> Chip {
        self.0.wires.push(WireDescription {
            source_pin_address: PinAddress::new(from.0, from.1),
            target_pin_address: PinAddress::new(to.0, to.1),
            connection_type: WireConnectionType::ToPins,
            connected_wire_index: -1,
            connected_wire_segment_index: -1,
            points: Vec::new(),
        });
        self
    }
}

const A: i32 = 0;
const B: i32 = 1;
const OUT: i32 = 2;
const B1: BitCount = BitCount::B1;

fn run(sim: &mut Simulator, steps: usize) {
    for _ in 0..steps {
        sim.step();
    }
}

fn out(sim: &Simulator, id: i32) -> PinState {
    sim.pin_state(sim.root(), PinAddress::dev_pin(id))
        .unwrap_or(PinState::DISCONNECTED)
}

/// NOT, AND, OR, XOR from NANDs, saved into `lib`.
fn gate_library() -> ChipLibrary {
    let mut lib = ChipLibrary::with_builtins();
    lib.insert(
        Chip::new("NOT")
            .input("IN", 0, B1)
            .output("OUT", 1, B1)
            .sub("NAND", 10)
            .wire((0, 0), (10, A))
            .wire((0, 0), (10, B))
            .wire((10, OUT), (1, 0))
            .0,
    );
    lib.insert(
        Chip::new("AND")
            .input("A", 0, B1)
            .input("B", 1, B1)
            .output("OUT", 2, B1)
            .sub("NAND", 10)
            .sub("NOT", 11)
            .wire((0, 0), (10, A))
            .wire((1, 0), (10, B))
            .wire((10, OUT), (11, 0))
            .wire((11, 1), (2, 0))
            .0,
    );
    // XOR = NAND(NAND(a, n), NAND(b, n)) with n = NAND(a, b)
    lib.insert(
        Chip::new("XOR")
            .input("A", 0, B1)
            .input("B", 1, B1)
            .output("OUT", 2, B1)
            .sub("NAND", 10)
            .sub("NAND", 11)
            .sub("NAND", 12)
            .sub("NAND", 13)
            .wire((0, 0), (10, A))
            .wire((1, 0), (10, B))
            .wire((0, 0), (11, A))
            .wire((10, OUT), (11, B))
            .wire((1, 0), (12, A))
            .wire((10, OUT), (12, B))
            .wire((11, OUT), (13, A))
            .wire((12, OUT), (13, B))
            .wire((13, OUT), (2, 0))
            .0,
    );
    lib
}

fn two_input_table(lib: &ChipLibrary, chip: &str) -> Vec<bool> {
    let test = Chip::new("T")
        .input("A", 0, B1)
        .input("B", 1, B1)
        .output("OUT", 2, B1)
        .sub(chip, 10)
        .wire((0, 0), (10, 0))
        .wire((1, 0), (10, 1))
        .wire((10, 2), (2, 0))
        .0;
    let mut sim = Simulator::build(&test, lib, 1).expect("builds");
    let mut table = Vec::new();
    for (a, b) in [(false, false), (false, true), (true, false), (true, true)] {
        sim.set_dev_input(0, PinState::bit_state(a));
        sim.set_dev_input(1, PinState::bit_state(b));
        sim.step();
        table.push(out(&sim, 2).is_high());
    }
    table
}

#[test]
fn nand_truth_table() {
    let lib = ChipLibrary::with_builtins();
    assert_eq!(two_input_table(&lib, "NAND"), [true, true, true, false]);
}

#[test]
fn gates_built_from_nand_settle_in_one_step() {
    let lib = gate_library();
    assert_eq!(two_input_table(&lib, "AND"), [false, false, false, true]);
    assert_eq!(two_input_table(&lib, "XOR"), [false, true, true, false]);
}

#[test]
fn nested_pins_are_visible() {
    let lib = gate_library();
    let test = Chip::new("T")
        .input("A", 0, B1)
        .input("B", 1, B1)
        .output("OUT", 2, B1)
        .sub("AND", 10)
        .wire((0, 0), (10, 0))
        .wire((1, 0), (10, 1))
        .wire((10, 2), (2, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    sim.set_dev_input(0, PinState::HIGH);
    sim.set_dev_input(1, PinState::HIGH);
    sim.step();
    let and = sim.child(sim.root(), 10).expect("AND instance");
    // Inside AND: the NAND (id 10) outputs 0 and the NOT (id 11) outputs 1.
    assert_eq!(sim.pin_state(and, PinAddress::new(10, OUT)), Some(PinState::LOW));
    assert_eq!(sim.pin_state(and, PinAddress::new(11, 1)), Some(PinState::HIGH));
    let own: Vec<_> = sim.own_pins(and).collect();
    assert_eq!(own.len(), 3);
    assert_eq!(sim.chip_type(and), Some(ChipType::Custom));
}

#[test]
fn unconnected_input_reads_as_disconnected_and_zero() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T")
        .output("OUT", 2, B1)
        .sub("NAND", 10)
        .wire((10, OUT), (2, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    sim.step();
    let n = sim.child(sim.root(), 10).expect("nand");
    assert!(
        sim.pin_state(sim.root(), PinAddress::new(10, A))
            .expect("pin")
            .any_disconnected(1)
    );
    assert!(sim.own_pins(n).count() == 3);
    assert_eq!(out(&sim, 2), PinState::HIGH);
}

/// SR latch with active-low inputs: Q = NAND(S', Q'), Q' = NAND(R', Q).
fn sr_latch() -> ChipDescription {
    Chip::new("T")
        .input("S", 0, B1)
        .input("R", 1, B1)
        .output("Q", 2, B1)
        .sub("NAND", 10)
        .sub("NAND", 11)
        .wire((0, 0), (10, A))
        .wire((11, OUT), (10, B))
        .wire((1, 0), (11, A))
        .wire((10, OUT), (11, B))
        .wire((10, OUT), (2, 0))
        .0
}

#[test]
fn nand_latch_holds_its_value() {
    let lib = ChipLibrary::with_builtins();
    let mut sim = Simulator::build(&sr_latch(), &lib, 7).expect("builds");
    sim.set_dev_input(0, PinState::LOW); // set
    sim.set_dev_input(1, PinState::HIGH);
    run(&mut sim, 5);
    assert!(out(&sim, 2).is_high());
    sim.set_dev_input(0, PinState::HIGH); // hold
    run(&mut sim, 300);
    assert!(out(&sim, 2).is_high());
    sim.set_dev_input(1, PinState::LOW); // reset
    run(&mut sim, 5);
    assert!(!out(&sim, 2).is_high());
    sim.set_dev_input(1, PinState::HIGH); // hold
    run(&mut sim, 300);
    assert!(!out(&sim, 2).is_high());
    assert!(sim.stats().in_loops >= 2);
}

#[test]
fn edits_keep_latch_state() {
    let lib = ChipLibrary::with_builtins();
    let mut sim = Simulator::build(&sr_latch(), &lib, 3).expect("builds");
    sim.set_dev_input(0, PinState::LOW);
    sim.set_dev_input(1, PinState::HIGH);
    run(&mut sim, 5);
    sim.set_dev_input(0, PinState::HIGH);
    run(&mut sim, 5);
    assert!(out(&sim, 2).is_high());
    // Add an unrelated gate: the netlist is recompiled on the next step.
    let nand = lib.get("NAND").expect("nand").clone();
    sim.add_subchip(&nand, &lib, 99, None).expect("adds");
    assert!(sim.is_dirty());
    sim.step();
    assert!(!sim.is_dirty());
    assert!(out(&sim, 2).is_high());
    assert!(sim.child(sim.root(), 99).is_some());
    // Removing it again also keeps the latch.
    sim.remove_subchip(99);
    run(&mut sim, 3);
    assert!(out(&sim, 2).is_high());
    assert!(sim.child(sim.root(), 99).is_none());
}

#[test]
fn wires_can_be_added_and_removed() {
    let lib = ChipLibrary::with_builtins();
    let mut sim = Simulator::build(&Chip::new("T").0, &lib, 1).expect("builds");
    sim.add_dev_pin(0, true);
    sim.add_dev_pin(1, false);
    let nand = lib.get("NAND").expect("nand").clone();
    sim.add_subchip(&nand, &lib, 10, None).expect("adds");
    sim.add_connection(PinAddress::dev_pin(0), PinAddress::new(10, A));
    sim.add_connection(PinAddress::dev_pin(0), PinAddress::new(10, B));
    sim.add_connection(PinAddress::new(10, OUT), PinAddress::dev_pin(1));
    sim.set_dev_input(0, PinState::HIGH);
    sim.step();
    assert_eq!(out(&sim, 1), PinState::LOW);
    sim.remove_connection(PinAddress::new(10, OUT), PinAddress::dev_pin(1));
    sim.step();
    assert!(out(&sim, 1).any_disconnected(1));
    sim.remove_dev_pin(0);
    sim.step();
    assert_eq!(sim.own_pins(sim.root()).count(), 1);
}

#[test]
fn three_state_buffers_share_a_bus() {
    let lib = ChipLibrary::with_builtins();
    let b8 = BitCount::B8;
    let test = Chip::new("T")
        .input("X", 0, b8)
        .input("Y", 1, b8)
        .input("EX", 2, B1)
        .input("EY", 3, B1)
        .output("BUS", 4, b8)
        .sub("3-STATE-8", 10)
        .sub("3-STATE-8", 11)
        .wire((0, 0), (10, 0))
        .wire((2, 0), (10, 1))
        .wire((1, 0), (11, 0))
        .wire((3, 0), (11, 1))
        .wire((10, 2), (4, 0))
        .wire((11, 2), (4, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    sim.set_dev_input(0, PinState::from_value(0x12, 8));
    sim.set_dev_input(1, PinState::from_value(0x34, 8));
    sim.set_dev_input(2, PinState::HIGH);
    sim.step();
    assert_eq!(out(&sim, 4).value(8), 0x12);
    assert!(!out(&sim, 4).any_disconnected(8));
    sim.set_dev_input(2, PinState::LOW);
    sim.set_dev_input(3, PinState::HIGH);
    sim.step();
    assert_eq!(out(&sim, 4).value(8), 0x34);
    sim.set_dev_input(3, PinState::LOW);
    sim.step();
    assert!(out(&sim, 4).any_disconnected(8));
    assert_eq!(sim.stats().merges, 1);
}

#[test]
fn split_and_merge_order() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T")
        .input("W", 0, BitCount::B16)
        .output("HI", 1, BitCount::B8)
        .output("LO", 2, BitCount::B8)
        .output("SWAP", 3, BitCount::B16)
        .output("TOP", 4, BitCount::B4)
        .sub("16-8BIT", 10)
        .sub("8-16BIT", 11)
        .sub("16-4BIT", 12)
        .wire((0, 0), (10, 0))
        .wire((10, 1), (1, 0))
        .wire((10, 2), (2, 0))
        .wire((10, 2), (11, 0))
        .wire((10, 1), (11, 1))
        .wire((11, 2), (3, 0))
        .wire((0, 0), (12, 0))
        .wire((12, 1), (4, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    sim.set_dev_input(0, PinState::from_value(0xABCD, 16));
    sim.step();
    assert_eq!(out(&sim, 1).value(8), 0xAB);
    assert_eq!(out(&sim, 2).value(8), 0xCD);
    assert_eq!(out(&sim, 3).value(16), 0xCDAB);
    assert_eq!(out(&sim, 4).value(4), 0xA);
}

#[test]
fn ram_writes_on_rising_clock_edge() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T")
        .input("ADDR", 0, BitCount::B16)
        .input("DATA", 1, BitCount::B8)
        .input("W", 2, B1)
        .input("CLK", 3, B1)
        .output("OUT", 4, BitCount::B8)
        .sub("RAM-64K", 10)
        .wire((0, 0), (10, 0))
        .wire((1, 0), (10, 1))
        .wire((2, 0), (10, 2))
        .wire((3, 0), (10, 4))
        .wire((10, 5), (4, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    let write = |sim: &mut Simulator, addr: u32, data: u32| {
        sim.set_dev_input(0, PinState::from_value(addr, 16));
        sim.set_dev_input(1, PinState::from_value(data, 8));
        sim.set_dev_input(2, PinState::HIGH);
        sim.set_dev_input(3, PinState::LOW);
        sim.step();
        sim.set_dev_input(3, PinState::HIGH);
        sim.step();
        sim.set_dev_input(2, PinState::LOW);
        sim.set_dev_input(3, PinState::LOW);
        sim.step();
    };
    write(&mut sim, 0xFFFF, 0x5A);
    write(&mut sim, 0x0100, 0xC3);
    sim.set_dev_input(0, PinState::from_value(0xFFFF, 16));
    sim.step();
    assert_eq!(out(&sim, 4).value(8), 0x5A);
    sim.set_dev_input(0, PinState::from_value(0x0100, 16));
    sim.step();
    assert_eq!(out(&sim, 4).value(8), 0xC3);
}

#[test]
fn roms_read_their_data() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T")
        .input("A16", 0, BitCount::B16)
        .input("A8", 1, BitCount::B8)
        .output("BYTE", 2, BitCount::B8)
        .output("WORD", 3, BitCount::B16)
        .sub_data("ROM-64K", 10, Some(vec![0x11, 0x22, 0x33]))
        .sub_data("ROM 256\u{d7}16", 11, Some(vec![0xBEEF, 0x1234]))
        .wire((0, 0), (10, 0))
        .wire((10, 1), (2, 0))
        .wire((1, 0), (11, 0))
        .wire((11, 1), (3, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    sim.set_dev_input(0, PinState::from_value(2, 16));
    sim.set_dev_input(1, PinState::from_value(1, 8));
    sim.step();
    assert_eq!(out(&sim, 2).value(8), 0x33);
    assert_eq!(out(&sim, 3).value(16), 0x1234);
    sim.set_dev_input(0, PinState::from_value(40000, 16));
    sim.step();
    assert_eq!(out(&sim, 2).value(8), 0);
    // The editor can replace the contents.
    sim.set_internal_data(10, &[0, 0, 0x99]);
    sim.set_dev_input(0, PinState::from_value(2, 16));
    sim.step();
    assert_eq!(out(&sim, 2).value(8), 0x99);
}

#[test]
fn terminal_prints_and_queues_keys() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T")
        .input("DATA", 0, BitCount::B8)
        .input("WRITE", 1, B1)
        .input("READ", 2, B1)
        .input("CLK", 3, B1)
        .output("KEY", 4, BitCount::B8)
        .output("READY", 5, B1)
        .sub("TERMINAL", 10)
        .wire((0, 0), (10, 0))
        .wire((1, 0), (10, 1))
        .wire((2, 0), (10, 2))
        .wire((3, 0), (10, 4))
        .wire((10, 5), (4, 0))
        .wire((10, 6), (5, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    let tick = |sim: &mut Simulator| {
        sim.set_dev_input(3, PinState::HIGH);
        sim.step();
        sim.set_dev_input(3, PinState::LOW);
        sim.step();
    };
    sim.set_dev_input(1, PinState::HIGH);
    for &b in b"HI\r\nOK" {
        sim.set_dev_input(0, PinState::from_value(u32::from(b), 8));
        tick(&mut sim);
    }
    sim.set_dev_input(1, PinState::LOW);
    let term = sim.child(sim.root(), 10).expect("terminal");
    let mem = sim.internal(term);
    assert_eq!(mem.first().copied(), Some(u32::from(b'H')));
    assert_eq!(mem.get(1).copied(), Some(u32::from(b'I')));
    assert_eq!(mem.get(TERMINAL_COLS).copied(), Some(u32::from(b'O')));
    assert_eq!(mem.get(terminal::CURSOR).copied(), Some(TERMINAL_COLS as u32 + 2));

    assert!(!out(&sim, 5).is_high());
    assert!(sim.type_into_terminal(term, b'y'));
    assert!(sim.type_into_terminal(term, b'z'));
    sim.step();
    assert!(out(&sim, 5).is_high());
    assert_eq!(out(&sim, 4).value(8), u32::from(b'y'));
    sim.set_dev_input(2, PinState::HIGH);
    tick(&mut sim);
    sim.set_dev_input(2, PinState::LOW);
    sim.step();
    assert_eq!(out(&sim, 4).value(8), u32::from(b'z'));
    sim.set_dev_input(2, PinState::HIGH);
    tick(&mut sim);
    sim.step();
    assert!(!out(&sim, 5).is_high());
}

#[test]
fn clock_alternates() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T")
        .output("C", 1, B1)
        .sub("CLOCK", 10)
        .wire((10, 0), (1, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    sim.steps_per_clock_transition = 2;
    let mut seen = Vec::new();
    for _ in 0..8 {
        sim.step();
        seen.push(out(&sim, 1).is_high());
    }
    assert_eq!(seen, [false, true, true, false, false, true, true, false]);
    sim.steps_per_clock_transition = 0;
    sim.step();
    assert!(!out(&sim, 1).is_high());
}

#[test]
fn button_and_key() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T")
        .output("B", 1, B1)
        .output("K", 2, B1)
        .sub("BUTTON", 10)
        .sub_data("KEY", 11, Some(vec![u32::from('Q')]))
        .wire((10, 0), (1, 0))
        .wire((11, 0), (2, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    sim.step();
    assert!(!out(&sim, 1).is_high() && !out(&sim, 2).is_high());
    let button = sim.child(sim.root(), 10).expect("button");
    sim.set_button(button, true);
    sim.set_key('q', true);
    sim.step();
    assert!(out(&sim, 1).is_high() && out(&sim, 2).is_high());
}

#[test]
fn long_combinational_chain_settles_in_one_step() {
    let mut lib = gate_library();
    // 2000 NOT gates in series, nested two levels deep.
    let mut chain = Chip::new("CHAIN").input("IN", 0, B1).output("OUT", 1, B1);
    let n = 2000;
    for i in 0..n {
        chain = chain.sub("NOT", 100 + i);
        let from = if i == 0 { (0, 0) } else { (100 + i - 1, 1) };
        chain = chain.wire(from, (100 + i, 0));
    }
    chain = chain.wire((100 + n - 1, 1), (1, 0));
    lib.insert(chain.0);
    let test = Chip::new("T")
        .input("IN", 0, B1)
        .output("OUT", 1, B1)
        .sub("CHAIN", 10)
        .wire((0, 0), (10, 0))
        .wire((10, 1), (1, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    assert_eq!(sim.stats().nands, n as usize);
    assert_eq!(sim.stats().in_loops, 0);
    sim.set_dev_input(0, PinState::HIGH);
    sim.step();
    assert!(out(&sim, 1).is_high());
    sim.set_dev_input(0, PinState::LOW);
    sim.step();
    assert!(!out(&sim, 1).is_high());
}

#[test]
fn missing_chip_is_an_error() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T").sub("NOPE", 10).0;
    assert!(Simulator::build(&test, &lib, 1).is_err());
}

#[test]
fn self_nesting_is_an_error() {
    let mut lib = ChipLibrary::with_builtins();
    lib.insert(Chip::new("LOOP").sub("LOOP", 1).0);
    let test = Chip::new("T").sub("LOOP", 10).0;
    assert!(Simulator::build(&test, &lib, 1).is_err());
}

#[test]
fn same_seed_same_run() {
    let lib = ChipLibrary::with_builtins();
    // Both latch inputs low then high together: a race decided by the seed.
    let run_once = |seed| {
        let mut sim = Simulator::build(&sr_latch(), &lib, seed).expect("builds");
        sim.set_dev_input(0, PinState::LOW);
        sim.set_dev_input(1, PinState::LOW);
        run(&mut sim, 3);
        sim.set_dev_input(0, PinState::HIGH);
        sim.set_dev_input(1, PinState::HIGH);
        run(&mut sim, 250);
        sim.fingerprint()
    };
    assert_eq!(run_once(5), run_once(5));
}

#[test]
fn twelve_bit_split_and_merge() {
    let lib = ChipLibrary::with_builtins();
    let test = Chip::new("T")
        .input("W", 0, BitCount::B16)
        .output("LOW12", 1, BitCount::B12)
        .output("TOP4", 2, BitCount::B4)
        .output("BACK", 3, BitCount::B16)
        .output("MID", 4, BitCount::B4)
        .output("LOW8", 5, BitCount::B8)
        .output("NIBBLES", 6, BitCount::B12)
        .sub("16-12BIT", 10)
        .sub("12-16BIT", 11)
        .sub("12-4BIT", 12)
        .sub("12-8BIT", 13)
        .sub("4-12BIT", 14)
        .wire((0, 0), (10, 0))
        .wire((10, 2), (1, 0))
        .wire((10, 1), (2, 0))
        .wire((10, 1), (11, 0))
        .wire((10, 2), (11, 1))
        .wire((11, 2), (3, 0))
        .wire((10, 2), (12, 0))
        .wire((12, 2), (4, 0))
        .wire((10, 2), (13, 0))
        .wire((13, 2), (5, 0))
        // Nibbles back together in reverse order.
        .wire((12, 3), (14, 0))
        .wire((12, 2), (14, 1))
        .wire((12, 1), (14, 2))
        .wire((14, 3), (6, 0))
        .0;
    let mut sim = Simulator::build(&test, &lib, 1).expect("builds");
    sim.set_dev_input(0, PinState::from_value(0xABCD, 16));
    sim.step();
    assert_eq!(out(&sim, 1).value(12), 0xBCD);
    assert_eq!(out(&sim, 2).value(4), 0xA);
    assert_eq!(out(&sim, 3).value(16), 0xABCD);
    assert_eq!(out(&sim, 4).value(4), 0xC);
    assert_eq!(out(&sim, 5).value(8), 0xCD);
    assert_eq!(out(&sim, 6).value(12), 0xDCB);
}
