use super::{CSV, Csv, Error, Limits, mapping, read};
use millrace_base::Cancellation;
use millrace_import::{Batch, Bytes, provider::*};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;

struct Database {
    cursor: usize,
    change: bool,
}

impl Transaction for Database {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            consistency: Consistency::Snapshot,
            ordered: true,
            projection: true,
            seek: false,
            replay: false,
            cancellation: true,
        }
    }

    fn revision(&self) -> [u8; 32] {
        [u8::from(self.change && self.cursor > 1); 32]
    }

    fn read(&mut self, out: &mut Batch<'_>, stop: &dyn Cancellation) -> Result<usize, Error> {
        let data = [
            [Some(10450), Some(11), Some(10), Some(0)],
            [Some(10100), Some(12), Some(10), Some(1)],
            [None, Some(14), Some(14), Some(0)],
        ];

        let indices = out.resolve(&["price", "release", "tick", "rev"])?;
        let rows = &data[self.cursor..data.len().min(self.cursor + out.batch_size())];

        for row in rows {
            stop.check()?;

            for (field, &index) in indices.iter().enumerate() {
                out.push(field, row[index])?;
            }
        }

        self.cursor += rows.len();

        Ok(rows.len())
    }
}

struct Forward {
    packets: VecDeque<Result<Packet, Error>>,
    resumes: Vec<u64>,
}

impl Forward {
    fn new() -> Self {
        let bytes = Bytes::from_static(CSV.as_bytes());

        Self {
            packets: VecDeque::from([
                Ok(Packet { offset: 0, bytes: bytes.slice(..30) }),
                Err(Error::Disconnected),
                Ok(Packet { offset: 0, bytes: bytes.slice(..30) }),
                Ok(Packet { offset: 25, bytes: bytes.slice(25..) }),
            ]),
            resumes: vec![],
        }
    }
}

impl Feed for Forward {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            consistency: Consistency::Recorded,
            ordered: true,
            projection: false,
            seek: false,
            replay: false,
            cancellation: true,
        }
    }

    fn manifest(&self) -> Manifest {
        Manifest {
            revision: [5; 32],
            length: CSV.len() as u64,
            sha256: Sha256::digest(CSV.as_bytes()).into(),
        }
    }

    fn next(&mut self, _: usize, stop: &dyn Cancellation) -> Result<Option<Packet>, Error> {
        stop.check()?;

        self.packets.pop_front().transpose()
    }

    fn reconnect(&mut self, received: u64, _: &dyn Cancellation) -> Result<(), Error> {
        self.resumes.push(received);

        Ok(())
    }
}

#[test]
fn one_snapshot_and_captured_replay_agree_across_revisions() {
    let limits = Limits { batch: 1, ..Default::default() };
    let projection = mapping();
    let mut db = Database { cursor: 0, change: false };
    let request = Requirements { projection: true, ..Default::default() };
    let data = project(&mut db, request, &projection, limits, &|| false).unwrap();

    let (manifest, bytes, digest) = {
        let mut feed = Forward::new();
        let recording = Capture::record(&mut feed, Requirements::default(), limits, 2, &|| false).unwrap();

        assert_eq!(feed.resumes, [30]);

        let parsed = recording.replay(&Csv::default(), &projection, limits, &|| false).unwrap();

        (recording.manifest(), recording.bytes(), parsed.fingerprint())
    };

    let captured = Capture::restore(manifest, bytes, limits, &|| false).unwrap();

    let replay = captured
        .replay(&Csv::default(), &projection, Limits::default(), &|| false)
        .unwrap();

    assert_eq!(replay.fingerprint(), digest);
    assert_ne!(data.fingerprint(), digest);

    for tick in [10, 11, 12, 14] {
        assert_eq!(read(&replay, tick), read(&data, tick));
    }
}

#[test]
fn reject_unsupported_access_before_reads_and_abort_changed_transactions() {
    let limits = Limits { batch: 1, ..Default::default() };
    let mut db = Database { cursor: 0, change: true };
    let seek = Requirements { seek: true, ..Default::default() };

    assert!(matches!(
        project(&mut db, seek, &mapping(), limits, &|| false),
        Err(Error::Capability)
    ));

    assert_eq!(db.cursor, 0);

    let mut feed = Forward::new();

    assert!(matches!(
        Capture::record(&mut feed, seek, limits, 2, &|| false),
        Err(Error::Capability)
    ));

    assert_eq!(feed.packets.len(), 4);

    assert!(matches!(
        project(&mut db, Requirements::default(), &mapping(), limits, &|| false),
        Err(Error::Changed)
    ));
}

#[test]
fn reject_corrupt_retries_gaps_budget_overruns_and_cancelled_captures() {
    let capture = |feed: &mut Forward| Capture::record(feed, Requirements::default(), Limits::default(), 2, &|| false);
    let mut bad = Forward::new();

    bad.packets[2] = Ok(Packet { offset: 0, bytes: Bytes::from_static(b"oops") });
    assert!(matches!(capture(&mut bad), Err(Error::Changed)));

    let mut gap = Forward::new();

    gap.packets[0].as_mut().unwrap().offset = 2;
    assert!(matches!(capture(&mut gap), Err(Error::Format)));

    let mut feed = Forward::new();

    assert!(matches!(
        Capture::record(
            &mut feed,
            Requirements::default(),
            Limits { bytes: 4, ..Default::default() },
            2,
            &|| false
        ),
        Err(Error::Budget)
    ));

    assert!(matches!(
        Capture::record(&mut feed, Requirements::default(), Limits::default(), 2, &|| true),
        Err(Error::Cancelled)
    ));

    assert!(matches!(
        Capture::record(&mut feed, Requirements::default(), Limits::default(), 0, &|| false),
        Err(Error::Disconnected)
    ));

    let recording = capture(&mut Forward::new()).unwrap();
    let mut altered = recording.bytes().to_vec();

    altered[4] ^= 1;

    assert!(matches!(
        Capture::restore(recording.manifest(), altered.into(), Limits::default(), &|| false),
        Err(Error::Changed)
    ));
}
