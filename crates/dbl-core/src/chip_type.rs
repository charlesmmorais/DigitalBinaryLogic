//! Kinds of chips: player-made (`Custom`) and the built-in primitives.

use serde::{Deserialize, Serialize};

/// Every chip kind the simulator knows.
///
/// NAND is the only logic gate. The others are the wiring, input, memory and
/// display parts a computer needs and that would be tedious (or, for
/// displays, impossible) to build from gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ChipType {
    /// A chip built by the player from other chips.
    Custom,

    // ---- Basic ----
    /// The only logic gate: `OUT = NOT (A AND B)`.
    Nand,
    /// 1-bit three-state buffer: passes IN when ENABLE is 1, else disconnects.
    TriState1,
    /// 4-bit three-state buffer.
    TriState4,
    /// 8-bit three-state buffer.
    TriState8,
    /// 12-bit three-state buffer.
    TriState12,
    /// 16-bit three-state buffer.
    TriState16,
    /// Square wave: low, then high, each for the project's steps per tick.
    Clock,
    /// Emits 1 for a set number of steps after its input rises to 1.
    Pulse,

    // ---- Memory ----
    /// 65536 bytes, written on the clock's rising edge.
    Ram64K,
    /// 65536 bytes, edited by the player or set with `data=`.
    Rom64K,
    /// 256 words of 16 bits (microcode, lookup tables).
    Rom256x16,

    // ---- Displays ----
    /// Seven segments.
    SevenSegmentDisplay,
    /// 64×64 pixels, 4 bits per colour channel.
    DisplayRgb,
    /// One lamp.
    DisplayLed,
    /// A text terminal: shows bytes written to it, and queues keys typed into it.
    Terminal,

    // ---- Merge / split ----
    /// Four 1-bit pins into one 4-bit pin.
    Merge1To4,
    /// Eight 1-bit pins into one 8-bit pin.
    Merge1To8,
    /// Two 4-bit pins into one 8-bit pin.
    Merge4To8,
    /// Four 4-bit pins into one 16-bit pin.
    Merge4To16,
    /// Two 8-bit pins into one 16-bit pin.
    Merge8To16,
    /// Twelve 1-bit pins into one 12-bit pin.
    Merge1To12,
    /// Three 4-bit pins into one 12-bit pin.
    Merge4To12,
    /// A 4-bit and an 8-bit pin into one 12-bit pin.
    Merge8To12,
    /// A 4-bit and a 12-bit pin into one 16-bit pin.
    Merge12To16,
    /// One 4-bit pin into four 1-bit pins.
    Split4To1,
    /// One 8-bit pin into eight 1-bit pins.
    Split8To1,
    /// One 8-bit pin into two 4-bit pins.
    Split8To4,
    /// One 16-bit pin into four 4-bit pins.
    Split16To4,
    /// One 16-bit pin into two 8-bit pins.
    Split16To8,
    /// One 12-bit pin into twelve 1-bit pins.
    Split12To1,
    /// One 12-bit pin into three 4-bit pins.
    Split12To4,
    /// One 12-bit pin into a 4-bit and an 8-bit pin.
    Split12To8,
    /// One 16-bit pin into a 4-bit and a 12-bit pin.
    Split16To12,

    // ---- In / out pins ----
    /// 1-bit input pin.
    In1Bit,
    /// 4-bit input pin.
    In4Bit,
    /// 8-bit input pin.
    In8Bit,
    /// 12-bit input pin.
    In12Bit,
    /// 16-bit input pin.
    In16Bit,
    /// 1-bit output pin.
    Out1Bit,
    /// 4-bit output pin.
    Out4Bit,
    /// 8-bit output pin.
    Out8Bit,
    /// 12-bit output pin.
    Out12Bit,
    /// 16-bit output pin.
    Out16Bit,
    /// Keyboard key: 1 while held.
    Key,
    /// Push button: 1 while the mouse holds it down.
    Button,

    // ---- Buses ----
    /// 1-bit bus origin.
    Bus1Bit,
    /// 1-bit bus terminus.
    BusTerminus1Bit,
    /// 4-bit bus origin.
    Bus4Bit,
    /// 4-bit bus terminus.
    BusTerminus4Bit,
    /// 8-bit bus origin.
    Bus8Bit,
    /// 8-bit bus terminus.
    BusTerminus8Bit,
    /// 12-bit bus origin.
    Bus12Bit,
    /// 12-bit bus terminus.
    BusTerminus12Bit,
    /// 16-bit bus origin.
    Bus16Bit,
    /// 16-bit bus terminus.
    BusTerminus16Bit,
}

impl ChipType {
    /// Display name, which is also the chip's name in the library.
    pub const fn name(self) -> &'static str {
        match self {
            ChipType::Custom => "CUSTOM",
            ChipType::Nand => "NAND",
            ChipType::TriState1 => "3-STATE BUFFER",
            ChipType::TriState4 => "3-STATE-4",
            ChipType::TriState8 => "3-STATE-8",
            ChipType::TriState12 => "3-STATE-12",
            ChipType::TriState16 => "3-STATE-16",
            ChipType::Clock => "CLOCK",
            ChipType::Pulse => "PULSE",
            ChipType::Ram64K => "RAM-64K",
            ChipType::Rom64K => "ROM-64K",
            ChipType::Rom256x16 => "ROM 256\u{d7}16",
            ChipType::SevenSegmentDisplay => "7-SEGMENT",
            ChipType::DisplayRgb => "RGB DISPLAY",
            ChipType::DisplayLed => "LED",
            ChipType::Terminal => "TERMINAL",
            ChipType::Merge1To4 => "1-4BIT",
            ChipType::Merge1To8 => "1-8BIT",
            ChipType::Merge4To8 => "4-8BIT",
            ChipType::Merge4To16 => "4-16BIT",
            ChipType::Merge8To16 => "8-16BIT",
            ChipType::Merge1To12 => "1-12BIT",
            ChipType::Merge4To12 => "4-12BIT",
            ChipType::Merge8To12 => "8-12BIT",
            ChipType::Merge12To16 => "12-16BIT",
            ChipType::Split4To1 => "4-1BIT",
            ChipType::Split8To1 => "8-1BIT",
            ChipType::Split8To4 => "8-4BIT",
            ChipType::Split16To4 => "16-4BIT",
            ChipType::Split16To8 => "16-8BIT",
            ChipType::Split12To1 => "12-1BIT",
            ChipType::Split12To4 => "12-4BIT",
            ChipType::Split12To8 => "12-8BIT",
            ChipType::Split16To12 => "16-12BIT",
            ChipType::In1Bit => "IN-1",
            ChipType::In4Bit => "IN-4",
            ChipType::In8Bit => "IN-8",
            ChipType::In12Bit => "IN-12",
            ChipType::In16Bit => "IN-16",
            ChipType::Out1Bit => "OUT-1",
            ChipType::Out4Bit => "OUT-4",
            ChipType::Out8Bit => "OUT-8",
            ChipType::Out12Bit => "OUT-12",
            ChipType::Out16Bit => "OUT-16",
            ChipType::Key => "KEY",
            ChipType::Button => "BUTTON",
            ChipType::Bus1Bit => "BUS-1",
            ChipType::BusTerminus1Bit => "BUS-TERMINUS-1",
            ChipType::Bus4Bit => "BUS-4",
            ChipType::BusTerminus4Bit => "BUS-TERMINUS-4",
            ChipType::Bus8Bit => "BUS-8",
            ChipType::BusTerminus8Bit => "BUS-TERMINUS-8",
            ChipType::Bus12Bit => "BUS-12",
            ChipType::BusTerminus12Bit => "BUS-TERMINUS-12",
            ChipType::Bus16Bit => "BUS-16",
            ChipType::BusTerminus16Bit => "BUS-TERMINUS-16",
        }
    }

    /// True for the origin end of a bus.
    pub const fn is_bus_origin(self) -> bool {
        matches!(
            self,
            ChipType::Bus1Bit | ChipType::Bus4Bit | ChipType::Bus8Bit | ChipType::Bus12Bit | ChipType::Bus16Bit
        )
    }

    /// True for the terminus end of a bus.
    pub const fn is_bus_terminus(self) -> bool {
        matches!(
            self,
            ChipType::BusTerminus1Bit
                | ChipType::BusTerminus4Bit
                | ChipType::BusTerminus8Bit
                | ChipType::BusTerminus12Bit
                | ChipType::BusTerminus16Bit
        )
    }

    /// True for either end of a bus.
    pub const fn is_bus(self) -> bool {
        self.is_bus_origin() || self.is_bus_terminus()
    }

    /// The other end of a bus type (origin ↔ terminus).
    pub const fn bus_pair(self) -> Option<ChipType> {
        Some(match self {
            ChipType::Bus1Bit => ChipType::BusTerminus1Bit,
            ChipType::Bus4Bit => ChipType::BusTerminus4Bit,
            ChipType::Bus8Bit => ChipType::BusTerminus8Bit,
            ChipType::Bus12Bit => ChipType::BusTerminus12Bit,
            ChipType::Bus16Bit => ChipType::BusTerminus16Bit,
            ChipType::BusTerminus1Bit => ChipType::Bus1Bit,
            ChipType::BusTerminus4Bit => ChipType::Bus4Bit,
            ChipType::BusTerminus8Bit => ChipType::Bus8Bit,
            ChipType::BusTerminus12Bit => ChipType::Bus12Bit,
            ChipType::BusTerminus16Bit => ChipType::Bus16Bit,
            _ => return None,
        })
    }

    /// Direction and width of an input/output dev-pin type, `None` for other
    /// chips.
    pub const fn dev_pin(self) -> Option<(bool, u32)> {
        Some(match self {
            ChipType::In1Bit => (true, 1),
            ChipType::In4Bit => (true, 4),
            ChipType::In8Bit => (true, 8),
            ChipType::In12Bit => (true, 12),
            ChipType::In16Bit => (true, 16),
            ChipType::Out1Bit => (false, 1),
            ChipType::Out4Bit => (false, 4),
            ChipType::Out8Bit => (false, 8),
            ChipType::Out12Bit => (false, 12),
            ChipType::Out16Bit => (false, 16),
            _ => return None,
        })
    }

    /// True for chips drawn with a display on their body.
    pub const fn is_display(self) -> bool {
        matches!(
            self,
            ChipType::SevenSegmentDisplay | ChipType::DisplayRgb | ChipType::DisplayLed | ChipType::Terminal
        )
    }

    /// True for chips whose memory contents are saved with the circuit.
    pub const fn has_persistent_data(self) -> bool {
        matches!(
            self,
            ChipType::Rom64K | ChipType::Rom256x16 | ChipType::Key | ChipType::Pulse
        ) || self.is_bus()
    }

    /// True for the read-only memories.
    pub const fn is_rom(self) -> bool {
        matches!(self, ChipType::Rom64K | ChipType::Rom256x16)
    }
}
