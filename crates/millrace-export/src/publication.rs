use super::{Dataset, Factory, Manifest, Receipt, Schema, Selection, VERSION, Writer};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
use tempfile::{Builder, TempDir};

pub trait Encoding {
    /// Cap format-specific buffering such as per-group Parquet footer entries.
    fn batches_per_file(&self) -> usize {
        usize::MAX
    }

    fn extension(&self) -> &'static str;

    fn encode(&self, schema: &Schema, out: Output) -> io::Result<Box<dyn Writer>>;
}

/// Hash the exact encoded bytes as they leave the encoder.
pub struct Output {
    file: File,
    name: String,
    hash: Sha256,
    bytes: u64,
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = self.file.write(bytes)?;

        self.hash.update(&bytes[..n]);
        self.bytes += n as u64;

        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Output {
    pub fn finish(self) -> io::Result<Receipt> {
        self.file.sync_all()?;

        Ok(Receipt {
            file: self.name,
            sha256: format!("{:x}", self.hash.finalize()),
            bytes: self.bytes,
        })
    }
}

struct Directory {
    path: PathBuf,
    encoding: Box<dyn Encoding>,
}

fn filename(table: &str, part: usize, extension: &str) -> String {
    if part == 0 {
        format!("{table}.{extension}")
    } else {
        format!("{table}.{part:06}.{extension}")
    }
}

impl Factory for Directory {
    fn batches_per_file(&self) -> usize {
        self.encoding.batches_per_file()
    }

    fn open(&self, schema: &Schema, part: usize) -> io::Result<Box<dyn Writer>> {
        let name = filename(schema.name, part, self.encoding.extension());
        let file = File::create_new(self.path.join(&name))?;

        self.encoding
            .encode(schema, Output { file, name, hash: Sha256::new(), bytes: 0 })
    }
}

pub struct Publication {
    pub data: Dataset,
    stage: TempDir,
    target: PathBuf,
    format: &'static str,
}

impl Publication {
    pub fn create(
        target: &Path,
        encoding: Box<dyn Encoding>,
        schemas: Vec<Schema>,
        selection: &Selection,
    ) -> io::Result<Self> {
        let format = encoding.extension();

        if format.is_empty() || !format.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        if target.try_exists()? {
            return Err(io::ErrorKind::AlreadyExists.into());
        }

        let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));

        fs::create_dir_all(parent)?;

        let stage = Builder::new().prefix(".millrace-").tempdir_in(parent)?;

        let data = Dataset::open(
            schemas,
            selection,
            Box::new(Directory { path: stage.path().to_owned(), encoding }),
        )?;

        Ok(Self { data, stage, target: target.to_owned(), format })
    }

    pub fn finish(self, command: &str, status: &str, metadata: serde_json::Value) -> io::Result<Manifest> {
        let manifest = Manifest {
            version: VERSION,
            millrace: env!("CARGO_PKG_VERSION"),
            edition: 1,
            command: command.into(),
            format: self.format.into(),
            status: status.into(),
            metadata,
            tables: self.data.finish()?,
        };

        for table in &manifest.tables {
            for (i, file) in table.storage.files().enumerate() {
                if file.file != filename(table.schema.name, i, self.format) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
        }

        let marker = "manifest.json";
        let mut file = File::create_new(self.stage.path().join(marker))?;

        file.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
        file.sync_all()?;
        drop(file);

        // Reserve the directory exclusively. Publish the completion marker
        // last, with the same no-clobber semantics on Windows and Unix.
        fs::create_dir(&self.target)?;

        let mut linked = Vec::new();

        for name in manifest
            .tables
            .iter()
            .flat_map(|t| t.storage.files())
            .map(|r| r.file.as_str())
            .chain([marker])
        {
            let dest = self.target.join(name);
            let staged = tempfile::TempPath::try_from_path(self.stage.path().join(name));

            if let Err(e) = staged.and_then(|p| p.persist_noclobber(&dest).map_err(|e| e.error)) {
                for path in linked {
                    let _ = fs::remove_file(path);
                }

                let _ = fs::remove_dir(&self.target);

                return Err(e);
            }

            linked.push(dest);
        }

        Ok(manifest)
    }
}
