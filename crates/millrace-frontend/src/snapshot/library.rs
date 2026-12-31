//! Bundled modules share immutable syntax, but file IDs belong to each workspace.
use super::*;
use bincode::Options;
use millrace_binder::routine::CompiledModule;
use millrace_parser::ParseStats;
use millrace_source::SourceRevision;
use millrace_syntax::{GreenBlock, Kind, SyntaxTree};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Procedures {
    /// Closed routine bodies can also be relocated at use sites.
    Linked,
    /// Diagnostics can be reused only with the full, unmodified bundle.
    Validated,
    /// Run all checks in the requesting workspace.
    Workspace,
}

pub(super) struct Library {
    pub compiled: CompiledModule,
    pub procedures: Procedures,
    image: &'static [u8],
    blocks: OnceLock<Vec<GreenBlock>>,
}

include!(concat!(env!("OUT_DIR"), "/stdlib.rs"));

impl Library {
    pub fn parsed(&self, source: SourceSnapshot) -> Option<Parsed> {
        if self.image.is_empty() {
            return None;
        }

        let blocks = self
            .blocks
            .get_or_init(|| bincode::DefaultOptions::new().deserialize(self.image).expect("embedded syntax"));

        Some(Parsed {
            tree: SyntaxTree::new(source, blocks.clone()),
            diagnostics: DiagnosticBag::default(),
            stats: ParseStats { reused: blocks.len(), ..Default::default() },
        })
    }
}

/// Use the declared path even when a later declaration has a syntax error.
/// The editor must never substitute compiled code for a broken local body.
pub(super) fn standard_name(tree: &SyntaxTree) -> Option<String> {
    let path = tree.roots().next()?.child(Kind::Path)?;

    (path.significant().next()?.text() == "std").then(|| path.significant().map(|t| t.text()).collect())
}

impl Workspace {
    pub fn standard() -> Self {
        Self::default().with_standard_library(0).expect("fresh workspace")
    }

    /// Prefer the explicitly supplied standard module when present.
    pub fn with_standard_library(&self, file: u64) -> Result<Self, SourceError> {
        let mut present = std::collections::BTreeSet::new();

        for (id, _) in self.files() {
            let syntax = self.parse(id, &|| false).unwrap().unwrap();

            if let Some(name) = standard_name(&syntax.tree) {
                present.insert(name);
            }
        }

        let mut result = self.clone();
        let mut slot = file;

        for library in &MODULES {
            let module = &library.compiled;

            if present.contains(module.module) {
                continue;
            }

            while result.source(slot).is_some() {
                slot = slot.wrapping_sub(1);

                if slot == file {
                    return Err(SourceError::TooLarge);
                }
            }

            let source = SourceSnapshot::new(
                SourceRevision { file: slot, revision: 0 },
                format!("millrace:{}", module.module),
                module.source,
            )?;

            result = result.insert_document(source, Some(library))?;
        }

        Ok(result)
    }
}
