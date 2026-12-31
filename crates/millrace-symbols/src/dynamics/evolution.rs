use serde::{Deserialize, Serialize};

/// Absolute coordinates, never rounded interval lengths. A plateau emits
/// an empty interval even across an unrelated scheduler interruption.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Quantization {
    Exact,
    Floor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimeChange {
    pub process: usize,
    pub ticks_per_unit: u32,
    pub quantization: Quantization,
}

impl TimeChange {
    /// Multiply the exact binary64 significand in integer space. Rounding
    /// the product in floating point could cross an operational tick.
    pub fn coordinate(self, value: f64) -> Option<u64> {
        if self.ticks_per_unit == 0 || !value.is_finite() || value < 0.0 {
            return None;
        }

        if value == 0.0 {
            return Some(0);
        }

        let bits = value.to_bits();
        let exponent = (bits >> 52) as i32;
        let fraction = bits & ((1u64 << 52) - 1);

        let mantissa = if exponent == 0 {
            fraction
        } else {
            fraction | (1 << 52)
        };

        let product = u128::from(mantissa) * u128::from(self.ticks_per_unit);
        let shift = 1075 - exponent.max(1);

        let ticks = if shift > 0 {
            if self.quantization == Quantization::Exact && product.trailing_zeros() < shift as u32 {
                return None;
            }

            product.checked_shr(shift as u32).unwrap_or(0)
        } else {
            // A normal significand has 53 bits. Larger shifts cannot fit an int tick.
            if -shift > (i64::BITS - 1 - f64::MANTISSA_DIGITS) as i32 {
                return None;
            }

            product << (-shift)
        };

        (ticks <= i64::MAX as u128).then_some(ticks as u64)
    }
}
