//! Descriptions of the built-in chips and the shared pin layout rules.

use crate::chip_type::ChipType;
use crate::description::{
    BitCount, ChipDescription, Colour, DisplayDescription, NameDisplayLocation, PinColour, PinDescription,
    PinValueDisplayMode, Vec2,
};
use crate::library::ChipLibrary;

/// Size of one grid cell in world units (same as Digital Logic Sim).
pub const GRID: f32 = 0.125;
/// Radius of a 1-bit pin.
pub const PIN_RADIUS: f32 = 0.185 / 2.0;
/// Bytes in `RAM-64K` and `ROM-64K`.
pub const MEMORY_SIZE: usize = 65536;
/// Words in `ROM 256×16`.
pub const SMALL_ROM_SIZE: usize = 256;
/// Side of the RGB display, in pixels (address = X + 64·Y).
pub const DISPLAY_SIDE: usize = 64;
/// Pixels of the RGB display.
pub const DISPLAY_PIXELS: usize = DISPLAY_SIDE * DISPLAY_SIDE;
/// Columns of the terminal.
pub const TERMINAL_COLS: usize = 40;
/// Rows of the terminal.
pub const TERMINAL_ROWS: usize = 16;
/// Keys a terminal can queue before it drops new ones.
pub const TERMINAL_KEY_QUEUE: usize = 32;
/// Height of the terminal's display over its width.
pub const TERMINAL_ASPECT: f32 = 0.6;
/// Default pulse width in simulation steps.
pub const DEFAULT_PULSE_WIDTH: u32 = 50;

/// Layout of a terminal's internal memory.
pub mod terminal {
    use super::{TERMINAL_COLS, TERMINAL_KEY_QUEUE, TERMINAL_ROWS};
    /// Character cells, row by row.
    pub const CELLS: usize = TERMINAL_COLS * TERMINAL_ROWS;
    /// Cursor position (cell index).
    pub const CURSOR: usize = CELLS;
    /// Number of queued keys.
    pub const KEY_COUNT: usize = CELLS + 1;
    /// First queued key (the queue is kept packed from here).
    pub const KEYS: usize = CELLS + 2;
    /// Last clock state.
    pub const LAST_CLOCK: usize = KEYS + TERMINAL_KEY_QUEUE;
    /// Total length.
    pub const LEN: usize = LAST_CLOCK + 1;
}

/// Height of a pin drawn on a chip edge.
pub fn pin_height(count: BitCount) -> f32 {
    match count {
        BitCount::B1 => PIN_RADIUS * 2.0,
        BitCount::B4 => 0.3,
        BitCount::B8 => 0.43,
        BitCount::B12 => 0.52,
        BitCount::B16 => 0.6,
    }
}

/// Grid cells taken by a pin on a chip edge.
pub const fn pin_grid_height(count: BitCount) -> u32 {
    match count {
        BitCount::B1 => 2,
        BitCount::B4 => 3,
        BitCount::B8 => 4,
        BitCount::B12 => 5,
        BitCount::B16 => 6,
    }
}

/// Smallest chip height that fits `pins` on one edge.
pub fn min_height_for_pins(pins: &[PinDescription]) -> f32 {
    pins.iter().map(|p| pin_grid_height(p.bit_count)).sum::<u32>() as f32 * GRID
}

/// Vertical offsets (from the chip centre) of `pins` on an edge of a chip of
/// `height`. Pins are stacked from the top and spread evenly when the chip is
/// taller than they need.
pub fn pin_offsets(pins: &[PinDescription], height: f32) -> Vec<f32> {
    let needed = min_height_for_pins(pins);
    if pins.is_empty() || needed <= 0.0 {
        return Vec::new();
    }
    let scale = (height / needed).max(1.0);
    let mut y = needed * scale / 2.0;
    pins.iter()
        .map(|p| {
            let h = pin_grid_height(p.bit_count) as f32 * GRID * scale;
            let centre = y - h / 2.0;
            y -= h;
            centre
        })
        .collect()
}

fn snap(v: f32) -> f32 {
    (v / GRID).round() * GRID
}

fn pin(name: &str, id: i32, count: BitCount) -> PinDescription {
    PinDescription {
        name: name.to_string(),
        id,
        position: Vec2::default(),
        bit_count: count,
        colour: PinColour::Red,
        value_display_mode: PinValueDisplayMode::Unsigned,
    }
}

fn p1(name: &str, id: i32) -> PinDescription {
    pin(name, id, BitCount::B1)
}

fn chip(
    t: ChipType,
    size: Vec2,
    colour: Colour,
    input_pins: Vec<PinDescription>,
    output_pins: Vec<PinDescription>,
) -> ChipDescription {
    ChipDescription {
        dbl_version: String::new(),
        name: t.name().to_string(),
        name_location: NameDisplayLocation::Centre,
        chip_type: t,
        size,
        colour,
        input_pins,
        output_pins,
        sub_chips: Vec::new(),
        wires: Vec::new(),
        displays: Vec::new(),
    }
}

fn height_for(inputs: &[PinDescription], outputs: &[PinDescription]) -> f32 {
    min_height_for_pins(inputs).max(min_height_for_pins(outputs))
}

const DARK: Colour = Colour::rgb(0.1, 0.1, 0.1);

fn convert(t: ChipType, input: BitCount, output: BitCount, num_in: usize, num_out: usize) -> ChipDescription {
    let label = |prefix: &str, n: usize, i: usize| {
        if n == 1 {
            prefix.to_string()
        } else {
            format!("{prefix} {}", n - 1 - i)
        }
    };
    let inputs: Vec<_> = (0..num_in)
        .map(|i| pin(&label("IN", num_in, i), i as i32, input))
        .collect();
    let outputs: Vec<_> = (0..num_out)
        .map(|i| pin(&label("OUT", num_out, i), (num_in + i) as i32, output))
        .collect();
    let h = height_for(&inputs, &outputs);
    let mut c = chip(t, Vec2::new(GRID * 9.0, h), DARK, inputs, outputs);
    c.name_location = NameDisplayLocation::Centre;
    c
}

/// A merge or split whose pins have different widths: `inputs` and
/// `outputs` are `(name, width)`, most significant first.
fn convert_mixed(t: ChipType, inputs: &[(&str, BitCount)], outputs: &[(&str, BitCount)]) -> ChipDescription {
    let ins: Vec<_> = inputs
        .iter()
        .enumerate()
        .map(|(i, (n, w))| pin(n, i as i32, *w))
        .collect();
    let outs: Vec<_> = outputs
        .iter()
        .enumerate()
        .map(|(i, (n, w))| pin(n, (inputs.len() + i) as i32, *w))
        .collect();
    let h = height_for(&ins, &outs);
    chip(t, Vec2::new(GRID * 9.0, h), DARK, ins, outs)
}

/// Description of an input or output dev pin chip.
pub fn dev_pin(t: ChipType) -> Option<ChipDescription> {
    let (is_input, width) = t.dev_pin()?;
    let count = BitCount::try_from(width as u8).ok()?;
    let p = pin(if is_input { "IN" } else { "OUT" }, 0, count);
    let size = Vec2::new(GRID * 2.0, GRID * pin_grid_height(count) as f32);
    let (inputs, outputs) = if is_input {
        (Vec::new(), vec![p])
    } else {
        (vec![p], Vec::new())
    };
    let mut c = chip(
        t,
        size,
        Colour {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        },
        inputs,
        outputs,
    );
    c.name_location = NameDisplayLocation::Hidden;
    Some(c)
}

fn bus(t: ChipType, count: BitCount) -> ChipDescription {
    let size = Vec2::new(GRID * 2.0, GRID * (pin_grid_height(count) + 1) as f32);
    let name = t.name();
    let (inputs, outputs) = if t.is_bus_origin() {
        (
            vec![pin(&format!("{name} (Hidden)"), 0, count)],
            vec![pin(name, 1, count)],
        )
    } else {
        (vec![pin(name, 0, count)], Vec::new())
    };
    let mut c = chip(t, size, DARK, inputs, outputs);
    c.name_location = NameDisplayLocation::Hidden;
    c
}

fn with_display(mut c: ChipDescription, scale: f32) -> ChipDescription {
    c.name_location = NameDisplayLocation::Hidden;
    c.displays = vec![DisplayDescription {
        sub_chip_id: -1,
        position: Vec2::default(),
        scale,
    }];
    c
}

fn rgb_display() -> ChipDescription {
    let inputs = vec![
        pin("ADDRESS", 0, BitCount::B16),
        pin("RED", 1, BitCount::B4),
        pin("GREEN", 2, BitCount::B4),
        pin("BLUE", 3, BitCount::B4),
        p1("RESET", 4),
        p1("WRITE", 5),
        p1("REFRESH", 6),
        p1("CLOCK", 7),
    ];
    let outputs = vec![
        pin("R OUT", 8, BitCount::B4),
        pin("G OUT", 9, BitCount::B4),
        pin("B OUT", 10, BitCount::B4),
    ];
    let height = GRID * 34.0;
    let display = height - GRID * 2.0;
    with_display(
        chip(
            ChipType::DisplayRgb,
            Vec2::new(display + GRID * 2.0, height),
            DARK,
            inputs,
            outputs,
        ),
        display,
    )
}

fn terminal() -> ChipDescription {
    let inputs = vec![
        pin("DATA", 0, BitCount::B8),
        p1("WRITE", 1),
        p1("READ", 2),
        p1("RESET", 3),
        p1("CLOCK", 4),
    ];
    let outputs = vec![pin("KEY", 5, BitCount::B8), p1("READY", 6)];
    let width = GRID * 40.0;
    let display = width - GRID * 2.0;
    let height = snap(display * TERMINAL_ASPECT + GRID * 2.0).max(height_for(&inputs, &outputs));
    with_display(
        chip(ChipType::Terminal, Vec2::new(width, height), DARK, inputs, outputs),
        display,
    )
}

/// Descriptions of every built-in chip, in library order.
pub fn all() -> Vec<ChipDescription> {
    let mut v = Vec::new();

    // ---- In / out pins ----
    for t in [
        ChipType::In1Bit,
        ChipType::Out1Bit,
        ChipType::In4Bit,
        ChipType::Out4Bit,
        ChipType::In8Bit,
        ChipType::Out8Bit,
        ChipType::In12Bit,
        ChipType::Out12Bit,
        ChipType::In16Bit,
        ChipType::Out16Bit,
    ] {
        v.extend(dev_pin(t));
    }
    let mut key = chip(
        ChipType::Key,
        Vec2::new(GRID * 3.0, GRID * 3.0),
        DARK,
        Vec::new(),
        vec![p1("OUT", 0)],
    );
    key.name_location = NameDisplayLocation::Hidden;
    v.push(key);
    // The button's face is its display, so it also shows on custom chips.
    v.push(with_display(
        chip(
            ChipType::Button,
            Vec2::new(GRID * 6.0, GRID * 4.0),
            DARK,
            Vec::new(),
            vec![p1("OUT", 0)],
        ),
        GRID * 3.0,
    ));

    // ---- Basic ----
    v.push(chip(
        ChipType::Nand,
        Vec2::new(snap(GRID * 8.0), GRID * 4.0),
        Colour::rgb(0.73, 0.26, 0.26),
        vec![p1("A", 0), p1("B", 1)],
        vec![p1("OUT", 2)],
    ));
    for (t, w) in [
        (ChipType::TriState1, BitCount::B1),
        (ChipType::TriState4, BitCount::B4),
        (ChipType::TriState8, BitCount::B8),
        (ChipType::TriState12, BitCount::B12),
        (ChipType::TriState16, BitCount::B16),
    ] {
        let inputs = vec![pin("IN", 0, w), p1("ENABLE", 1)];
        let outputs = vec![pin("OUT", 2, w)];
        let h = height_for(&inputs, &outputs).max(GRID * 5.0);
        v.push(chip(t, Vec2::new(snap(1.5), h), DARK, inputs, outputs));
    }
    v.push(chip(
        ChipType::Clock,
        Vec2::new(snap(1.0), GRID * 3.0),
        DARK,
        Vec::new(),
        vec![p1("CLK", 0)],
    ));
    v.push(chip(
        ChipType::Pulse,
        Vec2::new(snap(1.0), GRID * 3.0),
        DARK,
        vec![p1("IN", 0)],
        vec![p1("PULSE", 1)],
    ));

    // ---- Memory ----
    let ram_in = vec![
        pin("ADDRESS", 0, BitCount::B16),
        pin("DATA", 1, BitCount::B8),
        p1("WRITE", 2),
        p1("RESET", 3),
        p1("CLOCK", 4),
    ];
    let ram_out = vec![pin("OUT", 5, BitCount::B8)];
    let h = height_for(&ram_in, &ram_out);
    v.push(chip(
        ChipType::Ram64K,
        Vec2::new(GRID * 12.0, h),
        Colour::rgb(0.85, 0.45, 0.3),
        ram_in,
        ram_out,
    ));
    let rom_in = vec![pin("ADDRESS", 0, BitCount::B16)];
    let rom_out = vec![pin("OUT", 1, BitCount::B8)];
    let h = height_for(&rom_in, &rom_out);
    v.push(chip(
        ChipType::Rom64K,
        Vec2::new(GRID * 12.0, h),
        Colour::rgb(0.25, 0.35, 0.5),
        rom_in,
        rom_out,
    ));
    let rom_in = vec![pin("ADDRESS", 0, BitCount::B8)];
    let rom_out = vec![pin("OUT", 1, BitCount::B16)];
    let h = height_for(&rom_in, &rom_out);
    v.push(chip(
        ChipType::Rom256x16,
        Vec2::new(GRID * 12.0, h),
        Colour::rgb(0.25, 0.35, 0.5),
        rom_in,
        rom_out,
    ));

    // ---- Merge / split ----
    v.push(convert(ChipType::Split4To1, BitCount::B4, BitCount::B1, 1, 4));
    v.push(convert(ChipType::Split8To1, BitCount::B8, BitCount::B1, 1, 8));
    v.push(convert(ChipType::Split8To4, BitCount::B8, BitCount::B4, 1, 2));
    v.push(convert(ChipType::Split16To4, BitCount::B16, BitCount::B4, 1, 4));
    v.push(convert(ChipType::Split16To8, BitCount::B16, BitCount::B8, 1, 2));
    v.push(convert(ChipType::Merge1To4, BitCount::B1, BitCount::B4, 4, 1));
    v.push(convert(ChipType::Merge1To8, BitCount::B1, BitCount::B8, 8, 1));
    v.push(convert(ChipType::Merge4To8, BitCount::B4, BitCount::B8, 2, 1));
    v.push(convert(ChipType::Merge4To16, BitCount::B4, BitCount::B16, 4, 1));
    v.push(convert(ChipType::Merge8To16, BitCount::B8, BitCount::B16, 2, 1));
    v.push(convert(ChipType::Split12To1, BitCount::B12, BitCount::B1, 1, 12));
    v.push(convert(ChipType::Split12To4, BitCount::B12, BitCount::B4, 1, 3));
    v.push(convert(ChipType::Merge1To12, BitCount::B1, BitCount::B12, 12, 1));
    v.push(convert(ChipType::Merge4To12, BitCount::B4, BitCount::B12, 3, 1));
    let (b4, b8, b12, b16) = (BitCount::B4, BitCount::B8, BitCount::B12, BitCount::B16);
    v.push(convert_mixed(
        ChipType::Split12To8,
        &[("IN", b12)],
        &[("OUT 1", b4), ("OUT 0", b8)],
    ));
    v.push(convert_mixed(
        ChipType::Merge8To12,
        &[("IN 1", b4), ("IN 0", b8)],
        &[("OUT", b12)],
    ));
    v.push(convert_mixed(
        ChipType::Split16To12,
        &[("IN", b16)],
        &[("OUT 1", b4), ("OUT 0", b12)],
    ));
    v.push(convert_mixed(
        ChipType::Merge12To16,
        &[("IN 1", b4), ("IN 0", b12)],
        &[("OUT", b16)],
    ));

    // ---- Displays ----
    let seg_in: Vec<_> = ["A", "B", "C", "D", "E", "F", "G"]
        .iter()
        .enumerate()
        .map(|(i, n)| p1(n, i as i32))
        .collect();
    let h = min_height_for_pins(&seg_in);
    v.push(with_display(
        chip(
            ChipType::SevenSegmentDisplay,
            Vec2::new(GRID * 10.0, h),
            DARK,
            seg_in,
            Vec::new(),
        ),
        GRID * 8.0,
    ));
    v.push(rgb_display());
    v.push(with_display(
        chip(
            ChipType::DisplayLed,
            Vec2::new(GRID * 4.0, GRID * 4.0),
            DARK,
            vec![p1("IN", 0)],
            Vec::new(),
        ),
        GRID * 3.5,
    ));
    v.push(terminal());

    // ---- Buses ----
    for (o, t, c) in [
        (ChipType::Bus1Bit, ChipType::BusTerminus1Bit, BitCount::B1),
        (ChipType::Bus4Bit, ChipType::BusTerminus4Bit, BitCount::B4),
        (ChipType::Bus8Bit, ChipType::BusTerminus8Bit, BitCount::B8),
        (ChipType::Bus12Bit, ChipType::BusTerminus12Bit, BitCount::B12),
        (ChipType::Bus16Bit, ChipType::BusTerminus16Bit, BitCount::B16),
    ] {
        v.push(bus(o, c));
        v.push(bus(t, c));
    }

    v
}

/// Saved data a freshly placed built-in starts with. ROMs start empty: a
/// short list is padded with zeros, so only the used part is saved.
pub fn default_internal_data(t: ChipType) -> Option<Vec<u32>> {
    match t {
        ChipType::Rom64K | ChipType::Rom256x16 => Some(Vec::new()),
        ChipType::Key => Some(vec![u32::from('K')]),
        ChipType::Pulse => Some(vec![DEFAULT_PULSE_WIDTH, 0, 0]),
        t if t.is_bus() => Some(vec![0, 0]),
        _ => None,
    }
}

/// Number of words in a ROM, `None` for other chips.
pub const fn rom_size(t: ChipType) -> Option<usize> {
    match t {
        ChipType::Rom64K => Some(MEMORY_SIZE),
        ChipType::Rom256x16 => Some(SMALL_ROM_SIZE),
        _ => None,
    }
}

/// Largest value a ROM word may hold.
pub const fn rom_word_max(t: ChipType) -> u32 {
    match t {
        ChipType::Rom256x16 => 0xFFFF,
        _ => 0xFF,
    }
}

/// ROM contents without trailing zeros, ready to save.
pub fn trim_rom(data: &[u32]) -> Vec<u32> {
    let end = data.iter().rposition(|&w| w != 0).map_or(0, |i| i + 1);
    data.iter().take(end).copied().collect()
}

/// Names of the default library collections, with their chips.
pub fn default_collections() -> Vec<(&'static str, Vec<ChipType>)> {
    vec![
        (
            "BASIC",
            vec![
                ChipType::Nand,
                ChipType::TriState1,
                ChipType::TriState4,
                ChipType::TriState8,
                ChipType::TriState12,
                ChipType::TriState16,
                ChipType::Clock,
                ChipType::Pulse,
            ],
        ),
        (
            "IN/OUT",
            vec![
                ChipType::In1Bit,
                ChipType::In4Bit,
                ChipType::In8Bit,
                ChipType::In12Bit,
                ChipType::In16Bit,
                ChipType::Out1Bit,
                ChipType::Out4Bit,
                ChipType::Out8Bit,
                ChipType::Out12Bit,
                ChipType::Out16Bit,
                ChipType::Key,
                ChipType::Button,
            ],
        ),
        (
            "MERGE/SPLIT",
            vec![
                ChipType::Merge1To4,
                ChipType::Merge1To8,
                ChipType::Merge4To8,
                ChipType::Merge4To16,
                ChipType::Merge8To16,
                ChipType::Merge1To12,
                ChipType::Merge4To12,
                ChipType::Merge8To12,
                ChipType::Merge12To16,
                ChipType::Split4To1,
                ChipType::Split8To1,
                ChipType::Split8To4,
                ChipType::Split16To4,
                ChipType::Split16To8,
                ChipType::Split12To1,
                ChipType::Split12To4,
                ChipType::Split12To8,
                ChipType::Split16To12,
            ],
        ),
        (
            "BUS",
            vec![
                ChipType::Bus1Bit,
                ChipType::Bus4Bit,
                ChipType::Bus8Bit,
                ChipType::Bus12Bit,
                ChipType::Bus16Bit,
            ],
        ),
        (
            "DISPLAY",
            vec![
                ChipType::SevenSegmentDisplay,
                ChipType::DisplayRgb,
                ChipType::DisplayLed,
                ChipType::Terminal,
            ],
        ),
        ("MEMORY", vec![ChipType::Ram64K, ChipType::Rom64K, ChipType::Rom256x16]),
    ]
}

/// Natural size `(width, height)` of a chip's display area, if it has one.
pub fn display_size(desc: &ChipDescription, lib: &ChipLibrary, depth: usize) -> Option<(f32, f32)> {
    if depth > 32 {
        return None;
    }
    if desc.chip_type != ChipType::Custom {
        let d = desc.displays.first()?;
        let w = d.scale;
        let h = match desc.chip_type {
            ChipType::SevenSegmentDisplay => w * 1.6,
            ChipType::Terminal => w * TERMINAL_ASPECT,
            _ => w,
        };
        return Some((w, h));
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for d in &desc.displays {
        let sub = desc.sub_chips.iter().find(|s| s.id == d.sub_chip_id)?;
        let (w, h) = display_size(lib.get(&sub.name)?, lib, depth + 1)?;
        let (hw, hh) = (w * d.scale / 2.0, h * d.scale / 2.0);
        min_x = min_x.min(d.position.x - hw);
        max_x = max_x.max(d.position.x + hw);
        min_y = min_y.min(d.position.y - hh);
        max_y = max_y.max(d.position.y + hh);
    }
    (min_x <= max_x).then_some((max_x - min_x, max_y - min_y))
}

/// True if a chip shows a display (built-in, or nested in a custom chip).
pub fn has_display(desc: &ChipDescription) -> bool {
    !desc.displays.is_empty()
}

/// Prepares a player chip for saving: orders pins top to bottom, lays the
/// chosen subchip displays out in a row on the body and sizes the body to
/// fit its name, pins and displays.
pub fn finish_custom_chip(c: &mut ChipDescription, displays: &[i32], lib: &ChipLibrary) {
    c.chip_type = ChipType::Custom;
    c.input_pins.sort_by(|a, b| b.position.y.total_cmp(&a.position.y));
    c.output_pins.sort_by(|a, b| b.position.y.total_cmp(&a.position.y));

    let mut row: Vec<(i32, f32, f32)> = Vec::new();
    for &id in displays {
        if let Some(s) = c.sub_chips.iter().find(|s| s.id == id)
            && let Some(d) = lib.get(&s.name)
            && let Some((w, h)) = display_size(d, lib, 0)
        {
            row.push((id, w, h));
        }
    }
    let gap = GRID;
    let row_w: f32 = row.iter().map(|r| r.1).sum::<f32>() + gap * row.len().saturating_sub(1) as f32;
    let row_h = row.iter().map(|r| r.2).fold(0.0f32, f32::max);
    let mut x = -row_w / 2.0;
    c.displays = row
        .iter()
        .map(|&(id, w, _)| {
            let d = DisplayDescription {
                sub_chip_id: id,
                position: Vec2::new(x + w / 2.0, 0.0),
                scale: 1.0,
            };
            x += w + gap;
            d
        })
        .collect();

    let pins_h = min_height_for_pins(&c.input_pins).max(min_height_for_pins(&c.output_pins));
    let name_w = c.name.chars().count() as f32 * 0.16 + 0.4;
    let width = name_w.max(row_w + GRID * 4.0).max(GRID * 6.0);
    let height = pins_h.max(row_h + GRID * 4.0).max(GRID * 4.0);
    c.size = Vec2::new((width / GRID).ceil() * GRID, (height / GRID).ceil() * GRID);
    c.name_location = if row.is_empty() {
        NameDisplayLocation::Centre
    } else {
        NameDisplayLocation::Top
    };
}
