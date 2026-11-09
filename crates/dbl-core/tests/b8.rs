//! The B8 computer (examples/b8.dbl) against a reference model of its
//! specification (docs/B8.md). Programs are loaded and run through the front
//! panel, as a person would: DEPOSIT, EXAMINE, RUN, STEP.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use dbl_core::analysis::evaluate;
use dbl_core::netlist::compile;
use dbl_core::sim::Simulator;
use dbl_core::{ChipDescription, ChipLibrary, ChipType};

const FILES: [&str; 5] = ["gates", "wide", "arithmetic", "storage", "b8"];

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

// ------------------------------------------------------------------------
// Reference model
// ------------------------------------------------------------------------

/// The B8 as specified: two-byte instructions, accumulator, Z and C flags.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    mem: Vec<u8>,
    a: u8,
    pc: u8,
    z: bool,
    c: bool,
    out: u8,
    halted: bool,
    tty: Vec<u8>,
}

impl Model {
    fn new(mem: &[u8]) -> Model {
        let mut m = vec![0; 256];
        m[..mem.len()].copy_from_slice(mem);
        Model {
            mem: m,
            a: 0,
            pc: 0,
            z: false,
            c: false,
            out: 0,
            halted: false,
            tty: Vec::new(),
        }
    }

    /// Runs one instruction; `sw` is the data switches (for IN).
    fn step(&mut self, sw: u8) {
        if self.halted {
            return;
        }
        let op = self.mem[self.pc as usize] >> 4;
        let arg = self.mem[self.pc.wrapping_add(1) as usize];
        self.pc = self.pc.wrapping_add(2);
        let m = self.mem[arg as usize];
        let load = |s: &mut Model, v: u8, c: bool| {
            s.a = v;
            s.z = v == 0;
            s.c = c;
        };
        match op {
            0x1 => load(self, m, false),
            0x2 => self.mem[arg as usize] = self.a,
            0x3 => {
                let (v, c) = self.a.overflowing_add(m);
                load(self, v, c)
            }
            0x4 => {
                let (v, c) = self.a.overflowing_sub(m);
                load(self, v, c)
            }
            0x5 => load(self, self.a & m, false),
            0x6 => load(self, self.a | m, false),
            0x7 => load(self, self.a ^ m, false),
            0x8 => load(self, arg, false),
            0x9 => {
                let (v, c) = self.a.overflowing_add(arg);
                load(self, v, c)
            }
            0xA => self.pc = arg,
            0xB if self.z => self.pc = arg,
            0xC if self.c => self.pc = arg,
            0xD => {
                self.out = self.a;
                // The terminal prints what it can show (see the TERMINAL chip).
                self.tty.push(self.a);
            }
            0xE => load(self, sw, false),
            0xF => self.halted = true,
            _ => {}
        }
    }
}

// ------------------------------------------------------------------------
// The circuit, driven through its panel
// ------------------------------------------------------------------------

struct Panel {
    sim: Simulator,
    chip: ChipDescription,
    inputs: Vec<u32>,
}

impl Panel {
    fn new(lib: &ChipLibrary, seed: u64) -> Panel {
        let chip = lib.get("B8_SYS").expect("B8_SYS").clone();
        let mut sim = Simulator::build(&chip, lib, seed).expect("sim");
        sim.steps_per_clock_transition = 0;
        let inputs = vec![0; chip.input_pins.len()];
        let mut p = Panel { sim, chip, inputs };
        p.press("RESET");
        p
    }

    fn pin(&self, name: &str) -> usize {
        self.chip
            .input_pins
            .iter()
            .position(|p| p.name == name)
            .unwrap_or_else(|| panic!("no input {name}"))
    }

    fn set(&mut self, name: &str, v: u32) {
        let i = self.pin(name);
        self.inputs[i] = v;
    }

    /// One clock cycle (CLK low, high, low). Returns the outputs by name.
    fn cycle(&mut self) -> Vec<(String, u32)> {
        let clk = self.pin("CLK");
        let mut outs = Vec::new();
        for c in [0, 1, 0] {
            self.inputs[clk] = c;
            let (o, settled) = evaluate(&mut self.sim, &self.chip, &self.inputs);
            assert!(settled, "B8_SYS did not settle");
            outs = o;
        }
        self.chip
            .output_pins
            .iter()
            .zip(outs)
            .map(|(p, s)| (p.name.clone(), s.value(p.bit_count.get())))
            .collect()
    }

    fn out(&mut self, name: &str) -> u32 {
        let o = self.cycle_free();
        o.iter().find(|(n, _)| n == name).map(|(_, v)| *v).expect("output")
    }

    /// Outputs without running a cycle.
    fn cycle_free(&mut self) -> Vec<(String, u32)> {
        let (o, _) = evaluate(&mut self.sim, &self.chip, &self.inputs);
        self.chip
            .output_pins
            .iter()
            .zip(o)
            .map(|(p, s)| (p.name.clone(), s.value(p.bit_count.get())))
            .collect()
    }

    /// Holds a button for one cycle, then releases it for one.
    fn press(&mut self, button: &str) {
        self.set(button, 1);
        self.cycle();
        self.set(button, 0);
        self.cycle();
    }

    /// DEPOSITs `bytes` from the current PC on.
    fn deposit(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.set("DATA_SW", u32::from(b));
            self.press("DEPOSIT");
        }
    }

    fn examine(&mut self, addr: u8) {
        self.set("ADDR_SW", u32::from(addr));
        self.press("EXAMINE");
    }

    /// Loads a program at 0, points PC at it and runs until HLT (or the
    /// cycle budget runs out). Returns the cycles taken.
    fn load_and_run(&mut self, program: &[u8], sw: u8, max_cycles: usize) -> usize {
        self.examine(0);
        self.deposit(program);
        self.examine(0);
        self.set("DATA_SW", u32::from(sw));
        self.press("RUN");
        for n in 0..max_cycles {
            if self.out("RUNNING") == 0 {
                return n;
            }
            self.cycle();
        }
        max_cycles
    }

    /// Text on the terminal, row by row, trailing blanks dropped.
    fn terminal(&self) -> String {
        let id = self
            .chip
            .sub_chips
            .iter()
            .find(|s| s.name == ChipType::Terminal.name())
            .expect("terminal")
            .id;
        let t = self.sim.child(self.sim.root(), id).expect("terminal");
        let mem = self.sim.internal(t);
        let cols = dbl_core::builtins::TERMINAL_COLS;
        let mut lines = Vec::new();
        for row in mem.chunks(cols).take(dbl_core::builtins::TERMINAL_ROWS) {
            let s: String = row
                .iter()
                .map(|&v| char::from_u32(v).filter(|c| (' '..='~').contains(c)).unwrap_or(' '))
                .collect();
            lines.push(s.trim_end().to_string());
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }

    fn state(&mut self) -> (u32, u32, u32, u32, u32) {
        let o = self.cycle_free();
        let get = |n: &str| o.iter().find(|(k, _)| k == n).map(|(_, v)| *v).expect("output");
        (get("A"), get("PC"), get("OUT"), get("Z"), get("C"))
    }
}

/// Sum of 1..=10, shown on OUT (docs/B8.md, program 1).
const SUM: [u8; 30] = [
    0x80, 0x00, // 00 LDI 0
    0x20, 0x40, // 02 STA 40   sum
    0x80, 0x0A, // 04 LDI 10
    0x20, 0x41, // 06 STA 41   n
    0x10, 0x40, // 08 LDA 40   loop: sum += n
    0x30, 0x41, // 0A ADD 41
    0x20, 0x40, // 0C STA 40
    0x10, 0x41, // 0E LDA 41   n -= 1
    0x90, 0xFF, // 10 ADI FF
    0x20, 0x41, // 12 STA 41
    0xB0, 0x18, // 14 JZ 18
    0xA0, 0x08, // 16 JMP 08
    0x10, 0x40, // 18 LDA 40
    0xD0, 0x00, // 1A OUT
    0xF0, 0x00, // 1C HLT
];

/// Prints HELLO on the terminal (program 2).
const HELLO: [u8; 24] = [
    0x80, b'H', 0xD0, 0x00, // LDI 'H', OUT
    0x80, b'E', 0xD0, 0x00, 0x80, b'L', 0xD0, 0x00, 0xD0, 0x00, // E, L, L
    0x80, b'O', 0xD0, 0x00, // O
    0x80, b'!', 0xD0, 0x00, // !
    0xF0, 0x00, // HLT
];

#[test]
fn panel_loads_and_runs_the_sum_program() {
    let lib = library();
    let mut p = Panel::new(&lib, 1);
    let cycles = p.load_and_run(&SUM, 0, 2000);
    assert!(cycles < 2000, "did not halt");
    let (a, pc, out, z, c) = p.state();
    let mut m = Model::new(&SUM);
    while !m.halted {
        m.step(0);
    }
    assert_eq!(out, 55);
    assert_eq!(
        (a, pc, out, z, c),
        (
            u32::from(m.a),
            u32::from(m.pc),
            u32::from(m.out),
            u32::from(m.z),
            u32::from(m.c)
        )
    );
}

#[test]
fn hello_on_the_terminal() {
    let lib = library();
    let mut p = Panel::new(&lib, 2);
    assert!(p.load_and_run(&HELLO, 0, 500) < 500);
    assert_eq!(p.terminal(), "HELLO!");
}

#[test]
fn examine_shows_memory_and_step_runs_one_instruction() {
    let lib = library();
    let mut p = Panel::new(&lib, 3);
    p.examine(0x10);
    p.deposit(&[0x80, 0x2A, 0xE0, 0x00, 0x90, 0x01]); // LDI 2A; IN; ADI 1
    p.examine(0x11);
    assert_eq!(p.out("DATA"), 0x2A, "EXAMINE shows M[PC]");
    assert_eq!(p.out("PC"), 0x11);
    p.examine(0x10);
    p.press("STEP");
    // One instruction is three cycles; give it a few more.
    for _ in 0..4 {
        p.cycle();
    }
    assert_eq!(p.out("RUNNING"), 0, "STEP stops after one instruction");
    assert_eq!((p.out("A"), p.out("PC")), (0x2A, 0x12));
    p.set("DATA_SW", 0x41);
    p.press("STEP");
    for _ in 0..4 {
        p.cycle();
    }
    assert_eq!(p.out("A"), 0x41, "IN reads the data switches");
    p.press("STEP");
    for _ in 0..4 {
        p.cycle();
    }
    assert_eq!((p.out("A"), p.out("PC")), (0x42, 0x16));
}

#[test]
fn random_programs_match_the_model() {
    let lib = library();
    let mut seed = 0x1234_5678_9abc_def0u64;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..4 {
        // A whole memory of random bytes: random code and random data.
        let mem: Vec<u8> = (0..256).map(|_| rand() as u8).collect();
        let sw = rand() as u8;
        let steps = 40;
        let mut m = Model::new(&mem);
        let mut p = Panel::new(&lib, round);
        p.examine(0);
        p.deposit(&mem);
        p.examine(0);
        p.set("DATA_SW", u32::from(sw));
        // Run instruction by instruction with STEP, comparing as we go.
        for i in 0..steps {
            m.step(sw);
            p.press("STEP");
            for _ in 0..3 {
                p.cycle();
            }
            let (a, pc, out, z, c) = p.state();
            let want = (
                u32::from(m.a),
                u32::from(m.pc),
                u32::from(m.out),
                u32::from(m.z),
                u32::from(m.c),
            );
            assert_eq!((a, pc, out, z, c), want, "round {round}, instruction {i}");
            if m.halted {
                break;
            }
        }
    }
}
