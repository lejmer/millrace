use std::num::NonZeroUsize;

use millrace_bytecode::{
    BytecodeBank, BytecodeColumnSlot, BytecodeConstants, BytecodeOperand, BytecodeRegister,
    BytecodeRegisters, BytecodeShape,
};
use millrace_numerics::Rational;

#[test]
fn scalar_sources_broadcast_without_vector_slots() {
    let literal = BytecodeOperand::<Rational>::Constant(0);
    let scalar = BytecodeOperand::from(BytecodeRegister::<Rational>::scalar(0));
    let input = BytecodeOperand::<Rational>::Column(BytecodeColumnSlot(0));
    let vector = BytecodeOperand::from(BytecodeRegister::<Rational>::vector(0));
    assert_eq!(literal.shape(), BytecodeShape::Scalar);
    assert_eq!(scalar.shape(), BytecodeShape::Scalar);
    assert_eq!(input.shape(), BytecodeShape::Vector);
    assert_eq!(vector.shape(), BytecodeShape::Vector);
    let constants = BytecodeConstants {
        integers: Box::new([-3, 5]),
        rationals: Box::new([Rational::new(1, 3).unwrap()]),
        booleans: Box::new([false]),
    };
    assert_eq!(constants.allocated_bytes(), 2 * 8 + 16 + 1);
    let registers = BytecodeRegisters {
        rationals: BytecodeBank {
            scalars: 1,
            vectors: 0,
        },
        ..Default::default()
    };
    for width in [1, 65, 1024, usize::MAX] {
        assert_eq!(
            registers.payload_bytes(NonZeroUsize::new(width).unwrap()),
            Some(16)
        );
    }
}

#[test]
fn every_mask_starts_on_a_word_boundary_and_has_its_own_tail() {
    let registers = BytecodeRegisters {
        integers: BytecodeBank {
            scalars: 2,
            vectors: 1,
        },
        rationals: BytecodeBank {
            scalars: 1,
            vectors: 2,
        },
        booleans: BytecodeBank {
            scalars: 3,
            vectors: 4,
        },
    };
    for (width, words) in [(1, 1), (63, 1), (64, 1), (65, 2), (128, 2), (129, 3)] {
        let expected = 35 + 40 * width + 4 * 8 * words;
        assert_eq!(
            registers.payload_bytes(NonZeroUsize::new(width).unwrap()),
            Some(expected)
        );
    }
}

#[test]
fn impossible_register_payloads_do_not_wrap() {
    let registers = BytecodeRegisters {
        integers: BytecodeBank {
            scalars: 0,
            vectors: 1,
        },
        ..Default::default()
    };
    for width in [isize::MAX as usize / 8 + 1, usize::MAX] {
        assert_eq!(
            registers.payload_bytes(NonZeroUsize::new(width).unwrap()),
            None
        );
    }
}
