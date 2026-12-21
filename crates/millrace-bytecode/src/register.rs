use std::marker::PhantomData;
use std::num::NonZeroUsize;

use millrace_numerics::Rational;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BytecodeShape {
    Scalar,
    Vector,
}

/// A physical slot in the bank selected by T and shape. A Boolean
/// vector names a packed mask. Different banks can reuse the same index.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct BytecodeRegister<T> {
    pub shape: BytecodeShape,
    pub index: u32,
    domain: PhantomData<T>,
}

// The instruction already identifies the domain. Keep register dumps compact.
impl<T> std::fmt::Debug for BytecodeRegister<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}({})", self.shape, self.index)
    }
}

impl<T> BytecodeRegister<T> {
    pub const fn scalar(index: u32) -> Self {
        Self {
            shape: BytecodeShape::Scalar,
            index,
            domain: PhantomData,
        }
    }

    pub const fn vector(index: u32) -> Self {
        Self {
            shape: BytecodeShape::Vector,
            index,
            domain: PhantomData,
        }
    }
}

/// Physical slot counts, independent of the worker's block width.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BytecodeBank {
    pub scalars: u32,
    pub vectors: u32,
}

impl BytecodeBank {
    fn payload_bytes(
        self,
        vector_elements: usize,
        element_size: usize,
        scalar_size: usize,
    ) -> Option<usize> {
        let scalars = (self.scalars as usize).checked_mul(scalar_size)?;
        let vectors = (self.vectors as usize)
            .checked_mul(vector_elements)?
            .checked_mul(element_size)?;
        scalars.checked_add(vectors)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BytecodeRegisters {
    pub integers: BytecodeBank,
    pub rationals: BytecodeBank,
    pub booleans: BytecodeBank,
}

impl BytecodeRegisters {
    /// Worker payload only, excluding alignment, control stack and staging.
    /// Each packed mask starts on a new word. Reject sizes exceeding the
    /// addressable range of one Rust allocation.
    pub fn payload_bytes(self, width: NonZeroUsize) -> Option<usize> {
        let lanes = width.get();
        let integers = self
            .integers
            .payload_bytes(lanes, size_of::<i64>(), size_of::<i64>())?;
        let rationals =
            self.rationals
                .payload_bytes(lanes, size_of::<Rational>(), size_of::<Rational>())?;
        let words = lanes.div_ceil(u64::BITS as usize);
        let booleans = self
            .booleans
            .payload_bytes(words, size_of::<u64>(), size_of::<bool>())?;
        integers
            .checked_add(rationals)?
            .checked_add(booleans)
            .filter(|&bytes| bytes <= isize::MAX as usize)
    }
}
