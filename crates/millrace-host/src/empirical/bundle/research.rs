//! Capture the exact observation bytes subsequently read by the scorer.
//! Spool large inputs outside the header and never resolve an archive path.
use super::{File, INPUT_LIMIT, Path, Pin, Read, Replay, TempDir, Workspace, Write, copy, invalid, io, write_header};
use millrace_base::Cancellation;
use millrace_frontend::research::Seal;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const NAME: &str = "threshold-research";

#[derive(Serialize, Deserialize, Clone, Copy)]
enum Encoding {
    Csv,
    Parquet,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Invocation<M = String> {
    manifest: M,
    format: Option<Encoding>,
    seal: Seal,
}

pub struct Research {
    manifest: String,
    input: Option<Input>,
    expected: Option<Seal>,
}

struct Input {
    _root: TempDir,
    path: PathBuf,
    format: Encoding,
    pin: Pin,
}

impl Input {
    fn stage(reader: impl Read, len: u64, format: Encoding, stop: &dyn Cancellation) -> io::Result<Self> {
        if len > INPUT_LIMIT {
            return Err(invalid());
        }

        let root = TempDir::new()?;

        let path = root.path().join(match format {
            Encoding::Csv => "observations.csv",
            Encoding::Parquet => "observations.parquet",
        });

        let pin = copy(reader, File::create_new(&path)?, len, stop)?;

        Ok(Self { _root: root, path, format, pin })
    }
}

impl Research {
    pub fn capture(manifest: String, path: Option<&Path>, stop: &dyn Cancellation) -> io::Result<Self> {
        let input = if let Some(path) = path {
            let format = match path.extension().and_then(|s| s.to_str()) {
                Some("csv") => Encoding::Csv,
                Some("parquet") => Encoding::Parquet,
                _ => return Err(invalid()),
            };

            let mut reader = File::open(path)?;
            let len = reader.metadata()?.len();
            let input = Input::stage(&mut reader, len, format, stop)?;

            if reader.read(&mut [0])? != 0 {
                return Err(invalid());
            }

            Some(input)
        } else {
            None
        };

        Ok(Self { manifest, input, expected: None })
    }

    pub fn open(reader: impl Read, stop: &dyn Cancellation) -> io::Result<(Workspace, Self)> {
        let (w, mut replay) = Replay::<Invocation, _>::open(reader, NAME)?;

        let header = replay.manifest;

        if !header.embedded {
            return Err(invalid());
        }

        let input = match (header.job.format, header.inputs.as_slice()) {
            (None, []) => None,
            (Some(format), [pin]) => {
                let staged = Input::stage(&mut replay.body, pin.bytes, format, stop)?;

                if staged.pin != *pin {
                    return Err(invalid());
                }

                Some(staged)
            }
            _ => return Err(invalid()),
        };

        if replay.body.read(&mut [0])? != 0 {
            return Err(invalid());
        }

        Ok((
            w,
            Self {
                manifest: header.job.manifest,
                expected: Some(header.job.seal),
                input,
            },
        ))
    }

    pub fn manifest(&self) -> &[u8] {
        self.manifest.as_bytes()
    }

    pub fn observations(&self) -> Option<&Path> {
        self.input.as_ref().map(|x| x.path.as_path())
    }

    pub fn expected(&self) -> Option<Seal> {
        self.expected
    }

    pub fn write(
        &self,
        workspace: &Workspace,
        seal: Seal,
        mut out: impl Write,
        stop: &dyn Cancellation,
    ) -> io::Result<()> {
        let job = Invocation {
            manifest: self.manifest.as_str(),
            format: self.input.as_ref().map(|x| x.format),
            seal,
        };

        let pins = self.input.as_ref().map(|x| std::slice::from_ref(&x.pin)).unwrap_or_default();

        write_header(workspace, NAME, &job, true, pins, &mut out, stop)?;

        if let Some(input) = &self.input {
            let file = File::open(&input.path)?;

            if file.metadata()?.len() != input.pin.bytes || copy(file, out, input.pin.bytes, stop)? != input.pin {
                return Err(invalid());
            }
        }

        Ok(())
    }
}
