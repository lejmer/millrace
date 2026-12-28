use super::*;
use millrace_base::Cancellation;
use millrace_import::{Batch, Input, Reader, load_indexed};
use std::io::{Read, Seek, Write};

#[test]
fn memory_and_indexed_readers_pin_identical_contents() {
    let csv = CSV.replace("unrelated", &"a".repeat(540000));
    let bytes = prices();
    let csv_reader = Csv::default();
    let projected = millrace_import_parquet::Window::new(0..13);

    let inputs: [(&[u8], &dyn Reader); 3] = [
        (csv.as_bytes(), &csv_reader),
        (&bytes, &Parquet),
        (&bytes, &projected),
    ];

    for (data, reader) in inputs {
        let limits = Limits::default();
        let mut file = tempfile::tempfile().unwrap();

        file.write_all(data).unwrap();

        let a = load(data, reader, &mapping(), limits, &|| false).unwrap();
        let b = load_indexed(file, reader, &mapping(), limits, &|| false).unwrap();

        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_eq!(read(&a, 12), read(&b, 12));
    }
}

struct Replace(std::fs::File);

impl Reader for Replace {
    fn identity(&self) -> Vec<u8> {
        b"overwrite while decoding".to_vec()
    }

    fn decode(&self, input: Input, _: &mut Batch<'_>, _: &dyn Cancellation) -> Result<(), Error> {
        let mut cursor = input.reader(256 * 1024 - 1)?;
        let mut two = [0; 2];

        cursor.read_exact(&mut two)?;
        assert_eq!(two, [1, 2]);
        assert_eq!(input.bytes(256 * 1024 - 1, 2)?.as_ref(), two);
        assert!(input.bytes(u64::MAX, 1).is_err());
        assert!(input.bytes(0, usize::MAX).is_err());

        let mut file = &self.0;

        file.rewind()?;
        file.write_all(&[7])?;
        file.flush()?;

        // Evict any cached copy of the first block before reading it again.
        assert_eq!(input.bytes(256 * 1024, 1)?[0], 2);
        input.bytes(0, 1)?;

        panic!("rewritten block was accepted")
    }
}

#[test]
fn never_decode_bytes_from_a_different_capture() {
    let mut file = tempfile::tempfile().unwrap();

    file.write_all(&vec![1; 256 * 1024]).unwrap();
    file.write_all(&[2]).unwrap();

    let edit = Replace(file.try_clone().unwrap());

    assert!(
        matches!(load_indexed(file,&edit,&mapping(),Limits::default(),&||false),Err(Error::Io(e)) if e.kind()==std::io::ErrorKind::InvalidData)
    );
}
