//! Pin states: up to 16 bits, each 0, 1 or disconnected.

/// Widest pin, in bits.
pub const MAX_BITS: u32 = 16;

/// The state of a pin of up to 16 bits.
///
/// The low 16 bits hold the bit values and the high 16 bits mark
/// disconnected (floating) bits, as in Digital Logic Sim. A disconnected bit
/// always has value 0, so gates can read [`PinState::bits`] directly:
/// they see a disconnected input as 0.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PinState(u32);

impl PinState {
    /// Every bit disconnected.
    pub const DISCONNECTED: PinState = PinState(0xFFFF << 16);
    /// A single 0.
    pub const LOW: PinState = PinState(0);
    /// A single 1.
    pub const HIGH: PinState = PinState(1);

    /// From bit values and a mask of disconnected bits. Disconnected bits
    /// read as 0.
    pub const fn from_parts(bits: u16, floating: u16) -> PinState {
        PinState((bits & !floating) as u32 | ((floating as u32) << 16))
    }

    /// A connected value of `width` bits (higher bits of `value` are dropped).
    pub const fn from_value(value: u32, width: u32) -> PinState {
        PinState(value & mask(width) as u32)
    }

    /// A single bit.
    pub const fn bit_state(high: bool) -> PinState {
        if high { PinState::HIGH } else { PinState::LOW }
    }

    /// Bit values; disconnected bits read as 0.
    pub const fn bits(self) -> u16 {
        self.0 as u16
    }

    /// Mask of disconnected bits.
    pub const fn floating(self) -> u16 {
        (self.0 >> 16) as u16
    }

    /// Unsigned value of the low `width` bits (disconnected bits count as 0).
    pub const fn value(self, width: u32) -> u32 {
        (self.bits() & mask(width)) as u32
    }

    /// Two's-complement value of the low `width` bits.
    pub const fn signed(self, width: u32) -> i32 {
        let v = self.value(width) as i32;
        if width == 0 || width >= 32 {
            return v;
        }
        let sign = 1i32 << (width - 1);
        if v & sign != 0 { v - (sign << 1) } else { v }
    }

    /// Bit `index` (0 = least significant) is 1.
    pub const fn bit(self, index: u32) -> bool {
        index < MAX_BITS && (self.0 >> index) & 1 == 1
    }

    /// Bit `index`: `None` when disconnected, else whether it is 1.
    pub const fn level(self, index: u32) -> Option<bool> {
        if index >= MAX_BITS || (self.floating() >> index) & 1 == 1 {
            None
        } else {
            Some(self.bit(index))
        }
    }

    /// Bit `index` set to `high` (and connected).
    pub const fn with_bit(self, index: u32, high: bool) -> PinState {
        if index >= MAX_BITS {
            return self;
        }
        let m = 1u16 << index;
        let bits = if high { self.bits() | m } else { self.bits() & !m };
        PinState::from_parts(bits, self.floating() & !m)
    }

    /// Bit 0 is 1. Enables, writes, resets and clocks act on this.
    pub const fn is_high(self) -> bool {
        self.0 & 1 == 1
    }

    /// True if any of the low `width` bits is disconnected.
    pub const fn any_disconnected(self, width: u32) -> bool {
        self.floating() & mask(width) != 0
    }

    /// Bits `offset .. offset + count`, moved down to bit 0.
    pub const fn slice(self, offset: u32, count: u32) -> PinState {
        if offset >= MAX_BITS {
            return PinState::DISCONNECTED.masked(count);
        }
        let m = mask(count);
        PinState::from_parts((self.bits() >> offset) & m, (self.floating() >> offset) & m)
    }

    /// `high` placed above the `low_width` bits of `low`.
    pub const fn concat(low: PinState, low_width: u32, high: PinState, high_width: u32) -> PinState {
        let lm = mask(low_width);
        let hm = mask(high_width);
        let shift = if low_width >= MAX_BITS { 0 } else { low_width };
        PinState::from_parts(
            (low.bits() & lm) | ((high.bits() & hm) << shift),
            (low.floating() & lm) | ((high.floating() & hm) << shift),
        )
    }

    /// Only the low `width` bits.
    pub const fn masked(self, width: u32) -> PinState {
        let m = mask(width);
        PinState::from_parts(self.bits() & m, self.floating() & m)
    }

    /// Combines two drivers of the same pin, bit by bit. A disconnected bit
    /// gives way to a connected one; two connected bits that disagree give
    /// 1 if `prefer_or`, else 0 (the caller picks at random, as in the
    /// original).
    pub const fn resolve(self, other: PinState, prefer_or: bool) -> PinState {
        let fa = self.floating();
        let fb = other.floating();
        let a = self.bits();
        let b = other.bits();
        let both = !fa & !fb;
        let conflict = if prefer_or { a | b } else { a & b };
        let bits = (both & conflict) | (fb & a) | (fa & b);
        PinState::from_parts(bits, fa & fb)
    }

    /// The raw 32-bit word (value bits low, disconnected flags high).
    pub const fn to_word(self) -> u32 {
        self.0
    }

    /// The inverse of [`PinState::to_word`].
    pub const fn from_word(word: u32) -> PinState {
        PinState::from_parts(word as u16, (word >> 16) as u16)
    }

    /// The low `width` bits as text, most significant first: `0`, `1`, or
    /// `z` for disconnected.
    pub fn to_bit_string(self, width: u32) -> String {
        (0..width.min(MAX_BITS))
            .rev()
            .map(|i| {
                if (self.floating() >> i) & 1 == 1 {
                    'z'
                } else if self.bit(i) {
                    '1'
                } else {
                    '0'
                }
            })
            .collect()
    }
}

impl std::fmt::Debug for PinState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PinState({})", self.to_bit_string(MAX_BITS))
    }
}

/// Mask of the low `width` bits (`width` up to 16).
pub const fn mask(width: u32) -> u16 {
    if width >= MAX_BITS {
        u16::MAX
    } else {
        (1u16 << width) - 1
    }
}

/// The NAND gate, the only primitive logic gate.
pub const fn nand(a: PinState, b: PinState) -> PinState {
    PinState((!(a.0 & b.0)) & 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nand_truth_table() {
        let (l, h) = (PinState::LOW, PinState::HIGH);
        assert_eq!(nand(l, l), h);
        assert_eq!(nand(l, h), h);
        assert_eq!(nand(h, l), h);
        assert_eq!(nand(h, h), l);
    }

    #[test]
    fn disconnected_reads_as_zero() {
        let d = PinState::DISCONNECTED;
        assert_eq!(d.bits(), 0);
        assert_eq!(nand(d, PinState::HIGH), PinState::HIGH);
        assert!(!d.is_high());
        assert!(d.any_disconnected(1));
    }

    #[test]
    fn value_and_signed() {
        let s = PinState::from_value(0xF3, 8);
        assert_eq!(s.value(8), 0xF3);
        assert_eq!(s.signed(8), -13);
        assert_eq!(s.value(4), 3);
        assert_eq!(PinState::from_value(0x1_2345, 16).value(16), 0x2345);
    }

    #[test]
    fn resolve_prefers_connected_driver() {
        let d = PinState::DISCONNECTED;
        let one = PinState::HIGH;
        assert_eq!(d.resolve(one, false), one);
        assert_eq!(one.resolve(d, false), one);
        assert_eq!(PinState::LOW.resolve(one, true), one);
        assert_eq!(PinState::LOW.resolve(one, false), PinState::LOW);
        assert!(d.resolve(d, true).any_disconnected(1));
    }

    #[test]
    fn slice_and_concat() {
        let s = PinState::from_value(0xA5, 8);
        assert_eq!(s.slice(4, 4).value(4), 0xA);
        assert_eq!(s.slice(0, 4).value(4), 0x5);
        let c = PinState::concat(s.slice(0, 4), 4, s.slice(4, 4), 4);
        assert_eq!(c, s);
        let wide = PinState::concat(PinState::from_value(0x34, 8), 8, PinState::from_value(0x12, 8), 8);
        assert_eq!(wide.value(16), 0x1234);
    }

    #[test]
    fn word_round_trip() {
        let s = PinState::from_parts(0b1010, 0b0110);
        assert_eq!(PinState::from_word(s.to_word()), s);
        assert_eq!(s.bits(), 0b1000);
    }

    #[test]
    fn bit_string() {
        assert_eq!(PinState::from_parts(0b101, 0b010).to_bit_string(3), "1z1");
        assert_eq!(PinState::from_value(5, 4).to_bit_string(4), "0101");
    }
}
