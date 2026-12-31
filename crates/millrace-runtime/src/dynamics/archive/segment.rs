//! One append-only stream per venue. FIFO clearing makes the fill ID a
//! sorted search key even when different venues settle in reverse order.
use super::{Seal, invalid};
use millrace_markets::Trade;
use sha2::{Digest, Sha256};
use std::io::{self, Read, Seek, SeekFrom, Write};

pub(super) type Hash = [u8; 32];

// A fixed-width bincode (u64, Trade) with a present settlement time.
// Check the encoder length, never rely on Rust layout.
const PAYLOAD: usize = 8 + 3 * 8 + 5 * 8 + 3 * (8 + 8) + 1;
const BODY: usize = 32 + PAYLOAD;
pub(super) const ROW: usize = BODY + 32;

pub(super) fn offset(index: u64) -> io::Result<u64> {
    index
        .checked_mul(ROW as u64)
        .and_then(|v| v.checked_add(32))
        .ok_or_else(invalid)
}

pub(super) fn read(input: &mut impl Read, venue: usize, previous: Option<Hash>) -> io::Result<(usize, Trade, Hash)> {
    let mut bytes = [0; ROW];

    input.read_exact(&mut bytes)?;

    let hash: Hash = Sha256::digest(&bytes[..BODY]).into();

    if bytes[BODY..] != hash || previous.is_some_and(|p| p != bytes[..32]) {
        return Err(invalid());
    }

    let (id, trade): (usize, Trade) = bincode::deserialize(&bytes[32..BODY]).map_err(|_| invalid())?;

    if trade.venue != venue || trade.settled.is_none_or(|at| at < trade.due) {
        return Err(invalid());
    }

    Ok((id, trade, hash))
}

/// Check the pinned extent in constant time. A complete historical
/// scan additionally checks every intervening record and chain link.
pub(super) fn verify(file: &mut (impl Read + Seek), venue: usize, identity: Hash, cut: Seal) -> io::Result<()> {
    let mut header = [0; 32];

    file.read_exact(&mut header)?;

    if header != identity || (cut.count == 0) != cut.last.is_none() {
        return Err(invalid());
    }

    if let Some(last) = cut.last {
        file.seek(SeekFrom::Start(offset(cut.count - 1)?))?;

        let (id, _, digest) = read(file, venue, None)?;

        if id != last || digest != cut.digest {
            return Err(invalid());
        }
    } else if cut.digest != identity {
        return Err(invalid());
    }

    Ok(())
}

pub(super) fn append(
    file: &mut (impl Read + Write + Seek),
    cut: Seal,
    id: usize,
    trade: Trade,
    at_end: &mut bool,
) -> io::Result<Seal> {
    if cut.last.is_some_and(|last| id <= last) {
        return Err(invalid());
    }

    let mut row = [0; ROW];

    row[..32].copy_from_slice(&cut.digest);

    let mut target = &mut row[32..BODY];

    bincode::serialize_into(&mut target, &(id, trade)).map_err(|_| invalid())?;

    if !target.is_empty() {
        return Err(invalid());
    }

    let digest: Hash = Sha256::digest(&row[..BODY]).into();

    row[BODY..].copy_from_slice(&digest);

    // A previous attempt (or a newer checkpoint) can own bytes beyond
    // this cut. Reuse an identical suffix, never overwrite a divergent one.
    let mut used = 0;

    if !*at_end {
        let start = offset(cut.count)?;
        let end = file.seek(SeekFrom::End(0))?;
        let mut existing = [0; ROW];

        used = end.checked_sub(start).ok_or_else(invalid)?.min(ROW as u64) as usize;

        file.seek(SeekFrom::Start(start))?;
        file.read_exact(&mut existing[..used])?;

        if existing[..used] != row[..used] {
            return Err(invalid());
        }
    }

    if used < ROW {
        file.write_all(&row[used..])?;
        *at_end = true;
    }

    Ok(Seal { count: cut.count + 1, last: Some(id), digest })
}

#[cfg(test)]
mod tests {
    use super::*;
    use millrace_symbols::dynamics::Time;
    use std::io::Cursor;

    #[test]
    fn short_write_at_every_byte_boundary_resumes_exactly_once() {
        let trade = Trade {
            venue: 0,
            buy: 1,
            sell: 2,
            price: 99,
            quantity: 1,
            amount: 99,
            fee: 1,
            collateral: 10,
            filled: Time::new(1, 0),
            due: Time::new(3, 0),
            settled: Some(Time::new(3, 0)),
        };

        let start = Seal { count: 0, last: None, digest: [0; 32] };
        let mut complete = Cursor::new(vec![0; 32]);
        let cut = append(&mut complete, start, 0, trade, &mut false).unwrap();

        for n in 0..ROW {
            let mut storage = vec![0; 32 + n];
            let mut limited = Cursor::new(storage.as_mut_slice());

            limited.set_position(32);

            let err = append(&mut limited, start, 0, trade, &mut true).unwrap_err();

            assert_eq!(err.kind(), io::ErrorKind::WriteZero);

            let mut recovered = Cursor::new(storage);

            verify(&mut recovered, 0, [0; 32], start).unwrap();

            let restored = append(&mut recovered, start, 0, trade, &mut false).unwrap();

            assert_eq!(restored.digest, cut.digest);
            assert_eq!(recovered.into_inner(), *complete.get_ref());
        }
    }
}
