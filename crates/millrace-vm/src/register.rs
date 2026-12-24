use millrace_bytecode::{
    BytecodeBank, BytecodeBinary, BytecodeOperand, BytecodeRegister, BytecodeShape,
};
use millrace_numerics::{ArithmeticError, Rational};

use crate::batch::Layout;
use crate::mask::{Active, words};

pub(super) struct Registers {
    pub integers: Bank<i64>,
    pub rationals: Bank<Rational>,
    pub booleans: Bank<bool>,
}

impl Registers {
    pub fn new(layout: &Layout, width: usize) -> Self {
        Self {
            integers: Bank::new(layout.banks.integers, width, 0, 0),
            rationals: Bank::new(layout.banks.rationals, width, 0.into(), 0.into()),
            booleans: Bank::new(layout.banks.booleans, words(width), false, 0),
        }
    }
}

pub(super) trait Element: Copy {
    type Word: Copy;
    fn read(data: &[Self::Word], offset: usize, lane: usize) -> Self;
    fn write(data: &mut [Self::Word], offset: usize, lane: usize, value: Self);
}

trait Numeric: Copy {}
impl Numeric for i64 {}
impl Numeric for Rational {}

impl<T: Numeric> Element for T {
    type Word = T;
    fn read(data: &[T], offset: usize, lane: usize) -> Self {
        data[offset + lane]
    }
    fn write(data: &mut [T], offset: usize, lane: usize, value: Self) {
        data[offset + lane] = value;
    }
}

impl Element for bool {
    type Word = u64;
    fn read(data: &[u64], offset: usize, lane: usize) -> Self {
        data[offset + lane / 64] & (1 << (lane % 64)) != 0
    }
    fn write(data: &mut [u64], offset: usize, lane: usize, value: Self) {
        let word = &mut data[offset + lane / 64];
        let bit = 1 << (lane % 64);
        if value {
            *word |= bit;
        } else {
            *word &= !bit;
        }
    }
}

pub(super) struct Bank<T: Element> {
    scalars: Box<[T]>,
    vectors: Box<[T::Word]>,
    stride: usize,
}

#[derive(Clone, Copy)]
pub(super) enum Read<T> {
    Scalar(T),
    Vector(usize),
}

impl<T: Element> Bank<T> {
    fn new(count: BytecodeBank, stride: usize, zero: T, empty: T::Word) -> Self {
        Self {
            scalars: vec![zero; count.scalars as usize].into_boxed_slice(),
            vectors: vec![empty; stride * count.vectors as usize].into_boxed_slice(),
            stride,
        }
    }

    pub fn resolve(&self, operand: BytecodeOperand<T>, layout: &Layout, pool: &[T]) -> Read<T> {
        match operand {
            BytecodeOperand::Constant(index) => Read::Scalar(pool[index as usize]),
            BytecodeOperand::Column(slot) => {
                Read::Vector(layout.columns[slot.0 as usize].slot * self.stride)
            }
            BytecodeOperand::Register(register) => match register.shape {
                BytecodeShape::Scalar => Read::Scalar(self.scalars[register.index as usize]),
                BytecodeShape::Vector => Read::Vector(register.index as usize * self.stride),
            },
        }
    }

    pub fn at(&self, value: Read<T>, lane: usize) -> T {
        match value {
            Read::Scalar(x) => x,
            Read::Vector(offset) => T::read(&self.vectors, offset, lane),
        }
    }

    pub fn put(&mut self, slot: usize, lane: usize, value: T) {
        T::write(&mut self.vectors, slot * self.stride, lane, value);
    }

    pub fn get(&self, slot: usize, lane: usize) -> T {
        T::read(&self.vectors, slot * self.stride, lane)
    }

    pub fn store(&mut self, slot: usize, source: Read<T>, active: Active<'_>) {
        match source {
            Read::Scalar(value) => active.each(|lane| self.put(slot, lane, value)),
            Read::Vector(offset) => active.each(|lane| {
                let value = T::read(&self.vectors, offset, lane);
                self.put(slot, lane, value);
            }),
        }
    }

    pub fn copy(&mut self, dst: BytecodeRegister<T>, source: Read<T>, active: Active<'_>) {
        match dst.shape {
            BytecodeShape::Scalar => {
                let Read::Scalar(value) = source else {
                    unreachable!("verified scalar copy")
                };
                self.scalars[dst.index as usize] = value;
            }
            BytecodeShape::Vector => self.store(dst.index as usize, source, active),
        }
    }

    pub fn convert<U: Element>(
        &mut self,
        dst: BytecodeRegister<T>,
        from: &Bank<U>,
        source: Read<U>,
        active: Active<'_>,
        convert: impl Fn(U) -> T,
    ) {
        match source {
            Read::Scalar(value) => self.scalars[dst.index as usize] = convert(value),
            Read::Vector(offset) => active.each(|lane| {
                self.put(
                    dst.index as usize,
                    lane,
                    convert(U::read(&from.vectors, offset, lane)),
                );
            }),
        }
    }
}

impl Bank<bool> {
    pub fn guard(&self, value: Read<bool>, index: usize) -> u64 {
        match value {
            Read::Scalar(true) => u64::MAX,
            Read::Scalar(false) => 0,
            Read::Vector(offset) => self.vectors[offset + index],
        }
    }
}

pub(super) type Fault = (usize, ArithmeticError);

impl<T: Element<Word = T> + Ord> Bank<T> {
    pub fn binary(
        &mut self,
        instruction: BytecodeBinary<T>,
        layout: &Layout,
        pool: &[T],
        active: Active<'_>,
        op: impl Fn(T, T) -> Result<T, ArithmeticError>,
    ) -> Result<(), Fault> {
        let a = self.resolve(instruction.left, layout, pool);
        let b = self.resolve(instruction.right, layout, pool);
        let dst = instruction.destination.index as usize;
        let data = &mut self.vectors;
        let base = dst * self.stride;
        match (a, b) {
            (Read::Scalar(x), Read::Scalar(y)) => {
                self.scalars[dst] =
                    op(x, y).map_err(|error| (active.first.expect("active instruction"), error))?;
                Ok(())
            }
            (Read::Vector(x), Read::Scalar(y)) => active.try_each(|i| {
                data[base + i] = op(data[x + i], y)?;
                Ok(())
            }),
            (Read::Scalar(x), Read::Vector(y)) => active.try_each(|i| {
                data[base + i] = op(x, data[y + i])?;
                Ok(())
            }),
            (Read::Vector(x), Read::Vector(y)) => active.try_each(|i| {
                data[base + i] = op(data[x + i], data[y + i])?;
                Ok(())
            }),
        }
    }

    pub fn greater(
        &self,
        instruction: BytecodeBinary<T, bool>,
        layout: &Layout,
        pool: &[T],
        active: Active<'_>,
        output: &mut Bank<bool>,
    ) {
        let a = self.resolve(instruction.left, layout, pool);
        let b = self.resolve(instruction.right, layout, pool);
        let dst = instruction.destination.index as usize;
        let data = &self.vectors;
        match (a, b) {
            (Read::Scalar(x), Read::Scalar(y)) => output.scalars[dst] = x > y,
            (Read::Vector(x), Read::Scalar(y)) => {
                active.each(|i| output.put(dst, i, data[x + i] > y))
            }
            (Read::Scalar(x), Read::Vector(y)) => {
                active.each(|i| output.put(dst, i, x > data[y + i]))
            }
            (Read::Vector(x), Read::Vector(y)) => {
                active.each(|i| output.put(dst, i, data[x + i] > data[y + i]))
            }
        }
    }
}
