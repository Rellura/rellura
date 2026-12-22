// SPDX-License-Identifier: GPL-3.0-or-later
//! Media positions are pipeline time, not civil time.
//!
//! A `Nanoseconds` value is an offset on the stream. It is not an instant and
//! it has no time zone.

/// Offset from the start of a stream, in nanoseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Nanoseconds(i64);

impl Nanoseconds {
    pub const fn from_nanos(value: i64) -> Self {
        Self(value)
    }

    /// Whole seconds. Saturates instead of wrapping a hostile length.
    pub const fn from_secs(seconds: i64) -> Self {
        Self(seconds.saturating_mul(1_000_000_000))
    }

    pub const fn get(self) -> i64 {
        self.0
    }

    pub const fn saturating_add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_is_one_billion_nanoseconds() {
        assert_eq!(Nanoseconds::from_secs(1).get(), 1_000_000_000);
    }

    #[test]
    fn addition_does_not_wrap() {
        let sum = Nanoseconds::from_nanos(i64::MAX).saturating_add(Nanoseconds::from_nanos(1));
        assert_eq!(sum.get(), i64::MAX);
    }
}
