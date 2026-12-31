//! Offline replay captures. Source text and the typed invocation are covered
//! by one header digest. Input bytes are pinned individually so a mismatch
//! can be attributed to the corresponding data declaration.
//!
//! Use only with trusted research projects. Hashes detect drift. They do
//! not establish who wrote a project or grant read access to a directory.
mod research;

use super::{E, Issue, Producer, Study, inspection::sources};
use crate::snapshots;
use millrace_base::Cancellation;
use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
pub use research::Research;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, Read, Write},
    path::Path,
    sync::Arc,
};
use tempfile::TempDir;

const MAGIC: &[u8; 12] = b"MillraceMRB1";
const HEADER_LIMIT: usize = 64 << 20;
const INPUT_LIMIT: u64 = 16 << 30;
const TOTAL_LIMIT: u64 = 64 << 30;

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

#[derive(Serialize, Deserialize, PartialEq)]
struct Runtime {
    engine: String,
    arch: String,
    os: String,
    binary: [u8; 32],
}

impl Runtime {
    fn current() -> io::Result<Self> {
        let mut executable = File::open(std::env::current_exe()?)?;
        let mut hash = Sha256::new();

        io::copy(&mut executable, &mut hash)?;

        Ok(Self {
            engine: env!("CARGO_PKG_VERSION").to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            binary: hash.finalize().into(),
        })
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
struct Pin {
    bytes: u64,
    sha256: [u8; 32],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest<J, M = String, P = Vec<Pin>> {
    runtime: Runtime,
    entry: String,
    name: String,
    job: J,
    modules: Vec<(u32, M)>,
    embedded: bool,
    inputs: P,
}

/// A parsed header cannot authorize filesystem access. Installation uses
/// the caller's explicit root, or exclusively the archive body.
pub struct Replay<J, R> {
    manifest: Manifest<J>,
    body: R,
}

impl<J: DeserializeOwned, R: Read> Replay<J, R> {
    pub fn open(mut reader: R, name: &str) -> io::Result<(Workspace, Self)> {
        let mut magic = [0; MAGIC.len()];

        reader.read_exact(&mut magic)?;

        let mut len = [0; 4];

        reader.read_exact(&mut len)?;

        let len = u32::from_le_bytes(len) as usize;

        if magic != *MAGIC || len > HEADER_LIMIT {
            return Err(invalid());
        }

        let mut header = vec![0; len];

        reader.read_exact(&mut header)?;

        let mut digest = [0; 32];

        reader.read_exact(&mut digest)?;

        if digest != <[u8; 32]>::from(Sha256::digest(&header)) {
            return Err(invalid());
        }

        let mut manifest: Manifest<J> = serde_json::from_slice(&header).map_err(|_| invalid())?;

        if manifest.name != name
            || manifest.runtime != Runtime::current()?
            || manifest.modules.is_empty()
            || manifest.modules.len() > 65536
        {
            return Err(invalid());
        }

        let mut workspace = Workspace::default();

        for (file, text) in std::mem::take(&mut manifest.modules) {
            if file >= 65536 || workspace.source(file).is_some() {
                return Err(invalid());
            }

            let doc = SourceSnapshot::new(SourceRevision { file, revision: 0 }, format!("bundle-{file}.mr"), text)
                .map_err(|_| invalid())?;

            workspace = workspace.update(doc).map_err(|_| invalid())?;
        }

        let workspace = workspace.with_standard_library(u32::MAX).map_err(|_| invalid())?;
        let index = workspace.index(&|| false).map_err(|_| invalid())?;

        if index.diagnostics.has_errors() || index.module_for(0) != Some(manifest.entry.as_str()) {
            return Err(invalid());
        }

        Ok((workspace, Self { manifest, body: reader }))
    }

    pub fn into_project(mut self) -> io::Result<J> {
        if !self.manifest.embedded || !self.manifest.inputs.is_empty() || self.body.read(&mut [0])? != 0 {
            return Err(invalid());
        }

        Ok(self.manifest.job)
    }

    pub fn job(&self) -> &J {
        &self.manifest.job
    }

    pub fn install(
        mut self,
        study: &Study,
        selection: Selection,
        authorized_root: Option<&Path>,
        stop: &dyn Cancellation,
    ) -> Result<(Capture, J), Issue> {
        let root = if self.manifest.embedded {
            if authorized_root.is_some() {
                return Err(Issue::new(study.site, E::InvalidCall));
            }

            None
        } else {
            authorized_root
        };

        let body = self.manifest.embedded.then_some(&mut self.body as &mut dyn Read);
        let capture = Capture::stage(study, selection, root, Some(&self.manifest.inputs), body, stop)?;

        if self.body.read(&mut [0]).ok() != Some(0) {
            return Err(Issue::new(study.site, E::Domain));
        }

        Ok((capture, self.manifest.job))
    }
}

/// The private spool is the only copy seen by both execution and export.
/// User-supplied path strings never become extraction destinations.
pub struct Capture {
    spool: TempDir,
    inputs: Vec<Pin>,
    study: Study,
}

fn filename(i: usize) -> String {
    format!("input-{i}")
}

fn copy(mut from: impl Read, mut to: impl Write, len: u64, stop: &dyn Cancellation) -> io::Result<Pin> {
    let mut buffer = vec![0; 256 << 10];
    let mut hash = Sha256::new();
    let mut remaining = len;

    while remaining > 0 {
        if stop.cancelled() {
            return Err(io::ErrorKind::Interrupted.into());
        }

        let n = remaining.min(buffer.len() as u64) as usize;
        let part = &mut buffer[..n];

        from.read_exact(part)?;
        hash.update(&*part);
        to.write_all(part)?;
        remaining -= n as u64;
    }

    Ok(Pin { bytes: len, sha256: hash.finalize().into() })
}

/// Only inputs read by the requested workflow may enter an archive.
pub enum Selection<'a> {
    Bindings,
    Training(&'a str),
    Market {
        chain: &'a str,
        curve: &'a str,
    },
}

impl Selection<'_> {
    fn required(self, study: &Study) -> Result<std::collections::BTreeSet<millrace_source::SourceSpan>, Issue> {
        match self {
            Self::Bindings => Ok(study
                .producers
                .values()
                .filter_map(|(producer, _)| match producer {
                    Producer::Observation { query, .. } => Some(query.source.site),
                    _ => None,
                })
                .collect()),
            Self::Market { chain, curve } => {
                let mut inputs = Self::Training(chain).required(study)?;

                inputs.extend(Self::Training(curve).required(study)?);

                Ok(inputs)
            }
            Self::Training(id) => {
                let missing = || Issue::new(study.site, E::Missing);

                let (sample, key) = id.split_once('.').ok_or_else(missing)?;

                let partition = study.samples.get(sample).and_then(|group| group.get(key)).ok_or_else(missing)?;

                if partition.purpose != millrace_model_ir::data::Purpose::Training {
                    return Err(Issue::new(partition.site, E::Domain));
                }

                Ok([partition.source.site].into())
            }
        }
    }
}

impl Capture {
    pub fn new(study: &Study, selection: Selection, root: &Path, stop: &dyn Cancellation) -> Result<Self, Issue> {
        Self::stage(study, selection, Some(root), None, None, stop)
    }

    fn stage(
        study: &Study,
        selection: Selection,
        root: Option<&Path>,
        pins: Option<&[Pin]>,
        mut body: Option<&mut dyn Read>,
        stop: &dyn Cancellation,
    ) -> Result<Self, Issue> {
        if let Some(site) = study.origins.mismatch(study) {
            return Err(Issue::new(site, E::InputChanged));
        }

        let spool = tempfile::tempdir().map_err(|_| Issue::new(study.site, E::ResourceLimit))?;
        let mut inputs = Vec::new();
        let mut names = BTreeMap::new();
        let mut remaining = TOTAL_LIMIT;
        let required = selection.required(study)?;

        for source in sources(study).into_values() {
            if !required.contains(&source.site) {
                continue;
            }

            if names.contains_key(&source.location) {
                continue;
            }

            let n = inputs.len();
            let issue = |kind| Issue::source(source.site, kind, source.name.as_ref());
            let expected = pins.map(|ps| ps.get(n).ok_or_else(|| issue(E::Missing))).transpose()?;
            let mut file;

            let (reader, len): (&mut dyn Read, u64) = if let Some(reader) = body.as_deref_mut() {
                (reader, expected.ok_or_else(|| issue(E::Missing))?.bytes)
            } else {
                let base = root.ok_or_else(|| issue(E::Inaccessible))?;

                file = snapshots::resolve(base, Path::new(source.location.as_ref()))
                    .map_err(|_| issue(E::Inaccessible))?;

                let len = file.metadata().map_err(|_| issue(E::Inaccessible))?.len();

                (&mut file, len)
            };

            if len > INPUT_LIMIT || len > remaining || stop.cancelled() {
                return Err(issue(E::ResourceLimit));
            }

            remaining -= len;

            let name = filename(n);
            let out = File::create_new(spool.path().join(&name)).map_err(|_| issue(E::ResourceLimit))?;

            let pin = copy(&mut *reader, out, len, stop).map_err(|e| {
                issue(match e.kind() {
                    io::ErrorKind::UnexpectedEof => E::InputChanged,
                    io::ErrorKind::Interrupted => E::ResourceLimit,
                    _ => E::Inaccessible,
                })
            })?;

            if (root.is_some() && reader.read(&mut [0]).ok() != Some(0)) || expected.is_some_and(|p| p != &pin) {
                return Err(issue(E::InputChanged));
            }

            names.insert(source.location.clone(), Arc::from(name));
            inputs.push(pin);
        }

        if pins.is_some_and(|p| p.len() != inputs.len()) {
            return Err(Issue::new(study.site, E::Domain));
        }

        let mut study = study.clone();

        let remap = |source: &mut Arc<super::Source>| {
            let location = names.get(&source.location).cloned().unwrap_or_else(|| Arc::from("unselected"));

            Arc::make_mut(source).location = location;
        };

        for partition in study.samples.values_mut().flat_map(|m| m.values_mut()) {
            remap(&mut Arc::make_mut(partition).source);
        }

        for (producer, _) in study.producers.values_mut() {
            if let Producer::Observation { query, .. } = producer {
                let q = Arc::make_mut(query);

                remap(&mut q.source);

                if let Some(p) = &mut q.partition {
                    remap(&mut Arc::make_mut(p).source);
                }
            }
        }

        study.origins = millrace_model_ir::study::ObservationOrigins::capture(&study.producers);

        Ok(Self { spool, inputs, study })
    }

    pub fn study(&self) -> &Study {
        &self.study
    }

    pub fn root(&self) -> &Path {
        self.spool.path()
    }

    pub fn write(
        &self,
        workspace: &Workspace,
        name: &str,
        job: &impl Serialize,
        embedded: bool,
        mut out: impl Write,
        stop: &dyn Cancellation,
    ) -> io::Result<()> {
        write_header(workspace, name, job, embedded, &self.inputs, &mut out, stop)?;

        if embedded {
            for (i, pin) in self.inputs.iter().enumerate() {
                let file = File::open(self.root().join(filename(i)))?;

                if copy(file, &mut out, pin.bytes, stop)? != *pin {
                    return Err(invalid());
                }
            }
        }

        Ok(())
    }
}

/// Source-only projects share the checked header and runtime identity
/// with empirical captures. No paths or external inputs may be resolved.
pub fn write_project(
    workspace: &Workspace,
    name: &str,
    job: &impl Serialize,
    out: impl Write,
    stop: &dyn Cancellation,
) -> io::Result<()> {
    write_header(workspace, name, job, true, &[], out, stop)
}

fn write_header(
    workspace: &Workspace,
    name: &str,
    job: &impl Serialize,
    embedded: bool,
    inputs: &[Pin],
    mut out: impl Write,
    stop: &dyn Cancellation,
) -> io::Result<()> {
    let index = workspace.index(stop).map_err(|_| invalid())?;
    let entry = index.module_for(0).ok_or_else(invalid)?;
    let modules = workspace.authored_files().map(|(id, doc)| (id, doc.text())).collect::<Vec<_>>();
    let mut header = Vec::new();

    if modules.is_empty() || modules.len() > 65536 || modules.iter().any(|(id, _)| *id >= 65536) {
        return Err(invalid());
    }

    let manifest = Manifest {
        runtime: Runtime::current()?,
        entry: entry.to_owned(),
        name: name.to_owned(),
        job,
        modules,
        embedded,
        inputs,
    };

    let mut writer = Header(&mut header);

    serde_json::to_writer(&mut writer, &manifest)?;
    out.write_all(MAGIC)?;
    out.write_all(&(header.len() as u32).to_le_bytes())?;
    out.write_all(&header)?;
    out.write_all(&Sha256::digest(&header))?;

    Ok(())
}

struct Header<'a>(&'a mut Vec<u8>);

impl Write for Header<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > HEADER_LIMIT - self.0.len() {
            return Err(invalid());
        }

        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
