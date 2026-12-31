use crate::{partition::Mask, search::bits};

const WIDTH: usize = usize::BITS as usize;

/// Positions follow MinimalSearch::candidates. Small searches keep the
/// complete mask inline. The wide path allocates one word per WIDTH bits.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CandidateSet(Storage);

#[derive(Clone, Debug, Eq, PartialEq)]
enum Storage {
    Inline(usize),
    Wide(Box<[usize]>),
}

impl From<usize> for CandidateSet {
    fn from(word: usize) -> Self {
        Self(Storage::Inline(word))
    }
}

impl Mask for CandidateSet {
    fn empty(count: usize) -> Self {
        if count <= WIDTH {
            return Self::from(0);
        }

        Self(Storage::Wide(vec![0; count.div_ceil(WIDTH)].into_boxed_slice()))
    }

    fn insert(&mut self, bit: usize) {
        *self.word_mut(bit) |= 1 << (bit % WIDTH);
    }
}

impl CandidateSet {
    pub(super) fn all(count: usize) -> Self {
        let mut result = Self::empty(count);

        for bit in 0..count {
            result.insert(bit);
        }

        result
    }

    pub(super) fn words(&self) -> &[usize] {
        match &self.0 {
            Storage::Inline(value) => std::slice::from_ref(value),
            Storage::Wide(words) => words,
        }
    }

    fn word_mut(&mut self, bit: usize) -> &mut usize {
        match &mut self.0 {
            Storage::Inline(value) => value,
            Storage::Wide(words) => &mut words[bit / WIDTH],
        }
    }

    pub(super) fn remove(&mut self, bit: usize) {
        *self.word_mut(bit) &= !(1 << (bit % WIDTH));
    }

    pub fn contains(&self, bit: usize) -> bool {
        self.words()
            .get(bit / WIDTH)
            .is_some_and(|word| word & (1 << (bit % WIDTH)) != 0)
    }

    pub fn indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.words()
            .iter()
            .enumerate()
            .flat_map(|(i, &word)| bits(word).map(move |bit| i * WIDTH + bit))
    }

    pub fn as_word(&self) -> Option<usize> {
        self.words()[1..].iter().all(|&word| word == 0).then_some(self.words()[0])
    }

    pub(super) fn covers(&self, required: &Self) -> bool {
        required
            .words()
            .iter()
            .enumerate()
            .all(|(i, &word)| word & !self.words().get(i).copied().unwrap_or(0) == 0)
    }
}
