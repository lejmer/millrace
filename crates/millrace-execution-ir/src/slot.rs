use std::num::NonZeroU32;

// Store index + 1 so an absent reference fits in the same four bytes.
// The maximum row count is u32::MAX. Stable economic IDs stay independent.
macro_rules! slot {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
        pub struct $name(NonZeroU32);

        impl $name {
            pub fn new(index: usize) -> Option<Self> {
                let one_based = u32::try_from(index).ok()?.checked_add(1)?;
                Some(Self(NonZeroU32::new(one_based)?))
            }
            pub fn index(self) -> usize {
                (self.0.get() - 1) as usize
            }
        }
    };
}

slot!(AccountSlot);

slot!(AdvanceSlot);

slot!(ClaimSlot);

slot!(DeliverySlot);

slot!(NoticeSlot);

slot!(ReaderSlot);

#[cfg(test)]
mod tests {
    use super::{AccountSlot, ClaimSlot, DeliverySlot, NoticeSlot, ReaderSlot};

    #[test]
    fn zero_is_reserved_without_losing_the_first_or_last_row() {
        let limit = u32::MAX as usize;

        assert_eq!(AccountSlot::new(0).unwrap().index(), 0);
        assert_eq!(ClaimSlot::new(limit - 1).unwrap().index(), limit - 1);
        assert!(DeliverySlot::new(limit).is_none());
        assert!(ReaderSlot::new(usize::MAX).is_none());
        assert_eq!(size_of::<Option<NoticeSlot>>(), 4);
    }
}
