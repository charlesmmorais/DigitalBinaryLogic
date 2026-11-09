//! Exercising a chip from outside: truth tables and test cases.

use std::fmt::Write as _;

use crate::bits::PinState;
use crate::description::{ChipDescription, PinAddress};
use crate::library::ChipLibrary;
use crate::sim::{BuildError, Simulator};

/// Most input bits a truth table enumerates (2^12 = 4096 rows).
pub const MAX_TABLE_BITS: u32 = 12;
/// Steps allowed for the outputs to settle after the inputs change.
pub const SETTLE_STEPS: u32 = 256;

/// Outputs of one input combination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Input values (unsigned), in pin order.
    pub inputs: Vec<u32>,
    /// Output states, in pin order.
    pub outputs: Vec<PinState>,
    /// False if the outputs were still changing after [`SETTLE_STEPS`].
    pub settled: bool,
}

/// Why a table could not be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableError {
    /// The chip could not be simulated.
    Build(BuildError),
    /// More input combinations than [`MAX_TABLE_BITS`] allows.
    TooManyInputs(u32),
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TableError::Build(e) => e.fmt(f),
            TableError::TooManyInputs(n) => {
                write!(
                    f,
                    "{n} input bits is too many for a full table (limit {MAX_TABLE_BITS}); use a rule or test cases instead"
                )
            }
        }
    }
}

impl std::error::Error for TableError {}

/// Reads the root chip's output pins.
pub fn read_outputs(sim: &Simulator, chip: &ChipDescription) -> Vec<PinState> {
    chip.output_pins
        .iter()
        .map(|p| {
            sim.pin_state(sim.root(), PinAddress::dev_pin(p.id))
                .map_or(PinState::DISCONNECTED, |s| s.masked(p.bit_count.get()))
        })
        .collect()
}

/// Steps until the whole circuit stops changing (every net and memory
/// cell), up to [`SETTLE_STEPS`]. Returns false if it never settled.
pub fn settle(sim: &mut Simulator) -> bool {
    // Settled means nothing anywhere changes any more, not just the outputs:
    // while a clock is low, outputs stay put but internal latches still move.
    let mut last = sim.fingerprint();
    let mut stable = 0;
    for _ in 0..SETTLE_STEPS {
        sim.step();
        let now = sim.fingerprint();
        if now == last {
            stable += 1;
            if stable >= 2 {
                return true;
            }
        } else {
            stable = 0;
            last = now;
        }
    }
    false
}

/// Applies `inputs` (unsigned values, in pin order) and steps until the whole
/// circuit settles. Returns the outputs and whether they settled.
pub fn evaluate(sim: &mut Simulator, chip: &ChipDescription, inputs: &[u32]) -> (Vec<PinState>, bool) {
    for (p, &v) in chip.input_pins.iter().zip(inputs) {
        sim.set_dev_input(p.id, PinState::from_value(v, p.bit_count.get()));
    }
    let settled = settle(sim);
    (read_outputs(sim, chip), settled)
}

/// Total input bits of a chip.
pub fn input_bits(chip: &ChipDescription) -> u32 {
    chip.input_pins.iter().map(|p| p.bit_count.get()).sum()
}

/// The input values of combination `n`, the first input being the most
/// significant part.
pub fn combination(chip: &ChipDescription, n: u64) -> Vec<u32> {
    let mut rest = n;
    let mut inputs = vec![0; chip.input_pins.len()];
    for (i, p) in chip.input_pins.iter().enumerate().rev() {
        let w = p.bit_count.get();
        if let Some(slot) = inputs.get_mut(i) {
            *slot = (rest & ((1u64 << w) - 1)) as u32;
        }
        rest >>= w;
    }
    inputs
}

/// Every input combination of a combinational chip and its outputs.
pub fn truth_table(chip: &ChipDescription, lib: &ChipLibrary) -> Result<Vec<Row>, TableError> {
    let bits = input_bits(chip);
    if bits > MAX_TABLE_BITS {
        return Err(TableError::TooManyInputs(bits));
    }
    let mut sim = Simulator::build(chip, lib, 1).map_err(TableError::Build)?;
    sim.steps_per_clock_transition = 0;
    let rows = 1u64 << bits;
    let mut out = Vec::with_capacity(rows as usize);
    for n in 0..rows {
        let inputs = combination(chip, n);
        let (outputs, settled) = evaluate(&mut sim, chip, &inputs);
        out.push(Row {
            inputs,
            outputs,
            settled,
        });
    }
    Ok(out)
}

/// Formats a value: `0`/`1` for one bit, decimal plus binary for a nibble,
/// hex plus decimal for wider pins; `?` with the bits when disconnected.
pub fn format_state(s: PinState, width: u32) -> String {
    if s.any_disconnected(width) {
        format!("? ({})", s.to_bit_string(width))
    } else {
        match width {
            1 => s.to_bit_string(1),
            4 => format!("{} ({})", s.value(4), s.to_bit_string(4)),
            w => format!("0x{:0digits$X} ({})", s.value(w), s.value(w), digits = (w / 4) as usize),
        }
    }
}

/// A truth table as aligned text.
pub fn format_table(chip: &ChipDescription, rows: &[Row]) -> String {
    let mut header: Vec<String> = chip.input_pins.iter().map(|p| p.name.clone()).collect();
    header.push("|".into());
    header.extend(chip.output_pins.iter().map(|p| p.name.clone()));
    let mut lines: Vec<Vec<String>> = vec![header];
    for r in rows {
        let mut cells: Vec<String> = chip
            .input_pins
            .iter()
            .zip(&r.inputs)
            .map(|(p, &v)| format_state(PinState::from_value(v, p.bit_count.get()), p.bit_count.get()))
            .collect();
        cells.push("|".into());
        cells.extend(
            chip.output_pins
                .iter()
                .zip(&r.outputs)
                .map(|(p, s)| format_state(*s, p.bit_count.get())),
        );
        if !r.settled {
            cells.push("(unstable)".into());
        }
        lines.push(cells);
    }
    let cols = lines.iter().map(Vec::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..cols)
        .map(|c| {
            lines
                .iter()
                .filter_map(|l| l.get(c))
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut out = String::new();
    for l in &lines {
        let cells: Vec<String> = l
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{s:>w$}", w = widths.get(i).copied().unwrap_or(0)))
            .collect();
        let _ = writeln!(out, "{}", cells.join("  ").trim_end());
    }
    out
}
