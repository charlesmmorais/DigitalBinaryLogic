//! The simulation engine.
//!
//! Digital Logic Sim walks the chip hierarchy every step. This engine
//! compiles the hierarchy once into a flat netlist instead:
//!
//! - Every pin of every chip, at any depth, becomes a node. A pin with one
//!   incoming wire is just another name for its source, so chip boundaries
//!   and plain wires vanish. A pin with several drivers becomes a *merge*
//!   that resolves them each step (disconnected bits give way; real
//!   conflicts pick OR or AND at random, as in the original).
//! - What is left is a list of operations: NAND gates, merges and the other
//!   built-ins, writing into one array of nets.
//! - The operations run in dependency order, so combinational logic settles
//!   in a single step. Feedback loops (latches, flip-flops) form strongly
//!   connected groups; inside a group the order is picked at random, and
//!   every 100 steps neighbouring members may swap, so races do not always
//!   resolve the same way.
//!
//! Edits from the editor change the stored description of the root chip and
//! mark the netlist dirty; [`Simulator::step`] (or [`Simulator::sync`])
//! recompiles it, carrying over every gate output and memory by its place in
//! the hierarchy, so latches keep their values.

use std::collections::HashMap;
use std::fmt;

use crate::bits::{PinState, nand};
use crate::builtins::{self, DISPLAY_PIXELS, MEMORY_SIZE, TERMINAL_COLS, TERMINAL_KEY_QUEUE, terminal};
use crate::chip_type::ChipType;
use crate::description::{
    BitCount, ChipDescription, PinAddress, PinColour, PinDescription, PinValueDisplayMode, SubChipDescription, Vec2,
    WireConnectionType, WireDescription,
};
use crate::library::ChipLibrary;

/// Deepest chip nesting accepted when building a simulation.
pub const MAX_NESTING: usize = 128;

/// Steps between random swaps inside feedback loops.
const REORDER_INTERVAL: u64 = 100;

/// Net 0 is never driven: it stands for every unconnected input.
const FLOATING_NET: u32 = 0;

const UNSET: u32 = u32::MAX;
const VISITING: u32 = u32::MAX - 1;

/// Error building a simulation from a description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// A subchip names a chip the library does not have.
    MissingChip(String),
    /// Chips are nested deeper than [`MAX_NESTING`] (or contain themselves).
    TooDeep(String),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::MissingChip(n) => write!(f, "chip '{n}' is not in the library"),
            BuildError::TooDeep(n) => write!(f, "chip '{n}' is nested too deeply (or contains itself)"),
        }
    }
}

impl std::error::Error for BuildError {}

/// A chip instance in the simulation (the root, or a subchip at any depth).
///
/// Refs stay valid until the next recompile (an edit followed by a step).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChipRef(u32);

/// One chip instance, kept so the editor can read pin states and memories.
#[derive(Clone, Debug)]
struct Instance {
    chip_type: ChipType,
    id: i32,
    children: Vec<u32>,
    /// `(pin id, net)`, inputs first.
    pins: Vec<(i32, u32)>,
    /// Index into `comps` for built-ins that have state or behaviour.
    comp: Option<u32>,
}

/// A built-in other than NAND.
#[derive(Clone, Debug)]
struct Comp {
    chip_type: ChipType,
    inputs: Vec<u32>,
    outputs: Vec<u32>,
    internal: Vec<u32>,
    key: u64,
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Nand { a: u32, b: u32, out: u32 },
    Merge { first: u32, count: u32, out: u32 },
    Comp(u32),
}

/// Small, fast PCG-style generator. Seedable, so runs can be reproduced.
#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn next_u32(&mut self) -> u32 {
        // PCG-XSH-RR
        let old = self.0;
        self.0 = old.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    fn bool(&mut self) -> bool {
        self.next_u32() & 1 == 1
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            ((self.next_u32() as u64 * n as u64) >> 32) as usize
        }
    }
}

fn mix_key(parent: u64, id: i32) -> u64 {
    // SplitMix64 finaliser over the parent key and the child id.
    let mut z = parent
        ^ (id as u32 as u64)
            .wrapping_add(0x9E37_79B9_7F4A_7C15)
            .wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

const ROOT_KEY: u64 = 0x5EED_0FD1_61A1;

/// Size counts of a compiled netlist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetlistStats {
    /// NAND gates.
    pub nands: usize,
    /// Pins with several drivers.
    pub merges: usize,
    /// Other built-ins with behaviour (memory, clock, displays...).
    pub builtins: usize,
    /// Nets (distinct signals).
    pub nets: usize,
    /// Operations inside feedback loops.
    pub in_loops: usize,
}

/// A running simulation of one chip and everything inside it.
#[derive(Clone, Debug)]
pub struct Simulator {
    /// The chip being simulated, as edited.
    root_desc: ChipDescription,
    /// Every chip the root uses, by upper-case name.
    defs: HashMap<String, ChipDescription>,
    dev_inputs: HashMap<i32, PinState>,
    dirty: bool,

    nets: Vec<PinState>,
    ops: Vec<Op>,
    merge_inputs: Vec<u32>,
    comps: Vec<Comp>,
    instances: Vec<Instance>,
    /// `(key, net)` of every gate and built-in output, to carry state over.
    out_keys: Vec<(u64, u32)>,
    /// `(start, len)` of each feedback loop inside `ops`.
    loops: Vec<(u32, u32)>,

    frame: u64,
    /// Simulation steps per clock half-period. 0 stops the clock (low).
    pub steps_per_clock_transition: u32,
    rng: Rng,
    keys_held: [bool; 128],
    /// Counts writes into built-in memories (RAM, displays, terminals), so
    /// the fingerprint need not hash their contents.
    mem_changes: u64,
}

impl Simulator {
    /// A simulation of an empty chip (no pins, no subchips).
    pub fn empty() -> Simulator {
        let mut sim = Simulator {
            root_desc: ChipDescription {
                dbl_version: String::new(),
                name: String::new(),
                name_location: Default::default(),
                chip_type: ChipType::Custom,
                size: Vec2::default(),
                colour: crate::description::Colour::rgb(0.0, 0.0, 0.0),
                input_pins: Vec::new(),
                output_pins: Vec::new(),
                sub_chips: Vec::new(),
                wires: Vec::new(),
                displays: Vec::new(),
            },
            defs: HashMap::new(),
            dev_inputs: HashMap::new(),
            dirty: false,
            nets: vec![PinState::DISCONNECTED],
            ops: Vec::new(),
            merge_inputs: Vec::new(),
            comps: Vec::new(),
            instances: Vec::new(),
            out_keys: Vec::new(),
            loops: Vec::new(),
            frame: 0,
            steps_per_clock_transition: 250,
            rng: Rng(0x853c_49e6_748f_ea9b),
            keys_held: [false; 128],
            mem_changes: 0,
        };
        // Cannot fail: the root has no subchips.
        let _ = sim.compile();
        sim
    }

    /// Builds a simulation of `desc`. The seed fixes every random choice
    /// (race outcomes, initial RAM contents), so equal seeds give equal runs.
    pub fn build(desc: &ChipDescription, library: &ChipLibrary, seed: u64) -> Result<Simulator, BuildError> {
        let mut sim = Simulator::empty();
        sim.rng = Rng(seed ^ 0x853c_49e6_748f_ea9b);
        sim.root_desc = desc.clone();
        sim.root_desc.chip_type = ChipType::Custom;
        for s in &desc.sub_chips {
            collect_defs(&s.name, library, &mut sim.defs, 0)?;
        }
        sim.compile()?;
        Ok(sim)
    }

    // ---------------------------------------------------------------------
    // Editing (applied to the root chip, the one being edited)
    // ---------------------------------------------------------------------

    /// Adds a subchip to the root chip.
    pub fn add_subchip(
        &mut self,
        desc: &ChipDescription,
        library: &ChipLibrary,
        id: i32,
        internal_data: Option<&[u32]>,
    ) -> Result<(), BuildError> {
        let mut defs = self.defs.clone();
        defs.insert(desc.name.to_ascii_uppercase(), desc.clone());
        for s in &desc.sub_chips {
            collect_defs(&s.name, library, &mut defs, 1)?;
        }
        self.defs = defs;
        self.root_desc.sub_chips.push(SubChipDescription {
            name: desc.name.clone(),
            id,
            label: String::new(),
            position: Vec2::default(),
            rotation: 0,
            output_pin_colour_info: Vec::new(),
            internal_data: internal_data.map(<[u32]>::to_vec),
        });
        self.dirty = true;
        Ok(())
    }

    /// Removes a subchip of the root chip, along with any wire touching it.
    pub fn remove_subchip(&mut self, id: i32) {
        self.root_desc.sub_chips.retain(|s| s.id != id);
        self.root_desc
            .wires
            .retain(|w| w.source_pin_address.owner != id && w.target_pin_address.owner != id);
        self.dirty = true;
    }

    /// Adds a wire inside the root chip.
    pub fn add_connection(&mut self, source: PinAddress, target: PinAddress) {
        self.root_desc.wires.push(WireDescription {
            source_pin_address: source,
            target_pin_address: target,
            connection_type: WireConnectionType::ToPins,
            connected_wire_index: -1,
            connected_wire_segment_index: -1,
            points: Vec::new(),
        });
        self.dirty = true;
    }

    /// Removes one wire inside the root chip.
    pub fn remove_connection(&mut self, source: PinAddress, target: PinAddress) {
        if let Some(i) = self
            .root_desc
            .wires
            .iter()
            .position(|w| w.source_pin_address == source && w.target_pin_address == target)
        {
            self.root_desc.wires.remove(i);
            self.dirty = true;
        }
    }

    /// Adds a dev pin to the root chip.
    pub fn add_dev_pin(&mut self, id: i32, is_input: bool) {
        let pin = PinDescription {
            name: String::new(),
            id,
            position: Vec2::default(),
            bit_count: BitCount::B1,
            colour: PinColour::Red,
            value_display_mode: PinValueDisplayMode::Unsigned,
        };
        if is_input {
            self.root_desc.input_pins.push(pin);
        } else {
            self.root_desc.output_pins.push(pin);
        }
        self.dirty = true;
    }

    /// Removes a dev pin from the root chip, along with its wires.
    pub fn remove_dev_pin(&mut self, id: i32) {
        self.root_desc.input_pins.retain(|p| p.id != id);
        self.root_desc.output_pins.retain(|p| p.id != id);
        self.root_desc
            .wires
            .retain(|w| w.source_pin_address.owner != id && w.target_pin_address.owner != id);
        self.dev_inputs.remove(&id);
        self.dirty = true;
    }

    /// Replaces the saved data of a root subchip (ROM contents, key, pulse width).
    pub fn set_internal_data(&mut self, id: i32, data: &[u32]) {
        if let Some(s) = self.root_desc.sub_chips.iter_mut().find(|s| s.id == id) {
            s.internal_data = Some(data.to_vec());
        }
        let comp = self
            .instances
            .first()
            .and_then(|r| r.children.iter().find(|&&c| self.instances[c as usize].id == id))
            .and_then(|&c| self.instances[c as usize].comp);
        if let Some(c) = comp
            && let Some(comp) = self.comps.get_mut(c as usize)
        {
            load_internal(&mut comp.internal, comp.chip_type, data);
            self.mem_changes += 1;
        }
    }

    /// True if an edit is waiting to be compiled.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Compiles pending edits now (otherwise the next [`Simulator::step`]
    /// does). Call it while paused so new chips show their pins.
    pub fn sync(&mut self) {
        if self.dirty {
            // A chip missing from the library cannot appear here: add_subchip
            // checked it. On error the old netlist stays.
            let _ = self.compile();
        }
    }

    // ---------------------------------------------------------------------
    // Inputs and state queries
    // ---------------------------------------------------------------------

    /// Sets a player-controlled input pin of the root chip.
    pub fn set_dev_input(&mut self, id: i32, state: PinState) {
        self.dev_inputs.insert(id, state);
        if let Some(root) = self.instances.first()
            && let Some(&(_, net)) = root.pins.iter().find(|(p, _)| *p == id)
            && net != FLOATING_NET
            && self.root_desc.input_pins.iter().any(|p| p.id == id)
            && let Some(n) = self.nets.get_mut(net as usize)
        {
            *n = state;
        }
    }

    /// Marks a keyboard key (ASCII, upper case) as held or released.
    pub fn set_key(&mut self, key: char, held: bool) {
        if let Some(k) = self.keys_held.get_mut(key.to_ascii_uppercase() as usize) {
            *k = held;
        }
    }

    /// Presses or releases a BUTTON chip (anywhere in the hierarchy).
    /// Does nothing if `chip` is not a button.
    pub fn set_button(&mut self, chip: ChipRef, held: bool) {
        if let Some(c) = self.comp_mut(chip, ChipType::Button)
            && let Some(v) = c.internal.first_mut()
        {
            *v = u32::from(held);
        }
    }

    /// Queues a typed byte on a TERMINAL chip. Returns false if the chip is
    /// not a terminal or its queue is full.
    pub fn type_into_terminal(&mut self, chip: ChipRef, byte: u8) -> bool {
        let Some(c) = self.comp_mut(chip, ChipType::Terminal) else {
            return false;
        };
        let count = c.internal.get(terminal::KEY_COUNT).copied().unwrap_or(0) as usize;
        if count >= TERMINAL_KEY_QUEUE {
            return false;
        }
        if let Some(slot) = c.internal.get_mut(terminal::KEYS + count) {
            *slot = u32::from(byte);
        }
        if let Some(n) = c.internal.get_mut(terminal::KEY_COUNT) {
            *n = count as u32 + 1;
        }
        self.mem_changes += 1;
        true
    }

    fn comp_mut(&mut self, chip: ChipRef, t: ChipType) -> Option<&mut Comp> {
        let c = self.instances.get(chip.0 as usize)?.comp?;
        self.comps.get_mut(c as usize).filter(|c| c.chip_type == t)
    }

    /// The root chip.
    pub fn root(&self) -> ChipRef {
        ChipRef(0)
    }

    /// Subchip `id` of `chip`.
    pub fn child(&self, chip: ChipRef, id: i32) -> Option<ChipRef> {
        let c = self.instances.get(chip.0 as usize)?;
        c.children
            .iter()
            .copied()
            .find(|&s| self.instances[s as usize].id == id)
            .map(ChipRef)
    }

    /// Follows a path of subchip ids down from the root.
    pub fn chip_at(&self, path: &[i32]) -> Option<ChipRef> {
        path.iter().try_fold(self.root(), |c, &id| self.child(c, id))
    }

    /// State of a pin addressed inside `chip`: a subchip's pin, or one of the
    /// chip's own pins.
    pub fn pin_state(&self, chip: ChipRef, address: PinAddress) -> Option<PinState> {
        let c = self.instances.get(chip.0 as usize)?;
        let net = match self.child(chip, address.owner) {
            Some(sub) => {
                self.instances[sub.0 as usize]
                    .pins
                    .iter()
                    .find(|(p, _)| *p == address.pin)?
                    .1
            }
            None => c.pins.iter().find(|(p, _)| *p == address.owner)?.1,
        };
        self.nets.get(net as usize).copied()
    }

    /// States of a chip's own pins, by pin id.
    pub fn own_pins(&self, chip: ChipRef) -> impl Iterator<Item = (i32, PinState)> + '_ {
        self.instances
            .get(chip.0 as usize)
            .into_iter()
            .flat_map(|c| c.pins.iter())
            .map(|&(id, net)| (id, self.nets.get(net as usize).copied().unwrap_or_default()))
    }

    /// Internal memory of a chip (display buffers, RAM, ROM...).
    pub fn internal(&self, chip: ChipRef) -> &[u32] {
        self.instances
            .get(chip.0 as usize)
            .and_then(|c| c.comp)
            .and_then(|c| self.comps.get(c as usize))
            .map_or(&[], |c| &c.internal)
    }

    /// Kind of a chip.
    pub fn chip_type(&self, chip: ChipRef) -> Option<ChipType> {
        self.instances.get(chip.0 as usize).map(|c| c.chip_type)
    }

    /// A fingerprint of every net and memory in the simulation. It changes
    /// whenever anything anywhere changes, so equal fingerprints on
    /// consecutive steps mean the whole circuit has settled.
    pub fn fingerprint(&self) -> u64 {
        // FNV-1a over net states and the count of memory writes.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        for n in &self.nets {
            mix(u64::from(n.to_word()));
        }
        mix(self.mem_changes);
        h
    }

    /// Number of steps run so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Size of the compiled netlist.
    pub fn stats(&self) -> NetlistStats {
        let mut s = NetlistStats {
            nets: self.nets.len(),
            in_loops: self.loops.iter().map(|l| l.1 as usize).sum(),
            ..NetlistStats::default()
        };
        for op in &self.ops {
            match op {
                Op::Nand { .. } => s.nands += 1,
                Op::Merge { .. } => s.merges += 1,
                Op::Comp(_) => s.builtins += 1,
            }
        }
        s
    }

    // ---------------------------------------------------------------------
    // Stepping
    // ---------------------------------------------------------------------

    /// Runs one simulation step.
    pub fn step(&mut self) {
        self.sync();
        self.frame += 1;
        if self.frame.is_multiple_of(REORDER_INTERVAL) {
            self.reorder_loops();
        }
        let n = u64::from(self.steps_per_clock_transition);
        let clock = n != 0 && (self.frame / n) % 2 == 1;
        let Simulator {
            nets,
            ops,
            merge_inputs,
            comps,
            rng,
            keys_held,
            mem_changes,
            ..
        } = self;
        let get = |nets: &[PinState], i: u32| nets.get(i as usize).copied().unwrap_or(PinState::DISCONNECTED);
        for op in ops.iter() {
            match *op {
                Op::Nand { a, b, out } => {
                    let v = nand(get(nets, a), get(nets, b));
                    if let Some(o) = nets.get_mut(out as usize) {
                        *o = v;
                    }
                }
                Op::Merge { first, count, out } => {
                    let mut srcs = merge_inputs.iter().skip(first as usize).take(count as usize);
                    let mut v = srcs.next().map_or(PinState::DISCONNECTED, |&i| get(nets, i));
                    for &i in srcs {
                        v = v.resolve(get(nets, i), rng.bool());
                    }
                    if let Some(o) = nets.get_mut(out as usize) {
                        *o = v;
                    }
                }
                Op::Comp(c) => {
                    if let Some(c) = comps.get_mut(c as usize)
                        && process_comp(c, nets, clock, keys_held)
                    {
                        *mem_changes += 1;
                    }
                }
            }
        }
    }

    fn reorder_loops(&mut self) {
        for i in 0..self.loops.len() {
            let (start, len) = self.loops[i];
            if len >= 2 && self.rng.bool() {
                let j = start as usize + self.rng.below(len as usize - 1);
                self.ops.swap(j, j + 1);
            }
        }
    }

    // ---------------------------------------------------------------------
    // Compiling
    // ---------------------------------------------------------------------

    fn compile(&mut self) -> Result<(), BuildError> {
        let mut f = Flattener {
            nets_len: 1, // net 0 floats
            ..Flattener::default()
        };
        let root_desc = self.root_desc.clone();
        f.flatten_root(&root_desc, &self.defs, &mut self.rng)?;
        let compiled = f.finish(&mut self.rng);

        // Carry state over from the previous netlist, by hierarchy position.
        let mut nets = vec![PinState::LOW; compiled.nets_len];
        if let Some(n) = nets.first_mut() {
            *n = PinState::DISCONNECTED;
        }
        let old_outputs: HashMap<u64, PinState> = self
            .out_keys
            .iter()
            .filter_map(|&(k, net)| self.nets.get(net as usize).map(|&v| (k, v)))
            .collect();
        for &(k, net) in &compiled.out_keys {
            if let Some(&v) = old_outputs.get(&k)
                && let Some(n) = nets.get_mut(net as usize)
            {
                *n = v;
            }
        }
        let mut old_comps: HashMap<u64, Comp> = std::mem::take(&mut self.comps)
            .into_iter()
            .map(|c| (c.key, c))
            .collect();
        let mut comps = compiled.comps;
        for c in &mut comps {
            if let Some(old) = old_comps.remove(&c.key)
                && old.chip_type == c.chip_type
                && old.internal.len() == c.internal.len()
                && !c.chip_type.is_rom()
            {
                c.internal = old.internal;
            }
        }
        if let Some(root) = compiled.instances.first() {
            for p in &self.root_desc.input_pins {
                if let Some(&(_, net)) = root.pins.iter().find(|(id, _)| *id == p.id)
                    && let Some(n) = nets.get_mut(net as usize)
                    && net != FLOATING_NET
                {
                    *n = self.dev_inputs.get(&p.id).copied().unwrap_or(PinState::LOW);
                }
            }
        }

        self.nets = nets;
        self.ops = compiled.ops;
        self.merge_inputs = compiled.merge_inputs;
        self.comps = comps;
        self.instances = compiled.instances;
        self.out_keys = compiled.out_keys;
        self.loops = compiled.loops;
        self.dirty = false;
        Ok(())
    }
}

fn collect_defs(
    name: &str,
    library: &ChipLibrary,
    defs: &mut HashMap<String, ChipDescription>,
    depth: usize,
) -> Result<(), BuildError> {
    if depth > MAX_NESTING {
        return Err(BuildError::TooDeep(name.to_string()));
    }
    let key = name.to_ascii_uppercase();
    if defs.contains_key(&key) {
        return Ok(());
    }
    let desc = library
        .get(name)
        .ok_or_else(|| BuildError::MissingChip(name.to_string()))?;
    defs.insert(key, desc.clone());
    for s in &desc.sub_chips {
        collect_defs(&s.name, library, defs, depth + 1)?;
    }
    Ok(())
}

/// Copies saved data into a built-in's memory, keeping its length.
fn load_internal(internal: &mut [u32], t: ChipType, data: &[u32]) {
    let max = if t.is_rom() {
        builtins::rom_word_max(t)
    } else {
        u32::MAX
    };
    for (dst, src) in internal.iter_mut().zip(data) {
        *dst = (*src).min(max);
    }
}

/// Memory a built-in starts with.
fn initial_internal(t: ChipType, data: Option<&[u32]>, rng: &mut Rng) -> Vec<u32> {
    match t {
        ChipType::Ram64K => {
            // Memory powers up holding random bytes, as in the original.
            let mut v: Vec<u32> = (0..MEMORY_SIZE).map(|_| rng.next_u32() & 0xFF).collect();
            v.push(0);
            return v;
        }
        ChipType::DisplayRgb => return vec![0; DISPLAY_PIXELS * 2 + 1],
        ChipType::Terminal => return vec![0; terminal::LEN],
        ChipType::Button => return vec![0],
        _ => {}
    }
    if let Some(size) = builtins::rom_size(t) {
        let mut v = vec![0; size];
        if let Some(d) = data {
            load_internal(&mut v, t, d);
        }
        return v;
    }
    match (data, builtins::default_internal_data(t)) {
        (Some(d), Some(mut def)) => {
            // Keep the expected length even if the saved data is short or long.
            for (dst, src) in def.iter_mut().zip(d) {
                *dst = *src;
            }
            def
        }
        (Some(d), None) => d.to_vec(),
        (None, Some(def)) => def,
        (None, None) => Vec::new(),
    }
}

/// True for built-ins that need to run each step.
const fn has_behaviour(t: ChipType) -> bool {
    !matches!(
        t,
        ChipType::Custom
            | ChipType::Nand
            | ChipType::SevenSegmentDisplay
            | ChipType::DisplayLed
            | ChipType::In1Bit
            | ChipType::In4Bit
            | ChipType::In8Bit
            | ChipType::In12Bit
            | ChipType::In16Bit
            | ChipType::Out1Bit
            | ChipType::Out4Bit
            | ChipType::Out8Bit
            | ChipType::Out12Bit
            | ChipType::Out16Bit
    ) && !t.is_bus()
}

// -------------------------------------------------------------------------
// Flattening
// -------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct Node {
    /// Net driven here by a gate, built-in or the player.
    fixed: Option<u32>,
    sources: Vec<u32>,
}

#[derive(Clone, Debug)]
enum PrimInputs {
    Nand(u32, u32),
    Comp(Vec<u32>),
}

#[derive(Clone, Debug)]
struct Prim {
    chip_type: ChipType,
    inputs: PrimInputs,
    outputs: Vec<u32>,
    internal: Vec<u32>,
    key: u64,
    instance: u32,
}

struct InstancePins {
    /// `(pin id, node)`, inputs first.
    pins: Vec<(i32, u32)>,
}

#[derive(Default)]
struct Flattener {
    nodes: Vec<Node>,
    nets_len: usize,
    prims: Vec<Prim>,
    instances: Vec<Instance>,
    instance_pins: Vec<InstancePins>,
    out_keys: Vec<(u64, u32)>,
}

struct Compiled {
    nets_len: usize,
    ops: Vec<Op>,
    merge_inputs: Vec<u32>,
    comps: Vec<Comp>,
    instances: Vec<Instance>,
    out_keys: Vec<(u64, u32)>,
    loops: Vec<(u32, u32)>,
}

impl Flattener {
    fn new_net(&mut self) -> u32 {
        let n = self.nets_len as u32;
        self.nets_len += 1;
        n
    }

    fn new_node(&mut self, fixed: Option<u32>) -> u32 {
        self.nodes.push(Node {
            fixed,
            sources: Vec::new(),
        });
        (self.nodes.len() - 1) as u32
    }

    fn flatten_root(
        &mut self,
        desc: &ChipDescription,
        defs: &HashMap<String, ChipDescription>,
        rng: &mut Rng,
    ) -> Result<(), BuildError> {
        self.instances.push(Instance {
            chip_type: ChipType::Custom,
            id: -1,
            children: Vec::new(),
            pins: Vec::new(),
            comp: None,
        });
        self.instance_pins.push(InstancePins { pins: Vec::new() });
        let mut pins = Vec::new();
        for p in &desc.input_pins {
            let net = self.new_net();
            pins.push((p.id, self.new_node(Some(net))));
        }
        for p in &desc.output_pins {
            pins.push((p.id, self.new_node(None)));
        }
        if let Some(ip) = self.instance_pins.first_mut() {
            ip.pins = pins;
        }
        self.flatten_body(0, desc, defs, ROOT_KEY, 0, rng)
    }

    /// Builds the subchips and wires of the custom chip `inst`.
    fn flatten_body(
        &mut self,
        inst: u32,
        desc: &ChipDescription,
        defs: &HashMap<String, ChipDescription>,
        key: u64,
        depth: usize,
        rng: &mut Rng,
    ) -> Result<(), BuildError> {
        if depth > MAX_NESTING {
            return Err(BuildError::TooDeep(desc.name.clone()));
        }
        let mut children = Vec::with_capacity(desc.sub_chips.len());
        for s in &desc.sub_chips {
            let sub = defs
                .get(&s.name.to_ascii_uppercase())
                .ok_or_else(|| BuildError::MissingChip(s.name.clone()))?;
            let child = self.flatten_instance(sub, s, defs, mix_key(key, s.id), depth + 1, rng)?;
            children.push(child);
        }
        if let Some(i) = self.instances.get_mut(inst as usize) {
            i.children = children.clone();
        }
        for w in &desc.wires {
            // A missing pin happens when a chip was edited after being used
            // elsewhere: the wire is ignored, as in the original.
            let (Some(src), Some(dst)) = (
                self.find_node(inst, &children, w.source_pin_address),
                self.find_node(inst, &children, w.target_pin_address),
            ) else {
                continue;
            };
            if let Some(n) = self.nodes.get_mut(dst as usize) {
                n.sources.push(src);
            }
        }
        Ok(())
    }

    fn find_node(&self, inst: u32, children: &[u32], address: PinAddress) -> Option<u32> {
        for &c in children {
            if self.instances.get(c as usize)?.id == address.owner {
                let pins = &self.instance_pins.get(c as usize)?.pins;
                return pins.iter().find(|(id, _)| *id == address.pin).map(|&(_, n)| n);
            }
        }
        let pins = &self.instance_pins.get(inst as usize)?.pins;
        pins.iter().find(|(id, _)| *id == address.owner).map(|&(_, n)| n)
    }

    fn flatten_instance(
        &mut self,
        desc: &ChipDescription,
        sub: &SubChipDescription,
        defs: &HashMap<String, ChipDescription>,
        key: u64,
        depth: usize,
        rng: &mut Rng,
    ) -> Result<u32, BuildError> {
        let inst = self.instances.len() as u32;
        self.instances.push(Instance {
            chip_type: desc.chip_type,
            id: sub.id,
            children: Vec::new(),
            pins: Vec::new(),
            comp: None,
        });
        self.instance_pins.push(InstancePins { pins: Vec::new() });
        let t = desc.chip_type;

        let mut pins = Vec::with_capacity(desc.input_pins.len() + desc.output_pins.len());
        let mut in_nodes = Vec::with_capacity(desc.input_pins.len());
        for p in &desc.input_pins {
            let n = self.new_node(None);
            in_nodes.push(n);
            pins.push((p.id, n));
        }
        let mut out_nets = Vec::with_capacity(desc.output_pins.len());
        for (i, p) in desc.output_pins.iter().enumerate() {
            let n = if t == ChipType::Custom {
                self.new_node(None)
            } else if t.is_bus_origin() {
                // A bus origin is a plain wire from its hidden input.
                let n = self.new_node(None);
                if let (Some(&src), Some(node)) = (in_nodes.first(), self.nodes.get_mut(n as usize)) {
                    node.sources.push(src);
                }
                n
            } else {
                let net = self.new_net();
                out_nets.push(net);
                self.out_keys.push((mix_key(key, i as i32), net));
                self.new_node(Some(net))
            };
            pins.push((p.id, n));
        }
        if let Some(ip) = self.instance_pins.get_mut(inst as usize) {
            ip.pins = pins;
        }

        if t == ChipType::Custom {
            self.flatten_body(inst, desc, defs, key, depth, rng)?;
        } else if t == ChipType::Nand {
            let a = in_nodes.first().copied().unwrap_or(u32::MAX);
            let b = in_nodes.get(1).copied().unwrap_or(u32::MAX);
            self.prims.push(Prim {
                chip_type: t,
                inputs: PrimInputs::Nand(a, b),
                outputs: out_nets,
                internal: Vec::new(),
                key,
                instance: inst,
            });
        } else if has_behaviour(t) {
            let internal = initial_internal(t, sub.internal_data.as_deref(), rng);
            self.prims.push(Prim {
                chip_type: t,
                inputs: PrimInputs::Comp(in_nodes),
                outputs: out_nets,
                internal,
                key,
                instance: inst,
            });
        }
        Ok(inst)
    }

    /// The net a node carries, creating merges for pins with several drivers.
    fn resolve(&mut self, start: u32, resolved: &mut [u32], merges: &mut Vec<(Vec<u32>, u32)>) -> u32 {
        let mut chain = Vec::new();
        let mut n = start;
        let net = loop {
            let Some(state) = resolved.get(n as usize).copied() else {
                break FLOATING_NET;
            };
            if state == VISITING {
                // A loop made only of wires: nothing drives it.
                break FLOATING_NET;
            }
            if state != UNSET {
                break state;
            }
            let Some(node) = self.nodes.get(n as usize) else {
                break FLOATING_NET;
            };
            if let Some(net) = node.fixed {
                break net;
            }
            match node.sources.len() {
                0 => break FLOATING_NET,
                1 => {
                    let next = node.sources.first().copied().unwrap_or(u32::MAX);
                    if let Some(r) = resolved.get_mut(n as usize) {
                        *r = VISITING;
                    }
                    chain.push(n);
                    n = next;
                }
                _ => {
                    let sources = node.sources.clone();
                    if let Some(r) = resolved.get_mut(n as usize) {
                        *r = VISITING;
                    }
                    chain.push(n);
                    let mut inputs: Vec<u32> = Vec::with_capacity(sources.len());
                    for s in sources {
                        let net = self.resolve(s, resolved, merges);
                        if net != FLOATING_NET && !inputs.contains(&net) {
                            inputs.push(net);
                        }
                    }
                    break match inputs.as_slice() {
                        [] => FLOATING_NET,
                        [one] => *one,
                        _ => {
                            let out = self.new_net();
                            merges.push((inputs, out));
                            out
                        }
                    };
                }
            }
        };
        for c in chain {
            if let Some(r) = resolved.get_mut(c as usize) {
                *r = net;
            }
        }
        if let Some(r) = resolved.get_mut(start as usize)
            && *r == UNSET
        {
            *r = net;
        }
        net
    }

    fn finish(mut self, rng: &mut Rng) -> Compiled {
        let mut resolved = vec![UNSET; self.nodes.len()];
        let mut merges: Vec<(Vec<u32>, u32)> = Vec::new();

        // Instance pins.
        let instance_pins = std::mem::take(&mut self.instance_pins);
        for (i, ip) in instance_pins.iter().enumerate() {
            let pins: Vec<(i32, u32)> = ip
                .pins
                .iter()
                .map(|&(id, node)| (id, self.resolve(node, &mut resolved, &mut merges)))
                .collect();
            if let Some(inst) = self.instances.get_mut(i) {
                inst.pins = pins;
            }
        }

        // Operations.
        let prims = std::mem::take(&mut self.prims);
        let mut ops = Vec::with_capacity(prims.len() + merges.len());
        let mut comps = Vec::new();
        for p in prims {
            let mut res = |n: u32| {
                if n == u32::MAX {
                    FLOATING_NET
                } else {
                    self.resolve(n, &mut resolved, &mut merges)
                }
            };
            match p.inputs {
                PrimInputs::Nand(a, b) => {
                    let (a, b) = (res(a), res(b));
                    if let Some(&out) = p.outputs.first() {
                        ops.push(Op::Nand { a, b, out });
                    }
                }
                PrimInputs::Comp(nodes) => {
                    let inputs: Vec<u32> = nodes.into_iter().map(res).collect();
                    let c = comps.len() as u32;
                    if let Some(inst) = self.instances.get_mut(p.instance as usize) {
                        inst.comp = Some(c);
                    }
                    comps.push(Comp {
                        chip_type: p.chip_type,
                        inputs,
                        outputs: p.outputs,
                        internal: p.internal,
                        key: p.key,
                    });
                    ops.push(Op::Comp(c));
                }
            }
        }
        let mut merge_inputs = Vec::new();
        for (inputs, out) in merges {
            ops.push(Op::Merge {
                first: merge_inputs.len() as u32,
                count: inputs.len() as u32,
                out,
            });
            merge_inputs.extend(inputs);
        }

        let (ops, loops) = order_ops(ops, &merge_inputs, &comps, self.nets_len, rng);
        Compiled {
            nets_len: self.nets_len,
            ops,
            merge_inputs,
            comps,
            instances: self.instances,
            out_keys: self.out_keys,
            loops,
        }
    }
}

// -------------------------------------------------------------------------
// Ordering
// -------------------------------------------------------------------------

fn op_reads(op: &Op, merge_inputs: &[u32], comps: &[Comp], f: &mut impl FnMut(u32)) {
    match *op {
        Op::Nand { a, b, .. } => {
            f(a);
            f(b);
        }
        Op::Merge { first, count, .. } => {
            for &n in merge_inputs.iter().skip(first as usize).take(count as usize) {
                f(n);
            }
        }
        Op::Comp(c) => {
            if let Some(c) = comps.get(c as usize) {
                for &n in &c.inputs {
                    f(n);
                }
            }
        }
    }
}

fn op_writes(op: &Op, comps: &[Comp], f: &mut impl FnMut(u32)) {
    match *op {
        Op::Nand { out, .. } | Op::Merge { out, .. } => f(out),
        Op::Comp(c) => {
            if let Some(c) = comps.get(c as usize) {
                for &n in &c.outputs {
                    f(n);
                }
            }
        }
    }
}

/// Puts the operations in dependency order. Returns the order and the
/// `(start, len)` of each feedback loop in it.
fn order_ops(
    ops: Vec<Op>,
    merge_inputs: &[u32],
    comps: &[Comp],
    nets_len: usize,
    rng: &mut Rng,
) -> (Vec<Op>, Vec<(u32, u32)>) {
    let n = ops.len();
    let mut writer = vec![u32::MAX; nets_len];
    for (i, op) in ops.iter().enumerate() {
        op_writes(op, comps, &mut |net| {
            if let Some(w) = writer.get_mut(net as usize) {
                *w = i as u32;
            }
        });
    }
    // Successor lists (writer → reader) in compressed form.
    let mut count = vec![0u32; n + 1];
    for op in &ops {
        op_reads(op, merge_inputs, comps, &mut |net| {
            if let Some(&w) = writer.get(net as usize)
                && w != u32::MAX
                && let Some(c) = count.get_mut(w as usize)
            {
                *c += 1;
            }
        });
    }
    let mut start = vec![0u32; n + 1];
    for i in 0..n {
        start[i + 1] = start[i] + count[i];
    }
    let mut fill = start.clone();
    let mut succ = vec![0u32; start[n] as usize];
    for (r, op) in ops.iter().enumerate() {
        op_reads(op, merge_inputs, comps, &mut |net| {
            if let Some(&w) = writer.get(net as usize)
                && w != u32::MAX
                && let Some(slot) = fill.get_mut(w as usize)
            {
                if let Some(s) = succ.get_mut(*slot as usize) {
                    *s = r as u32;
                }
                *slot += 1;
            }
        });
    }
    let succs = |v: usize| -> &[u32] {
        let (a, b) = (start[v] as usize, start[v + 1] as usize);
        succ.get(a..b).unwrap_or(&[])
    };

    let sccs = tarjan(n, &succs);
    // Tarjan emits components sinks first: reverse for dependency order.
    let mut comp_of = vec![0u32; n];
    for (ci, members) in sccs.iter().enumerate() {
        for &v in members {
            comp_of[v as usize] = ci as u32;
        }
    }
    let mut order = Vec::with_capacity(n);
    let mut loops = Vec::new();
    let mut placed = vec![false; n];
    // Ops fed by a net from outside their loop (or by nothing, or a player input).
    let mut entry = vec![false; n];
    for (v, op) in ops.iter().enumerate() {
        op_reads(op, merge_inputs, comps, &mut |net| {
            let w = writer.get(net as usize).copied().unwrap_or(u32::MAX);
            if (w == u32::MAX || comp_of.get(w as usize) != comp_of.get(v))
                && let Some(e) = entry.get_mut(v)
            {
                *e = true;
            }
        });
    }
    for (ci, members) in sccs.iter().enumerate().rev() {
        if members.len() == 1 {
            order.extend(members.iter().copied());
            continue;
        }
        // Inside a loop: depth-first from the members fed from outside it
        // (in random order), each placed after everything it feeds has been
        // visited, then the list reversed. Only real feedback edges (inside
        // latches, around registers) point backwards, so the logic between
        // latches still runs in order and settles in one step.
        let first = order.len();
        let mut roots: Vec<u32> = members.iter().copied().filter(|&v| entry[v as usize]).collect();
        for i in (1..roots.len()).rev() {
            roots.swap(i, rng.below(i + 1));
        }
        roots.extend(members.iter().copied().filter(|&v| !entry[v as usize]));
        let mut post: Vec<u32> = Vec::with_capacity(members.len());
        let mut stack: Vec<(u32, usize)> = Vec::new();
        for root in roots {
            if placed[root as usize] {
                continue;
            }
            placed[root as usize] = true;
            stack.push((root, 0));
            while let Some(&mut (v, ref mut next)) = stack.last_mut() {
                let edges = succs(v as usize);
                if let Some(&s) = edges.get(*next) {
                    *next += 1;
                    if comp_of[s as usize] == ci as u32 && !placed[s as usize] {
                        placed[s as usize] = true;
                        stack.push((s, 0));
                    }
                    continue;
                }
                stack.pop();
                post.push(v);
            }
        }
        order.extend(post.iter().rev());
        loops.push((first as u32, members.len() as u32));
    }
    let ordered = order.iter().filter_map(|&i| ops.get(i as usize).copied()).collect();
    (ordered, loops)
}

/// Strongly connected components (iterative Tarjan), sinks first.
fn tarjan<'a>(n: usize, succs: &impl Fn(usize) -> &'a [u32]) -> Vec<Vec<u32>> {
    let mut index = vec![u32::MAX; n];
    let mut low = vec![0u32; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    let mut next = 0u32;
    let mut call: Vec<(u32, usize)> = Vec::new();
    for root in 0..n {
        if index[root] != u32::MAX {
            continue;
        }
        call.push((root as u32, 0));
        while let Some(&mut (v, ref mut ei)) = call.last_mut() {
            let vu = v as usize;
            if *ei == 0 && index[vu] == u32::MAX {
                index[vu] = next;
                low[vu] = next;
                next += 1;
                stack.push(v);
                on_stack[vu] = true;
            }
            let edges = succs(vu);
            if let Some(&w) = edges.get(*ei) {
                *ei += 1;
                let wu = w as usize;
                if index[wu] == u32::MAX {
                    call.push((w, 0));
                } else if on_stack[wu] {
                    low[vu] = low[vu].min(index[wu]);
                }
                continue;
            }
            // All edges done.
            call.pop();
            if let Some(&(parent, _)) = call.last() {
                let pu = parent as usize;
                low[pu] = low[pu].min(low[vu]);
            }
            if low[vu] == index[vu] {
                let mut members = Vec::new();
                while let Some(w) = stack.pop() {
                    on_stack[w as usize] = false;
                    members.push(w);
                    if w == v {
                        break;
                    }
                }
                out.push(members);
            }
        }
    }
    out
}

// -------------------------------------------------------------------------
// Built-in behaviour
// -------------------------------------------------------------------------

/// Runs one built-in. Returns true if it wrote into its memory.
fn process_comp(c: &mut Comp, nets: &mut [PinState], clock: bool, keys_held: &[bool; 128]) -> bool {
    let mut wrote = false;
    let input = |i: usize| {
        c.inputs
            .get(i)
            .and_then(|&n| nets.get(n as usize))
            .copied()
            .unwrap_or(PinState::DISCONNECTED)
    };
    let a = input(0);
    let b = input(1);
    let mut outs = [PinState::DISCONNECTED; 4];
    let mut n_out = 0;
    let t = c.chip_type;
    match t {
        ChipType::TriState1
        | ChipType::TriState4
        | ChipType::TriState8
        | ChipType::TriState12
        | ChipType::TriState16 => {
            outs[0] = if b.is_high() { a } else { PinState::DISCONNECTED };
            n_out = 1;
        }
        ChipType::Clock => {
            outs[0] = PinState::bit_state(clock);
            n_out = 1;
        }
        ChipType::Pulse => {
            let before = c.internal.get(1..3).map(<[u32]>::to_vec);
            outs[0] = process_pulse(&mut c.internal, a);
            wrote = before != c.internal.get(1..3).map(<[u32]>::to_vec);
            n_out = 1;
        }
        ChipType::Button => {
            outs[0] = PinState::bit_state(c.internal.first().is_some_and(|&v| v == 1));
            n_out = 1;
        }
        ChipType::Key => {
            let key = c.internal.first().copied().unwrap_or(0);
            outs[0] = PinState::bit_state(keys_held.get(key as usize).copied().unwrap_or(false));
            n_out = 1;
        }
        // Splits: output 0 is the most significant part.
        ChipType::Split4To1
        | ChipType::Split8To1
        | ChipType::Split8To4
        | ChipType::Split16To4
        | ChipType::Split16To8
        | ChipType::Split12To1
        | ChipType::Split12To4
        | ChipType::Split12To8
        | ChipType::Split16To12 => {
            let widths = part_widths(t);
            let mut shift: u32 = widths.iter().sum();
            for (&w, &net) in widths.iter().zip(&c.outputs) {
                shift -= w;
                if let Some(o) = nets.get_mut(net as usize) {
                    *o = a.slice(shift, w);
                }
            }
            return false;
        }
        // Merges: input 0 is the most significant part.
        ChipType::Merge1To4
        | ChipType::Merge1To8
        | ChipType::Merge4To8
        | ChipType::Merge4To16
        | ChipType::Merge8To16
        | ChipType::Merge1To12
        | ChipType::Merge4To12
        | ChipType::Merge8To12
        | ChipType::Merge12To16 => {
            let widths = part_widths(t);
            let mut shift: u32 = widths.iter().sum();
            let mut bits = 0u16;
            let mut floating = 0u16;
            for (i, &w) in widths.iter().enumerate() {
                shift -= w;
                let part = input(i).masked(w);
                bits |= part.bits() << shift;
                floating |= part.floating() << shift;
            }
            outs[0] = PinState::from_parts(bits, floating);
            n_out = 1;
        }
        ChipType::Ram64K => {
            let (data, write, reset, clk) = (b, input(2), input(3), input(4));
            let addr = a.value(16) as usize;
            if clock_edge(&mut c.internal, clk) {
                if reset.is_high() {
                    for v in c.internal.iter_mut().take(MEMORY_SIZE) {
                        *v = 0;
                    }
                    wrote = true;
                } else if write.is_high()
                    && let Some(v) = c.internal.get_mut(addr)
                {
                    *v = data.value(8);
                    wrote = true;
                }
            }
            outs[0] = PinState::from_value(c.internal.get(addr).copied().unwrap_or(0), 8);
            n_out = 1;
        }
        ChipType::Rom64K => {
            let word = c.internal.get(a.value(16) as usize).copied().unwrap_or(0);
            outs[0] = PinState::from_value(word, 8);
            n_out = 1;
        }
        ChipType::Rom256x16 => {
            let word = c.internal.get(a.value(8) as usize).copied().unwrap_or(0);
            outs[0] = PinState::from_value(word, 16);
            n_out = 1;
        }
        ChipType::DisplayRgb => {
            let colour = input(1).value(4) | input(2).value(4) << 4 | input(3).value(4) << 8;
            let (reset, write, refresh, clk) = (input(4), input(5), input(6), input(7));
            let addr = (a.value(16) as usize) % DISPLAY_PIXELS;
            if clock_edge(&mut c.internal, clk) {
                if reset.is_high() {
                    for v in c.internal.iter_mut().skip(DISPLAY_PIXELS).take(DISPLAY_PIXELS) {
                        *v = 0;
                    }
                    wrote = true;
                } else if write.is_high()
                    && let Some(v) = c.internal.get_mut(DISPLAY_PIXELS + addr)
                {
                    *v = colour;
                    wrote = true;
                }
                if refresh.is_high() {
                    c.internal.copy_within(DISPLAY_PIXELS..DISPLAY_PIXELS * 2, 0);
                    wrote = true;
                }
            }
            let shown = c.internal.get(addr).copied().unwrap_or(0);
            outs[0] = PinState::from_value(shown, 4);
            outs[1] = PinState::from_value(shown >> 4, 4);
            outs[2] = PinState::from_value(shown >> 8, 4);
            n_out = 3;
        }
        ChipType::Terminal => {
            let (write, read, reset, clk) = (b, input(2), input(3), input(4));
            if clock_edge_at(&mut c.internal, terminal::LAST_CLOCK, clk) {
                if reset.is_high() {
                    for v in c.internal.iter_mut().take(terminal::LAST_CLOCK) {
                        *v = 0;
                    }
                    wrote = true;
                } else {
                    if write.is_high() {
                        terminal_put(&mut c.internal, a.value(8) as u8);
                        wrote = true;
                    }
                    if read.is_high() {
                        terminal_pop(&mut c.internal);
                        wrote = true;
                    }
                }
            }
            let count = c.internal.get(terminal::KEY_COUNT).copied().unwrap_or(0);
            let key = if count > 0 {
                c.internal.get(terminal::KEYS).copied().unwrap_or(0)
            } else {
                0
            };
            outs[0] = PinState::from_value(key, 8);
            outs[1] = PinState::bit_state(count > 0);
            n_out = 2;
        }
        _ => {}
    }
    for (&net, &v) in c.outputs.iter().zip(outs.iter().take(n_out)) {
        if let Some(o) = nets.get_mut(net as usize) {
            *o = v;
        }
    }
    wrote
}

/// Widths of the parts a split produces or a merge takes, most significant
/// first.
const fn part_widths(t: ChipType) -> &'static [u32] {
    match t {
        ChipType::Split4To1 | ChipType::Merge1To4 => &[1; 4],
        ChipType::Split8To1 | ChipType::Merge1To8 => &[1; 8],
        ChipType::Split12To1 | ChipType::Merge1To12 => &[1; 12],
        ChipType::Split8To4 | ChipType::Merge4To8 => &[4; 2],
        ChipType::Split12To4 | ChipType::Merge4To12 => &[4; 3],
        ChipType::Split16To4 | ChipType::Merge4To16 => &[4; 4],
        ChipType::Split16To8 | ChipType::Merge8To16 => &[8; 2],
        ChipType::Split12To8 | ChipType::Merge8To12 => &[4, 8],
        ChipType::Split16To12 | ChipType::Merge12To16 => &[4, 12],
        _ => &[],
    }
}

fn process_pulse(internal: &mut [u32], input: PinState) -> PinState {
    let high = input.is_high();
    let [width, remaining, old] = match internal {
        [w, r, o, ..] => [w, r, o],
        _ => return PinState::DISCONNECTED,
    };
    if *remaining == 0 && high && *old == 0 {
        *remaining = *width;
    }
    let out = if *remaining > 0 {
        *remaining -= 1;
        PinState::HIGH
    } else if input.any_disconnected(1) {
        PinState::DISCONNECTED
    } else {
        PinState::LOW
    };
    *old = u32::from(high);
    out
}

/// Detects a rising clock edge using the last slot of `internal`.
fn clock_edge(internal: &mut [u32], clock: PinState) -> bool {
    let last = internal.len().saturating_sub(1);
    clock_edge_at(internal, last, clock)
}

fn clock_edge_at(internal: &mut [u32], slot: usize, clock: PinState) -> bool {
    let high = clock.is_high();
    let Some(last) = internal.get_mut(slot) else {
        return false;
    };
    let rising = high && *last == 0;
    *last = u32::from(high);
    rising
}

fn terminal_put(mem: &mut [u32], byte: u8) {
    let cells = terminal::CELLS;
    let mut cursor = mem.get(terminal::CURSOR).copied().unwrap_or(0) as usize % cells;
    match byte {
        b'\r' => cursor -= cursor % TERMINAL_COLS,
        b'\n' => cursor += TERMINAL_COLS,
        0x08 => {
            if !cursor.is_multiple_of(TERMINAL_COLS) {
                cursor -= 1;
                if let Some(c) = mem.get_mut(cursor) {
                    *c = 0;
                }
            }
        }
        0x0C => {
            for c in mem.iter_mut().take(cells) {
                *c = 0;
            }
            cursor = 0;
        }
        0x20..=0x7E => {
            if let Some(c) = mem.get_mut(cursor) {
                *c = u32::from(byte);
            }
            cursor += 1;
        }
        _ => {}
    }
    if cursor >= cells {
        // Scroll up one row.
        mem.copy_within(TERMINAL_COLS..cells, 0);
        for c in mem.iter_mut().take(cells).skip(cells - TERMINAL_COLS) {
            *c = 0;
        }
        cursor -= TERMINAL_COLS;
    }
    if let Some(c) = mem.get_mut(terminal::CURSOR) {
        *c = cursor as u32;
    }
}

fn terminal_pop(mem: &mut [u32]) {
    let count = mem.get(terminal::KEY_COUNT).copied().unwrap_or(0) as usize;
    if count == 0 {
        return;
    }
    let end = (terminal::KEYS + count).min(terminal::LAST_CLOCK);
    mem.copy_within(terminal::KEYS + 1..end, terminal::KEYS);
    if let Some(c) = mem.get_mut(terminal::KEY_COUNT) {
        *c = count as u32 - 1;
    }
}
