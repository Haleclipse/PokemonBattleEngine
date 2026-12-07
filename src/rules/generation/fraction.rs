//! `Fraction`: the ratios the rules are written in.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fraction {
    pub numerator: u16,
    pub denominator: u16,
}

impl Fraction {
    pub const ZERO: Self = Self::new(0, 1);
    pub const ONE: Self = Self::new(1, 1);

    pub const fn new(numerator: u16, denominator: u16) -> Self {
        if denominator == 0 {
            panic!("fraction denominator must be non-zero");
        }
        Self {
            numerator,
            denominator,
        }
    }

    pub fn apply_u32(self, value: u32) -> u32 {
        value.saturating_mul(self.numerator as u32) / self.denominator as u32
    }

    pub fn apply_u16(self, value: u16) -> u16 {
        self.apply_u32(u32::from(value)).min(u32::from(u16::MAX)) as u16
    }

    pub fn multiply(self, other: Self) -> Self {
        Self::new(
            self.numerator.saturating_mul(other.numerator),
            self.denominator.saturating_mul(other.denominator),
        )
    }

    pub const fn is_zero(self) -> bool {
        self.numerator == 0
    }
}
