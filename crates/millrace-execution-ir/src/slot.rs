use std::num::NonZeroUsize;

// Store index + 1 so an absent reference fits in one machine word.
// Stable economic IDs stay independent of these private table offsets.
macro_rules! slot {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
        pub struct $name(NonZeroUsize);

        impl $name {
            pub fn new(index: usize) -> Option<Self> {
                let one_based = index.checked_add(1)?;
                Some(Self(NonZeroUsize::new(one_based)?))
            }
            pub fn index(self) -> usize {
                self.0.get() - 1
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
        let limit = usize::MAX;

        assert_eq!(AccountSlot::new(0).unwrap().index(), 0);
        assert_eq!(ClaimSlot::new(limit - 1).unwrap().index(), limit - 1);
        assert!(DeliverySlot::new(limit).is_none());
        assert!(ReaderSlot::new(usize::MAX).is_none());
        assert_eq!(size_of::<Option<NoticeSlot>>(), size_of::<usize>());
    }
}
