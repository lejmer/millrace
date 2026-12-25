use millrace_base::{Cancellation, Cancelled, Directory};
use millrace_compilation::Query;
use millrace_parser::{Parsed, reparse};
use millrace_source::{SourceError, SourceSnapshot};
use std::sync::Arc;
#[derive(Default, Clone)]
pub struct Workspace {
    files: Directory<Arc<Document>>,
}
struct Document {
    source: SourceSnapshot,
    parsed: Query<Parsed>,
    base: std::sync::Mutex<Option<Arc<Parsed>>>,
}
impl Workspace {
    pub fn update(&self, source: SourceSnapshot) -> Result<Self, SourceError> {
        let id = source.revision().file;
        let old = self.files.get(id);
        if old.is_some_and(|d| d.source.revision().revision >= source.revision().revision) {
            return Err(SourceError::StaleRevision);
        }
        let base = old.and_then(|d| d.parsed.cached());
        let mut next = self.clone();
        next.files.insert(
            id,
            Arc::new(Document {
                source,
                parsed: Query::default(),
                base: std::sync::Mutex::new(base),
            }),
        );
        Ok(next)
    }
    pub fn remove(&self, id: u32) -> Self {
        let mut next = self.clone();
        next.files.remove(id);
        next
    }
    pub fn source(&self, id: u32) -> Option<&SourceSnapshot> {
        Some(&self.files.get(id)?.source)
    }
    pub fn files(&self) -> impl Iterator<Item = (u32, &SourceSnapshot)> {
        self.files.iter().map(|(i, f)| (i, &f.source))
    }
    pub fn parse(&self, id: u32, c: &dyn Cancellation) -> Result<Option<Arc<Parsed>>, Cancelled> {
        self.files
            .get(id)
            .map(|d| {
                d.parsed.get(c, |stop| {
                    let mut base = d.base.lock().unwrap();
                    let parsed = reparse(d.source.clone(), base.as_deref(), stop)?;
                    base.take();
                    Ok(parsed)
                })
            })
            .transpose()
    }
}
