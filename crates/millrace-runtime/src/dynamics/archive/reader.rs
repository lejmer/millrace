use super::{Archive, Run, Seal, State, Trade, invalid, path, segment};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};

struct Cursor {
    input: BufReader<File>,
    cut: Seal,
    previous: segment::Hash,
    head: Option<(usize, Trade)>,
}

impl Cursor {
    fn advance(&mut self, venue: usize) -> io::Result<Option<usize>> {
        if self.cut.count == 0 {
            self.head = None;

            return Ok(None);
        }

        let (id, trade, hash) = segment::read(&mut self.input, venue as u32, Some(self.previous))?;

        self.cut.count -= 1;

        if self.head.is_some_and(|(prior, _)| id <= prior)
            || self.cut.count == 0 && (self.cut.last != Some(id) || hash != self.cut.digest)
        {
            return Err(invalid());
        }

        self.previous = hash;
        self.head = Some((id, trade));

        Ok(Some(id))
    }
}

/// A pinned cut with independent file handles. A slow reader never pins
/// prior batches in memory or blocks subsequent settlement.
pub struct SettledTrades {
    cursors: Vec<Cursor>,
    heap: BinaryHeap<Reverse<(usize, usize)>>,
}

impl SettledTrades {
    fn open(archive: &Archive) -> io::Result<Self> {
        let mut cursors = Vec::new();
        let mut heap = BinaryHeap::new();

        for (venue, &cut) in archive.cuts.iter().enumerate() {
            if cut.count == 0 {
                continue;
            }

            let mut input = BufReader::new(File::open(path(&archive.root, venue))?);
            let mut previous = [0; 32];

            input.read_exact(&mut previous)?;

            let mut cursor = Cursor { input, cut, previous, head: None };
            let id = cursor.advance(venue)?.ok_or_else(invalid)?;

            heap.push(Reverse((id, cursors.len())));
            cursors.push(cursor);
        }

        Ok(Self { cursors, heap })
    }
}

impl Iterator for SettledTrades {
    type Item = io::Result<(usize, Trade)>;

    fn next(&mut self) -> Option<Self::Item> {
        let Reverse((_, lane)) = self.heap.pop()?;
        let cursor = &mut self.cursors[lane];
        let row = cursor.head.expect("queued cursor");

        match cursor.advance(row.1.venue as usize) {
            Ok(Some(id)) => self.heap.push(Reverse((id, lane))),
            Ok(None) => {}
            Err(e) => {
                self.heap.clear();

                return Some(Err(e));
            }
        }

        Some(Ok(row))
    }
}

/// All fills at the selected cut, in stable trade ID order.
pub struct Trades<'a> {
    market: &'a State,
    settled: Option<SettledTrades>,
    next: usize,
}

impl Iterator for Trades<'_> {
    type Item = io::Result<Trade>;

    fn next(&mut self) -> Option<Self::Item> {
        let id = self.next;

        if id == self.market.trade_count() {
            return None;
        }

        self.next += 1;

        if let Some(t) = self.market.resident(id) {
            return Some(Ok(*t));
        }

        match self.settled.as_mut().and_then(Iterator::next) {
            Some(Ok((key, t))) if key == id => Some(Ok(t)),
            Some(Err(e)) => Some(Err(e)),
            _ => Some(Err(invalid())),
        }
    }
}

impl Run<'_> {
    pub fn archived_settlements(&self) -> io::Result<Option<SettledTrades>> {
        self.archive.as_deref().map(SettledTrades::open).transpose()
    }

    pub fn trades(&self) -> io::Result<Trades<'_>> {
        Ok(Trades {
            market: self.market(),
            settled: self.archived_settlements()?,
            next: 0,
        })
    }

    /// Direct resident lookup or binary search within sorted venue logs.
    /// For an integrity scan of every link, consume trades() instead.
    pub fn trade(&self, id: usize) -> io::Result<Option<Trade>> {
        if id >= self.market().trade_count() {
            return Ok(None);
        }

        if let Some(trade) = self.market().resident(id) {
            return Ok(Some(*trade));
        }

        let archive = self.archive.as_ref().ok_or_else(invalid)?;

        for (venue, cut) in archive.cuts.iter().enumerate() {
            if cut.last.is_none_or(|last| id > last) {
                continue;
            }

            let mut file = File::open(path(&archive.root, venue))?;

            let (mut low, mut high) = (0, cut.count);

            while low < high {
                let mid = low + (high - low) / 2;

                file.seek(SeekFrom::Start(segment::offset(mid)?))?;

                let (key, trade, _) = segment::read(&mut file, venue as u32, None)?;

                match key.cmp(&id) {
                    std::cmp::Ordering::Less => low = mid + 1,
                    std::cmp::Ordering::Greater => high = mid,
                    std::cmp::Ordering::Equal => return Ok(Some(trade)),
                }
            }
        }

        Err(invalid())
    }
}
