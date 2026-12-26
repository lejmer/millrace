use millrace_export::{Encoding, Output, Publication, Receipt, Selection, Writer};
use millrace_results::{Batch, Cell::U64, Schema, table};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

#[derive(Clone, Copy)]
enum Fault {
    Write,
    Finish,
    None,
}

struct Stub(Fault, Output);

impl Encoding for Fault {
    fn extension(&self) -> &'static str {
        "bin"
    }

    fn batches_per_file(&self) -> usize {
        2
    }

    fn encode(&self, _: &Schema, out: Output) -> io::Result<Box<dyn Writer>> {
        Ok(Box::new(Stub(*self, out)))
    }
}

impl Writer for Stub {
    fn write(&mut self, _: &Batch) -> io::Result<()> {
        self.1.write_all(b"row")?;

        if matches!(self.0, Fault::Write) {
            return Err(io::ErrorKind::StorageFull.into());
        }

        Ok(())
    }

    fn finish(self: Box<Self>) -> io::Result<Receipt> {
        if matches!(self.0, Fault::Finish) {
            return Err(io::ErrorKind::StorageFull.into());
        }

        self.1.finish()
    }
}

fn open(path: &Path, fault: Fault) -> Publication {
    Publication::create(
        path,
        Box::new(fault),
        vec![table!("facts","Facts",[id],[],id:U64)],
        &Selection { rows: 1, ..Default::default() },
    )
    .unwrap()
}

#[test]
fn failed_writes_poison_the_sink_and_never_publish() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("run");

    for fault in [Fault::Write, Fault::Finish] {
        let mut p = open(&target, fault);
        let write = p.data.push(0, &[U64(42)]);

        if matches!(fault, Fault::Write) {
            assert_eq!(write.unwrap_err().kind(), io::ErrorKind::StorageFull);
            assert_eq!(p.data.push(0, &[U64(43)]).unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        } else {
            write.unwrap();
        }

        assert!(p.finish("run", "completed", serde_json::json!({})).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn concurrent_publishers_cannot_overwrite_the_winner() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("run");
    let mut first = open(&target, Fault::None);
    let second = open(&target, Fault::None);

    for id in 0..5 {
        first.data.push(0, &[U64(id)]).unwrap();
    }

    let manifest = first.finish("run", "completed", serde_json::json!({})).unwrap();
    let read = || fs::read(target.join("manifest.json")).unwrap();
    let bytes = read();

    assert_eq!(manifest.tables[0].rows, 5);

    assert_eq!(
        manifest.tables[0].storage.files().map(|r| r.bytes).collect::<Vec<_>>(),
        [6, 6, 3]
    );

    assert!(second.finish("run", "completed", serde_json::json!({})).is_err());
    assert_eq!(bytes, read());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
