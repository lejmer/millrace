//! Relocate a checked, self-contained module into a caller's reachable set.
//! Local entry numbers and file IDs are never identities across compilations.
use super::*;
use bincode::Options;
use millrace_source::SourceSnapshot;

#[derive(Debug)]
pub struct CompiledModule {
    pub module: &'static str,
    pub source: &'static str,
    /// Sorted like module_roots. Only decode entries actually called by the program.
    pub routines: &'static [(&'static str, &'static [u8])],
}

impl Index {
    /// An authored replacement, including an edited snapshot, must bind from source.
    pub fn attach_library(&mut self, file: u64, library: &'static CompiledModule) {
        if let Some(tree) = self.tree(library.module)
            && tree.source().revision().file == file
            && tree.source().text() == library.source
        {
            self.library.insert(library.module.to_owned(), library);
        }
    }

    pub fn precompiled(&self, module: &str) -> bool {
        self.library.contains_key(module)
    }
}

impl CompiledModule {
    pub(super) fn link<'a>(&self, world: &mut World<'a>, inst: &Instance<'a>) -> Checked<Option<Routine>> {
        let Ok(i) = self.routines.binary_search_by_key(&inst.symbol.name.as_ref(), |p| p.0) else {
            return Ok(None);
        };

        // The build script and compiler use the same Rust types in the same build.
        // Never deserialize a package or user-provided bytes here.
        let mut routine: Routine = bincode::DefaultOptions::new()
            .deserialize(self.routines[i].1)
            .expect("embedded routine");

        let source = world.types.index.tree(self.module).unwrap().source();

        self.relocate(world, inst, source, &mut routine.body)?;

        Ok(Some(routine))
    }

    fn relocate<'a>(
        &self,
        world: &mut World<'a>,
        inst: &Instance<'a>,
        source: &SourceSnapshot,
        body: &mut [Statement],
    ) -> Checked<()> {
        for statement in body {
            statement.site = source.span(statement.site.range()).expect("embedded source range");

            match &mut statement.action {
                Action::Set(_, Op::Literal(V::Callable(id)) | Op::Constant(id)) => {
                    let target = Symbol::local(inst.symbol.module.clone(), self.routines[*id].0);

                    *id = world.first + world.instance(target, vec![], inst.source)?;
                }
                Action::If { yes, no, .. } => {
                    self.relocate(world, inst, source, yes)?;
                    self.relocate(world, inst, source, no)?;
                }
                Action::Block { body, .. } | Action::While { body, .. } | Action::For { body, .. } => {
                    self.relocate(world, inst, source, body)?
                }
                Action::Information(test) => {
                    for source in &mut test.sources {
                        if let millrace_expression_ir::routine::FlowSource::Definition(id) = source {
                            let target = Symbol::local(inst.symbol.module.clone(), self.routines[*id].0);

                            *id = world.first + world.instance(target, vec![], inst.source)?;
                        }
                    }
                }
                Action::Set(..) | Action::Assert(..) | Action::Yield(..) | Action::Return(_) => {}
            }
        }

        Ok(())
    }
}
