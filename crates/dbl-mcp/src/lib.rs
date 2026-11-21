//! MCP server for Digital Binary Logic.
//!
//! Lets an AI model design binary circuits from NAND gates in the `.dbl`
//! text format, check them, simulate them and save them into a project that
//! the Digital Binary Logic app opens. Built with FlyMCPRust.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use dbl_core::analysis::{self, MAX_TABLE_BITS, format_state};
use dbl_core::netlist::{self, quote_name};
use dbl_core::project::{Project, chip_file_name};
use dbl_core::{ChipDescription, ChipLibrary, ChipType, PinDescription, PinState, Simulator};
use flymcprust::prelude::*;
use flymcprust::{BuildError, ServerBuilder};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The `.dbl` format reference served as a resource.
pub const FORMAT_DOC: &str = include_str!("../../../docs/DBL-FORMAT.md");
/// The basic gates, served as a resource.
pub const GATES: &str = include_str!("../../../examples/gates.dbl");

/// Most input bits `truth_table` enumerates (512 rows), to keep replies small.
pub const TABLE_LIMIT_BITS: u32 = 9;
/// Most cases one `test_circuit` call runs.
pub const MAX_CASES: usize = 2000;
/// Most clock cycles one `test_circuit` call runs, over all cases.
pub const MAX_CYCLES: u64 = 200_000;

/// Where projects live, and which one is used when a call names none.
pub struct Workspace {
    projects_dir: PathBuf,
    default_project: Option<PathBuf>,
    write_lock: Mutex<()>,
}

impl Workspace {
    /// A workspace over `projects_dir`. `default_project` is a project name
    /// inside it or a path to a project folder (trusted: it comes from the
    /// server's command line, not from the model).
    pub fn new(projects_dir: PathBuf, default_project: Option<&str>) -> Workspace {
        let default_project = default_project.map(|p| {
            let path = Path::new(p);
            if path.join("ProjectDescription.json").is_file() {
                path.to_path_buf()
            } else {
                projects_dir.join(p)
            }
        });
        Workspace {
            projects_dir,
            default_project,
            write_lock: Mutex::new(()),
        }
    }

    /// Folder of the project a call refers to. Names from the model must be
    /// plain names inside the projects folder: no paths.
    fn project_dir(&self, name: Option<&str>) -> Result<Option<PathBuf>, ToolError> {
        let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
            return Ok(self.default_project.clone());
        };
        if name.len() > 64 || name == "." || name == ".." || name.contains(['/', '\\', ':']) {
            return Err(ToolError::user(
                "`project` must be a project name from list_projects, not a path",
            ));
        }
        let dir = self.projects_dir.join(name);
        if !dir.join("ProjectDescription.json").is_file() {
            return Err(ToolError::user(format!(
                "there is no project named '{name}'; call list_projects, or create_project to make one"
            )));
        }
        Ok(Some(dir))
    }

    fn load(&self, dir: &Path) -> Result<Project, ToolError> {
        Project::load(dir).map(|(p, _)| p).map_err(|e| {
            tracing::warn!(error = %e, dir = %dir.display(), "cannot open project");
            ToolError::user("cannot open the project; is it a Digital Binary Logic project?")
        })
    }

    /// The chip library for a call: built-ins plus the project's chips.
    fn library(&self, project: Option<&str>) -> Result<ChipLibrary, ToolError> {
        match self.project_dir(project)? {
            Some(dir) => Ok(self.load(&dir)?.library),
            None => Ok(ChipLibrary::with_builtins()),
        }
    }

    fn require_project(&self, project: Option<&str>) -> Result<PathBuf, ToolError> {
        self.project_dir(project)?.ok_or_else(|| {
            ToolError::user(
                "no project selected: pass `project` (see list_projects) or start the server with --project",
            )
        })
    }
}

// ------------------------------------------------------------------------
// Shared output types
// ------------------------------------------------------------------------

/// A pin of a chip.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PinInfo {
    /// Pin name, as used in `.dbl` (quote it if it has spaces).
    pub name: String,
    /// Width in bits: 1, 4, 8, 12 or 16.
    pub width: u32,
}

/// A chip and its pins.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChipInfo {
    /// Chip name.
    pub name: String,
    /// `builtin` or `custom`.
    pub kind: String,
    /// How to call it in `.dbl`, e.g. `HALF_ADD(A, B) -> S, C`.
    pub signature: String,
    /// Inputs, in argument order.
    pub inputs: Vec<PinInfo>,
    /// Outputs.
    pub outputs: Vec<PinInfo>,
}

fn pin_infos(pins: &[PinDescription]) -> Vec<PinInfo> {
    pins.iter()
        .map(|p| PinInfo {
            name: p.name.clone(),
            width: p.bit_count.get(),
        })
        .collect()
}

fn signature(c: &ChipDescription) -> String {
    let list = |pins: &[PinDescription]| {
        pins.iter()
            .map(|p| match p.bit_count.get() {
                1 => quote_name(&p.name),
                w => format!("{}:{w}", quote_name(&p.name)),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let name = if c
        .name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        c.name.clone()
    } else {
        format!("\"{}\"", c.name)
    };
    let outs = if c.output_pins.is_empty() {
        "(no outputs)".to_string()
    } else {
        list(&c.output_pins)
    };
    format!("{name}({}) -> {outs}", list(&c.input_pins))
}

fn chip_info(c: &ChipDescription) -> ChipInfo {
    ChipInfo {
        name: c.name.clone(),
        kind: if c.chip_type == ChipType::Custom {
            "custom"
        } else {
            "builtin"
        }
        .into(),
        signature: signature(c),
        inputs: pin_infos(&c.input_pins),
        outputs: pin_infos(&c.output_pins),
    }
}

/// A problem in a `.dbl` source.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SourceError {
    /// 1-based line (0 when not tied to a line).
    pub line: usize,
    /// What is wrong and how to fix it.
    pub message: String,
}

fn error_text(errors: &[netlist::DblError]) -> String {
    let lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
    format!("the circuit has errors:\n{}", lines.join("\n"))
}

/// Compiles `source` (if any) on top of `lib` and picks the chip to use:
/// `chip` if named, else the last chip of the source.
fn compile_and_pick(
    lib: &mut ChipLibrary,
    source: Option<&str>,
    chip: Option<&str>,
) -> Result<ChipDescription, ToolError> {
    let mut last = None;
    if let Some(src) = source.filter(|s| !s.trim().is_empty()) {
        let chips = netlist::compile(src, lib).map_err(|e| ToolError::user(error_text(&e)))?;
        for c in chips {
            lib.insert(c.clone());
            last = Some(c);
        }
    }
    match chip {
        Some(name) => netlist::lookup_chip(lib, name).cloned().ok_or_else(|| {
            ToolError::user(format!(
                "no chip named '{name}' in the source or the project; call list_chips"
            ))
        }),
        None => last.ok_or_else(|| ToolError::user("pass `source` with at least one chip, or name an existing `chip`")),
    }
}

// ------------------------------------------------------------------------
// Tools
// ------------------------------------------------------------------------

/// Chips that can be used in `.dbl` files.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChipList {
    /// Built-in chips, then the project's own chips.
    pub chips: Vec<ChipInfo>,
}

/// Lists the chips available to a circuit, with their pins in argument
/// order: NAND and the built-in devices, plus the project's own chips.
///
/// # Arguments
/// * `project` - Project name; omit to use the server's default project.
#[tool(read_only, idempotent, open_world = false)]
pub async fn list_chips(project: Option<String>, ws: State<Workspace>) -> Result<Json<ChipList>, ToolError> {
    let lib = ws.library(project.as_deref())?;
    let mut chips: Vec<&ChipDescription> = lib
        .iter()
        .filter(|c| c.chip_type.dev_pin().is_none() && !c.chip_type.is_bus())
        .collect();
    chips.sort_by_key(|c| (c.chip_type == ChipType::Custom, c.name.clone()));
    Ok(Json(ChipList {
        chips: chips.into_iter().map(chip_info).collect(),
    }))
}

/// Result of checking a `.dbl` source.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CheckResult {
    /// True when the source compiled.
    pub ok: bool,
    /// The chips defined by the source (when ok).
    pub chips: Vec<ChipInfo>,
    /// Problems found (when not ok).
    pub errors: Vec<SourceError>,
}

/// Checks a circuit written in the `.dbl` format (see the resource
/// `dbl://docs/format`) without saving it. Reports every error with its line
/// and a hint, or the pins of each chip defined.
///
/// # Arguments
/// * `source` - The `.dbl` text: one or more `chip ... end` blocks.
/// * `project` - Project whose chips the source may use; omit for the default.
#[tool(read_only, idempotent, open_world = false)]
pub async fn check_circuit(
    source: String,
    project: Option<String>,
    ws: State<Workspace>,
) -> Result<Json<CheckResult>, ToolError> {
    let lib = ws.library(project.as_deref())?;
    Ok(Json(match netlist::compile(&source, &lib) {
        Ok(chips) => CheckResult {
            ok: true,
            chips: chips.iter().map(chip_info).collect(),
            errors: Vec::new(),
        },
        Err(errors) => CheckResult {
            ok: false,
            chips: Vec::new(),
            errors: errors
                .into_iter()
                .map(|e| SourceError {
                    line: e.line,
                    message: e.message,
                })
                .collect(),
        },
    }))
}

/// Prints the full truth table of a combinational chip: every input
/// combination and the settled outputs (`0`/`1` for single bits, decimal and
/// binary for 4 bits, hex and decimal for wider pins, `?` for disconnected).
/// Limited to 9 input bits (512 rows); use verify_circuit with a rule for
/// larger chips.
///
/// # Arguments
/// * `source` - Optional `.dbl` text to compile first (not saved).
/// * `chip` - Chip to tabulate; defaults to the last chip of `source`.
/// * `project` - Project whose chips may be used; omit for the default.
#[tool(read_only, idempotent, open_world = false)]
pub async fn truth_table(
    source: Option<String>,
    chip: Option<String>,
    project: Option<String>,
    ws: State<Workspace>,
) -> Result<String, ToolError> {
    let mut lib = ws.library(project.as_deref())?;
    let c = compile_and_pick(&mut lib, source.as_deref(), chip.as_deref())?;
    let bits = analysis::input_bits(&c);
    if bits > TABLE_LIMIT_BITS.min(MAX_TABLE_BITS) {
        return Err(ToolError::user(format!(
            "{} has {bits} input bits ({} rows); the limit is {TABLE_LIMIT_BITS}. Use verify_circuit with a rule, or test_circuit with chosen cases",
            c.name,
            1u64 << bits
        )));
    }
    let rows = analysis::truth_table(&c, &lib).map_err(|e| ToolError::user(e.to_string()))?;
    let mut text = format!("{}\n{}", signature(&c), analysis::format_table(&c, &rows));
    if rows.iter().any(|r| !r.settled) {
        text.push_str("note: rows marked (unstable) never settled: the chip oscillates or depends on a CLOCK\n");
    }
    Ok(text)
}

/// One step of a test: inputs to apply and outputs expected after them.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct TestCase {
    /// Input values by pin name, as unsigned integers (1-bit pins: 0 or 1;
    /// 8 bits: 0..=255; 12 bits: 0..=4095; 16 bits: 0..=65535). Inputs not given keep their
    /// previous value (0 at the start).
    #[serde(default)]
    pub inputs: BTreeMap<String, u32>,
    /// Expected output values by pin name. Outputs not listed are reported
    /// but not checked.
    #[serde(default)]
    pub expect: BTreeMap<String, u32>,
    /// With `clock`: how many clock cycles this case runs before `expect` is
    /// checked (default 1). Lets one case run a program for a while.
    #[serde(default)]
    pub repeat: Option<u32>,
}

/// Outcome of one test case.
#[derive(Debug, Serialize, JsonSchema)]
pub struct CaseResult {
    /// Position of the case in the list (0-based).
    pub index: usize,
    /// True when every expected output matched.
    pub ok: bool,
    /// False if the outputs were still changing after 256 steps.
    pub settled: bool,
    /// All outputs (null when a bit is disconnected).
    pub outputs: BTreeMap<String, Option<u32>>,
    /// Human-readable differences.
    pub mismatches: Vec<String>,
}

/// Summary of a test run.
#[derive(Debug, Serialize, JsonSchema)]
pub struct TestReport {
    /// Chip tested.
    pub chip: String,
    /// Cases that passed.
    pub passed: usize,
    /// Cases that failed.
    pub failed: usize,
    /// Every failed case first, then up to 20 passing ones.
    pub results: Vec<CaseResult>,
    /// Passing cases left out of `results` (failures are never left out).
    pub omitted_passing: usize,
}

/// Runs test cases against a chip, in order, on one simulation: state carries
/// from case to case, so sequential circuits can be tested (CLOCK chips stay
/// low in tests; drive the clock from an input pin). For checking every
/// input combination of a combinational chip against a formula,
/// verify_circuit is simpler.
///
/// Each case: `{"inputs": {"A": 1, "B": 0}, "expect": {"Y": 1}}`. Values are
/// unsigned integers; inputs not given keep their previous value. The report
/// lists every failure, then up to 20 passing cases.
///
/// With `clock` set to the name of the clock input, each case is one whole
/// clock cycle: its inputs are applied while the clock is 0, then the clock
/// rises to 1 (registers take their inputs) and falls back to 0, and
/// `expect` is checked at the end. `repeat` runs that many cycles in one
/// case (the inputs stay as given), e.g. to let a CPU run a program. Do not
/// give the clock in `inputs` then.
///
/// # Arguments
/// * `cases` - Inputs to apply and outputs to expect, in order.
/// * `clock` - Optional clock input: each case becomes one or more full clock cycles.
/// * `source` - Optional `.dbl` text to compile first (not saved).
/// * `chip` - Chip to test; defaults to the last chip of `source`.
/// * `project` - Project whose chips may be used; omit for the default.
#[tool(read_only, idempotent, open_world = false)]
pub async fn test_circuit(
    cases: Vec<TestCase>,
    clock: Option<String>,
    source: Option<String>,
    chip: Option<String>,
    project: Option<String>,
    ws: State<Workspace>,
) -> Result<Json<TestReport>, ToolError> {
    if cases.is_empty() || cases.len() > MAX_CASES {
        return Err(ToolError::user(format!("give between 1 and {MAX_CASES} cases")));
    }
    let mut lib = ws.library(project.as_deref())?;
    let c = compile_and_pick(&mut lib, source.as_deref(), chip.as_deref())?;
    let mut sim = Simulator::build(&c, &lib, 1).map_err(|e| ToolError::user(e.to_string()))?;
    sim.steps_per_clock_transition = 0;

    let find = |pins: &[PinDescription], name: &str| pins.iter().position(|p| p.name.eq_ignore_ascii_case(name));
    let clock_pin = match clock.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(name) => match find(&c.input_pins, name) {
            Some(i) if c.input_pins.get(i).is_some_and(|p| p.bit_count.get() == 1) => Some(i),
            Some(_) => return Err(ToolError::user(format!("clock '{name}' must be a 1-bit input"))),
            None => {
                return Err(ToolError::user(format!(
                    "{} has no input '{name}' to use as the clock",
                    c.name
                )));
            }
        },
        None => None,
    };
    let cycles: u64 = cases.iter().map(|k| u64::from(k.repeat.unwrap_or(1).max(1))).sum();
    if clock_pin.is_some() && cycles > MAX_CYCLES {
        return Err(ToolError::user(format!(
            "the cases ask for {cycles} clock cycles; the limit is {MAX_CYCLES}"
        )));
    }
    let mut current = vec![0u32; c.input_pins.len()];
    let (mut passed, mut failed) = (0, 0);
    let (mut bad, mut good) = (Vec::new(), Vec::new());
    for (index, case) in cases.iter().enumerate() {
        if case.repeat.is_some() && clock_pin.is_none() {
            return Err(ToolError::user(format!(
                "case {index}: `repeat` needs `clock` (the input that clocks the chip)"
            )));
        }
        for (name, &value) in &case.inputs {
            let Some(i) = find(&c.input_pins, name) else {
                return Err(ToolError::user(format!(
                    "case {index}: {} has no input '{name}'",
                    c.name
                )));
            };
            if Some(i) == clock_pin {
                return Err(ToolError::user(format!(
                    "case {index}: '{name}' is the clock; with `clock` set, each case already runs a full cycle"
                )));
            }
            let width = c.input_pins.get(i).map_or(1, |p| p.bit_count.get());
            let max = (1u64 << width) - 1;
            if u64::from(value) > max {
                return Err(ToolError::user(format!(
                    "case {index}: input '{name}' has {width} bit(s); values go from 0 to {max}"
                )));
            }
            if let Some(slot) = current.get_mut(i) {
                *slot = value;
            }
        }
        for name in case.expect.keys() {
            if find(&c.output_pins, name).is_none() {
                return Err(ToolError::user(format!(
                    "case {index}: {} has no output '{name}'",
                    c.name
                )));
            }
        }
        let (outs, settled) = match clock_pin {
            None => analysis::evaluate(&mut sim, &c, &current),
            Some(ci) => {
                let mut all_settled = true;
                let mut last = Vec::new();
                for _ in 0..case.repeat.unwrap_or(1).max(1) {
                    for phase in [0, 1, 0] {
                        if let Some(slot) = current.get_mut(ci) {
                            *slot = phase;
                        }
                        let (outs, settled) = analysis::evaluate(&mut sim, &c, &current);
                        all_settled &= settled;
                        last = outs;
                    }
                }
                (last, all_settled)
            }
        };
        let mut outputs = BTreeMap::new();
        let mut mismatches = Vec::new();
        for (p, s) in c.output_pins.iter().zip(&outs) {
            let w = p.bit_count.get();
            let value = (!s.any_disconnected(w)).then(|| s.value(w));
            if let Some((_, &want)) = case.expect.iter().find(|(n, _)| n.eq_ignore_ascii_case(&p.name))
                && value != Some(want)
            {
                mismatches.push(format!(
                    "{}: expected {}, got {}",
                    p.name,
                    format_state(PinState::from_value(want, w), w),
                    format_state(*s, w)
                ));
            }
            outputs.insert(p.name.clone(), value);
        }
        let ok = mismatches.is_empty();
        let result = CaseResult {
            index,
            ok,
            settled,
            outputs,
            mismatches,
        };
        if ok {
            passed += 1;
            if good.len() < 20 {
                good.push(result);
            }
        } else {
            failed += 1;
            bad.push(result);
        }
    }
    let omitted_passing = passed - good.len();
    bad.extend(good);
    Ok(Json(TestReport {
        chip: c.name,
        passed,
        failed,
        results: bad,
        omitted_passing,
    }))
}

/// A combination that broke the rule.
#[derive(Debug, Serialize, JsonSchema)]
pub struct VerifyFailure {
    /// Every pin value (null for a disconnected output).
    pub values: BTreeMap<String, Option<i64>>,
    /// Which rule failed, with both sides evaluated.
    pub message: String,
}

/// Result of checking a rule over every input combination.
#[derive(Debug, Serialize, JsonSchema)]
pub struct VerifyResult {
    /// Chip checked.
    pub chip: String,
    /// Input combinations tried.
    pub combinations: usize,
    /// Combinations where every rule held.
    pub passed: usize,
    /// Combinations where a rule failed.
    pub failed: usize,
    /// Up to 20 example failures, spread over all the failing combinations.
    pub failures: Vec<VerifyFailure>,
    /// How many failures are in `failures` (the rest are left out).
    pub shown: usize,
}

/// Checks a combinational chip against a rule for EVERY input combination
/// (up to 20 input bits, 1 048 576 combinations) and reports only the
/// failures: the count, plus up to 20 examples spread over them. Much cheaper
/// than listing test cases.
///
/// The rule is an integer relation over pin names (unsigned values) with
/// `==`, `!=`, `<`, `<=`, `>`, `>=`; several rules can be separated by `;`.
/// Operators (C-like precedence): `+ - * / %`, `& | ^ ~ !`, `<< >>`,
/// parentheses; inside parentheses a comparison is 1 or 0. Functions:
/// `wrap(x, n)` (x mod 2^n), `bit(x, i)`, `bits(x, lo, n)`, `signed(x, n)`
/// (two's complement), `ones(x)` (count of 1 bits), `select(c, a, b)` (a if
/// c != 0, else b), `min`, `max`, `abs`. Numbers may be `0x` hex or `0b`
/// binary. Quote pin names with spaces: `"OUT 2"`.
///
/// Examples: `S + 256*COUT == X + Y + CIN` (adder), `Y == wrap(X + 1, 8)`
/// (incrementer), `OUT == select(SEL, B, A)` (mux), `Z == (R == 0)` (zero flag).
///
/// # Arguments
/// * `rule` - The rule(s) every combination must satisfy.
/// * `source` - Optional `.dbl` text to compile first (not saved).
/// * `chip` - Chip to check; defaults to the last chip of `source`.
/// * `project` - Project whose chips may be used; omit for the default.
#[tool(read_only, idempotent, open_world = false)]
pub async fn verify_circuit(
    rule: String,
    source: Option<String>,
    chip: Option<String>,
    project: Option<String>,
    ws: State<Workspace>,
) -> Result<Json<VerifyResult>, ToolError> {
    let mut lib = ws.library(project.as_deref())?;
    let c = compile_and_pick(&mut lib, source.as_deref(), chip.as_deref())?;
    let report = dbl_core::verify::verify(&c, &lib, &rule, 20).map_err(|e| ToolError::user(e.to_string()))?;
    let shown = report.failures.len();
    Ok(Json(VerifyResult {
        shown,
        chip: c.name,
        combinations: report.combinations,
        passed: report.passed,
        failed: report.failed,
        failures: report
            .failures
            .into_iter()
            .map(|f| VerifyFailure {
                values: f.values,
                message: f.message,
            })
            .collect(),
    }))
}

/// Result of saving a circuit.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveResult {
    /// Project the chips were saved into.
    pub project: String,
    /// Chips added to (or replaced in) the project library.
    pub saved: Vec<String>,
    /// The `.dbl` file written in the project's Circuits folder.
    pub file: String,
}

/// Saves a `.dbl` circuit into a project: its chips join the project library
/// (replacing chips with the same names), and the source is written to the
/// project's `Circuits/` folder, so the Digital Binary Logic app shows them
/// at once if it is open. Check and test the circuit first.
///
/// # Arguments
/// * `source` - The `.dbl` text.
/// * `file` - File name in Circuits/ (without .dbl); defaults to the first chip's name.
/// * `project` - Project name; omit for the server's default project.
#[tool(destructive, idempotent, open_world = false)]
pub async fn save_circuit(
    source: String,
    file: Option<String>,
    project: Option<String>,
    ws: State<Workspace>,
) -> Result<Json<SaveResult>, ToolError> {
    let dir = ws.require_project(project.as_deref())?;
    let _guard = ws.write_lock.lock().unwrap_or_else(|e| e.into_inner());
    let mut proj = ws.load(&dir)?;
    let chips = netlist::compile(&source, &proj.library).map_err(|e| ToolError::user(error_text(&e)))?;
    let base = file
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(|f| f.trim_end_matches(".dbl").to_string())
        .or_else(|| chips.first().map(|c| c.name.clone()))
        .unwrap_or_else(|| "circuit".into());
    let file_name = chip_file_name(&base).replace(".json", ".dbl");
    let circuits = dir.join("Circuits");
    std::fs::create_dir_all(&circuits).map_err(|e| {
        tracing::warn!(error = %e, "cannot create Circuits folder");
        ToolError::user("cannot create the Circuits folder")
    })?;
    std::fs::write(circuits.join(&file_name), &source).map_err(|e| {
        tracing::warn!(error = %e, "cannot write circuit file");
        ToolError::user("cannot write the circuit file")
    })?;
    let saved = proj.save_chips_from_file(chips, &base).map_err(|e| {
        tracing::warn!(error = %e, "cannot save chips");
        ToolError::user("cannot save the chips into the project")
    })?;
    let project = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    Ok(Json(SaveResult {
        project,
        saved,
        file: format!("Circuits/{file_name}"),
    }))
}

/// Returns a project chip as `.dbl` text (ready to edit and save again), or
/// the signature of a built-in chip.
///
/// # Arguments
/// * `name` - Chip name.
/// * `project` - Project name; omit for the server's default project.
#[tool(read_only, idempotent, open_world = false)]
pub async fn get_chip(name: String, project: Option<String>, ws: State<Workspace>) -> Result<String, ToolError> {
    let lib = ws.library(project.as_deref())?;
    let Some(c) = netlist::lookup_chip(&lib, &name) else {
        return Err(ToolError::user(format!("no chip named '{name}'; call list_chips")));
    };
    if c.chip_type == ChipType::Custom {
        Ok(netlist::to_text(c, &lib))
    } else {
        Ok(format!("built-in chip: {}", signature(c)))
    }
}

/// Deletes a chip from a project and removes it from every chip that uses it.
/// A `.dbl` file in Circuits/ that defines it brings it back when that file
/// changes.
///
/// # Arguments
/// * `name` - Chip name.
/// * `project` - Project name; omit for the server's default project.
#[tool(destructive, open_world = false)]
pub async fn delete_chip(name: String, project: Option<String>, ws: State<Workspace>) -> Result<String, ToolError> {
    let dir = ws.require_project(project.as_deref())?;
    let _guard = ws.write_lock.lock().unwrap_or_else(|e| e.into_inner());
    let mut proj = ws.load(&dir)?;
    if proj.library.is_builtin(&name) {
        return Err(ToolError::user(format!("{name} is a built-in chip")));
    }
    proj.delete_chip(&name)
        .map_err(|_| ToolError::user(format!("no project chip named '{name}'")))?;
    Ok(format!("deleted {name}"))
}

/// Projects on this machine.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ProjectList {
    /// Project names.
    pub projects: Vec<String>,
    /// The project used when a call names none, if any.
    pub default_project: Option<String>,
}

/// Lists the Digital Binary Logic projects.
#[tool(read_only, idempotent, open_world = false)]
pub async fn list_projects(ws: State<Workspace>) -> Json<ProjectList> {
    let default_project = ws
        .default_project
        .as_ref()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(str::to_string);
    Json(ProjectList {
        projects: Project::list(&ws.projects_dir),
        default_project,
    })
}

/// Creates an empty project.
///
/// # Arguments
/// * `name` - Project name (letters, digits, spaces; no slashes).
#[tool(idempotent = false, open_world = false)]
pub async fn create_project(name: String, ws: State<Workspace>) -> Result<String, ToolError> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err(ToolError::user(
            "use a plain name of up to 64 characters, without slashes",
        ));
    }
    let _guard = ws.write_lock.lock().unwrap_or_else(|e| e.into_inner());
    let p = Project::create(&ws.projects_dir, name).map_err(|e| {
        tracing::warn!(error = %e, "cannot create project");
        ToolError::user(if e.kind() == std::io::ErrorKind::AlreadyExists {
            "a project with this name already exists"
        } else {
            "cannot create the project"
        })
    })?;
    let _ = std::fs::create_dir_all(p.dir().join("Circuits"));
    Ok(format!("created project '{name}'"))
}

// ------------------------------------------------------------------------
// Resources and prompts
// ------------------------------------------------------------------------

/// Complete reference of the `.dbl` circuit format: values, the NAND gate,
/// syntax, built-in chips and workflow. Read this before writing circuits.
#[resource("dbl://docs/format", mime_type = "text/markdown")]
fn format_reference() -> String {
    FORMAT_DOC.to_string()
}

/// NOT, AND, OR, NOR, XOR, XNOR, MUX and DEMUX built from NAND.
#[resource("dbl://examples/gates", mime_type = "text/plain")]
fn example_gates() -> String {
    GATES.to_string()
}

/// Bitwise gates, multiplexers and zero tests on 4, 8 and 16 bits.
#[resource("dbl://examples/wide", mime_type = "text/plain")]
fn example_wide() -> String {
    include_str!("../../../examples/wide.dbl").to_string()
}

/// Adders (4/8/16 bits), incrementers and an 8-bit subtractor.
#[resource("dbl://examples/arithmetic", mime_type = "text/plain")]
fn example_arithmetic() -> String {
    include_str!("../../../examples/arithmetic.dbl").to_string()
}

/// Tested storage chips: SR and D latches, an edge-triggered flip-flop,
/// 1/4/8/16-bit registers and a 16-bit counter.
#[resource("dbl://examples/storage", mime_type = "text/plain")]
fn example_storage() -> String {
    include_str!("../../../examples/storage.dbl").to_string()
}

/// The B8 computer, built on the other examples: decoders, ALU, control
/// unit, processor, system and front panel.
#[resource("dbl://examples/b8", mime_type = "text/plain")]
fn example_b8() -> String {
    include_str!("../../../examples/b8.dbl").to_string()
}

/// Specification of B8, a small 8-bit front-panel computer: instruction set,
/// execution, panel, build plan and test programs.
#[resource("dbl://docs/b8", mime_type = "text/markdown")]
fn b8_spec() -> String {
    include_str!("../../../docs/B8.md").to_string()
}

/// Guides the model through designing, verifying and saving a chip.
///
/// # Arguments
/// * `goal` - What the chip should do.
#[prompt]
fn design_chip(goal: String) -> String {
    format!(
        "Design a chip for Digital Binary Logic, where NAND is the only gate.\n\
         Goal: {goal}\n\n\
         1. Read the resource dbl://docs/format, and the example libraries dbl://examples/gates, wide, arithmetic and storage.\n\
         2. Call list_chips to see what you can build from (the project may already have the example chips).\n\
         3. Write the circuit in .dbl. Prefer small helper chips you can test one by one.\n\
         4. Call check_circuit and fix every error.\n\
         5. Verify behaviour: truth_table for small chips, verify_circuit with a rule for larger combinational chips, test_circuit (with `clock`) for sequential chips.\n\
         6. When the results are right, call save_circuit and summarise the chip's pins and behaviour."
    )
}

/// The server, with every tool, resource and prompt registered.
pub fn builder(ws: Workspace) -> ServerBuilder {
    Server::builder("digital-binary-logic", env!("CARGO_PKG_VERSION"))
        .title("Digital Binary Logic")
        .instructions(
            "Design binary logic circuits from NAND gates for the Digital Binary Logic simulator \
             (pins of 1, 4, 8, 12 or 16 bits). Read dbl://docs/format first. Workflow: list_chips -> write .dbl -> \
             check_circuit -> truth_table / verify_circuit / test_circuit -> save_circuit. \
             Ready-made chips: dbl://examples/gates, wide, arithmetic, storage. A worked computer: dbl://docs/b8 and dbl://examples/b8.",
        )
        .state(ws)
        .tool::<list_chips>()
        .tool::<check_circuit>()
        .tool::<truth_table>()
        .tool::<test_circuit>()
        .tool::<verify_circuit>()
        .tool::<save_circuit>()
        .tool::<get_chip>()
        .tool::<delete_chip>()
        .tool::<list_projects>()
        .tool::<create_project>()
        .resource::<format_reference>()
        .resource::<example_gates>()
        .resource::<example_wide>()
        .resource::<example_arithmetic>()
        .resource::<example_storage>()
        .resource::<example_b8>()
        .resource::<b8_spec>()
        .prompt::<design_chip>()
}

/// Builds the server.
///
/// # Errors
///
/// Fails only if the tool definitions are invalid.
pub fn server(ws: Workspace) -> Result<Server, BuildError> {
    builder(ws).build()
}
