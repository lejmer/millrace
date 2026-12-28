//! Serial command authority for a private pipe or an in-process editor.
mod audit;
mod book;
mod budget;
pub mod computation;
pub mod empirical;
mod model;
mod run;
mod sessions;
pub mod snapshots;
mod study;
mod transport;

use audit::Audit;
use book::Book;
use millrace_base::Cancellation;
use millrace_compilation::CancellationToken;
use millrace_protocol::host::{Command, FRAME, PAGE, Request, Target, VERSION};
use serde_json::{Value, json};
use sessions::{Cursor, Session, Sessions, secret};
use std::io;
use std::path::Path;
pub use transport::{serve, serve_localized};

type Reply<T = Value> = Result<T, Value>;

fn fail(code: &str) -> Value {
    json!({"code":code})
}

pub struct Host {
    book: Book,
    latest: Option<study::ResultSet>,
    study_locale: millrace_messages::Locale,
    sessions: Sessions,
    audit: Audit,
    lag: usize,
}

impl Host {
    /// Only the owner of the private transport receives the bootstrap grant.
    pub fn open(path: Option<&Path>, audit_bytes: usize, lag: usize) -> io::Result<(Self, Value)> {
        Self::with_budget(path, audit_bytes, lag, budget::DEFAULT)
    }

    pub fn with_budget(
        path: Option<&Path>,
        audit_bytes: usize,
        lag: usize,
        memory: usize,
    ) -> io::Result<(Self, Value)> {
        if !(1..=PAGE).contains(&lag) {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let mut book = Book::default();

        book.budget.limit = memory;

        let audit = Audit::open(path, audit_bytes, &mut book)?;

        let mut sessions = Sessions::default();
        let hello = sessions.issue(None, None).map_err(|_| io::ErrorKind::Other)?;

        Ok((
            Self {
                book,
                latest: None,
                sessions,
                audit,
                lag,
                study_locale: Default::default(),
            },
            hello,
        ))
    }

    /// Localize study report diagnostics for an embedded client. This
    /// leaves revision identity, evidence and protocol identifiers intact.
    pub fn set_study_locale(&mut self, locale: millrace_messages::Locale) {
        self.study_locale = locale;
    }

    pub fn request(&mut self, frame: &[u8]) -> Value {
        self.cancellable(frame, CancellationToken::default())
    }

    pub fn cancellable(&mut self, frame: &[u8], token: CancellationToken) -> Value {
        self.handle(frame, &mut None, token)
    }

    /// The private pipe can encode borrowed pages directly into a reusable buffer.
    pub fn encode(&mut self, frame: &[u8], out: &mut Vec<u8>) {
        self.encode_with_token(frame, out, CancellationToken::default())
    }

    fn encode_with_token(&mut self, frame: &[u8], out: &mut Vec<u8>, token: CancellationToken) {
        out.clear();

        let mut wire = Some(std::mem::take(out));
        let reply = self.handle(frame, &mut wire, token);

        *out = wire.unwrap_or_default();

        if out.is_empty() {
            serde_json::to_writer(out, &reply).expect("JSON reply");
        }
    }

    fn handle(&mut self, frame: &[u8], wire: &mut Option<Vec<u8>>, token: CancellationToken) -> Value {
        let result = if frame.len() > FRAME {
            Err(fail("frame"))
        } else {
            serde_json::from_slice(frame)
                .map_err(|_| fail("request"))
                .and_then(|r| self.dispatch(r, wire, token))
        };

        match result {
            Ok(value) => {
                let mut result = json!({"v":VERSION});

                result["ok"] = value;

                result
            }
            Err(error) => json!({"v":VERSION,"error":error}),
        }
    }

    fn dispatch(&mut self, request: Request<'_>, wire: &mut Option<Vec<u8>>, token: CancellationToken) -> Reply {
        use Command::*;

        if request.v != VERSION {
            return Err(fail("version"));
        }

        if self.audit.fenced {
            return Err(fail("storage"));
        }

        let session = self.sessions.authenticate(request.session, &request.key)?;

        if request.session == 1
            && request.command.get().len() > 4096
            && !request.retry.as_ref().is_some_and(|id| self.audit.known(id))
        {
            self.book.budget.check(request.command.get().len().saturating_mul(12))?;
        }

        let cmd: Command = serde_json::from_str(request.command.get()).map_err(|_| fail("command"))?;

        session.authorize(&cmd)?;

        if cmd.audited() {
            let bytes = audit::encode(request.retry.as_deref(), &cmd)?;

            if let Some(key) = request.retry.as_deref()
                && let Some(answer) = self.audit.retry(key, &bytes)?
            {
                return Ok(answer);
            }

            self.audit.reserve(&bytes)?;
            self.latest = None;

            let checkpoint = matches!(cmd, Checkpoint { .. });

            let retiring = match &cmd {
                Release { target, .. } => Some(*target),
                _ => None,
            };

            let answer = self.book.apply(cmd, &bytes, book::Recovery::Execute)?;

            if let Some(target) = retiring {
                self.sessions.retire(target);
            }

            let image = if checkpoint {
                self.book.anchor()
            } else {
                &[]
            };

            self.audit.commit(bytes, request.retry, &answer, self.book.growth, image)?;

            return Ok(answer);
        }

        if request.retry.is_some() {
            return Err(fail("retry"));
        }

        if !matches!(cmd, Study { .. }) {
            self.latest = None;
        }

        if token.cancelled() {
            return Err(fail("cancelled"));
        }

        // A read is serial. Any other command evicts the study cache before
        // admission. Both sides of a comparison share the residual allowance.
        let mut retention = millrace::study::Retention::new(self.book.budget.read(&cmd)?);

        match cmd {
            List => {
                let mut result = self.book.list();

                result["audit"] = json!(self.audit.len());
                result["memory"] = json!({"reserved":self.book.budget.used,"limit":self.book.budget.limit});

                Ok(result)
            }
            RecoveryStats => Ok(json!({"covered":self.audit.recovered})),
            Grant { target, actor } => {
                self.book.worker(target)?;

                let m = self.book.model(target.revision)?;

                if actor.is_some_and(|id| id as usize >= m.simulation.as_ref().unwrap().plan.actor_ids.len()) {
                    return Err(fail("actor"));
                }

                self.sessions.issue(Some(target), actor)
            }
            Revoke { session } => self.sessions.revoke(session),
            StudyPlan { revision, name, offset } => {
                let model = self.book.model(revision)?;
                let error = |d| json!({"code":"study","diagnostics":[crate::model::diagnostic(&model.workspace,&d)]});

                let bound = model
                    .workspace
                    .study(&model.module, &name, &token)
                    .map_err(|_| fail("cancelled"))?
                    .ok_or_else(|| fail("study"))?
                    .map_err(error)?;

                let plan = empirical::inspection::inspect(
                    &model.workspace,
                    &name,
                    &bound.study,
                    offset,
                    millrace_protocol::host::PAGE,
                    &token,
                )
                .map_err(error)?;

                serde_json::to_value(plan).map_err(|_| fail("study"))
            }
            Inspect { revision } => Ok(self.book.model(revision)?.inspect()),
            Source { revision, file } => self.book.model(revision)?.source(file),
            Locate { revision, file, line, character } => self.book.model(revision)?.locate(file, line, character),
            Study { revision, name, steps, offset } => {
                let model = self.book.model(revision)?;

                if self
                    .latest
                    .as_ref()
                    .is_none_or(|hit| hit.revision != revision || hit.name != name || hit.steps != steps)
                {
                    self.latest = None;
                    self.latest = Some(model.evaluate(revision, name, steps, &token, &mut retention, None)?);
                }

                Ok(model.study_page(self.latest.as_ref().unwrap(), offset, self.study_locale))
            }
            StudyInputs { revision, name, steps, offset, inputs } => {
                let model = self.book.model(revision)?;
                let set = model.evaluate(revision, name, steps, &token, &mut retention, Some(inputs))?;

                Ok(model.study_page(&set, offset, self.study_locale))
            }
            CompareStudies { left, right, name, steps } => {
                let x = self.book.model(left)?;
                let y = self.book.model(right)?;

                let a = x.evaluate(left, name.clone(), steps, &token, &mut retention, None)?;
                let b = y.evaluate(right, name, steps, &token, &mut retention, None)?;

                study::compare(x, &a, y, &b, &token, self.study_locale)
            }
            Generate { revision, name } => self.book.model(revision)?.generate(&name),
            Research { revision, job } => self.book.model(revision)?.research(job),
            Snapshot { target } => observe(&self.book, self.lag, session, target, None, wire),
            Changes { target, cursor } => observe(&self.book, self.lag, session, target, Some(cursor), wire),
            Inbox { target, route, offset } => {
                let actor = session.actor;

                self.book
                    .worker(target)?
                    .ask(move |t| t.get(target.run)?.inbox(actor, route, offset))
            }
            Columns { target, version, offset } => {
                let buffer = wire.take();

                let (value, encoded) = self
                    .book
                    .worker(target)?
                    .ask(move |t| t.get(target.run)?.columns(version, offset, buffer))?;

                *wire = encoded;

                Ok(value)
            }
            Series {
                target,
                name,
                first,
                periods,
                offset,
                evidence_offset,
                version,
            } => {
                let reader = if request.session == 1 {
                    millrace::series::Audience::Owner
                } else {
                    session
                        .actor
                        .map_or(millrace::series::Audience::Research, millrace::series::Audience::Actor)
                };

                let query = run::Query {
                    target,
                    reader,
                    name,
                    first,
                    periods,
                    offset,
                    evidence_offset,
                    version,
                };

                self.book.worker(target)?.ask(move |t| t.series(query, token))
            }
            Trace { target, offset } => self.book.page(target, offset, None, wire),
            Explain { target, index } => self.book.explain(target, index, token),
            Compare { left, right } => self.book.compare(left, right, &token),
            Audit { offset } => self.audit.read(offset),
            _ => Err(fail("command")),
        }
    }
}

// Pull from retained committed evidence only. No queue operation or JSON
// conversion runs during simulation, even with multiple stalled readers.
fn observe(
    book: &Book,
    lag: usize,
    session: &mut Session,
    target: Target,
    previous: Option<String>,
    wire: &mut Option<Vec<u8>>,
) -> Reply {
    let actor = session.actor;

    let old = if let Some(token) = &previous {
        Some(
            session
                .cursor
                .as_ref()
                .filter(|c| c.token == *token && c.target == target)
                .ok_or_else(|| fail("cursor"))?,
        )
    } else {
        None
    };

    let worker = book.worker(target)?;
    let state = worker.ask(move |t| t.snapshot(target.run, actor))?;
    let projection = audit::fingerprint(&state);

    let offset = if actor.is_some() {
        state["routes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|r| r["messages"].as_u64())
            .sum::<u64>() as usize
    } else {
        state["records"].as_u64().unwrap() as usize
    };

    let mut start = None;
    let mut position = 0;
    let mut idle = false;

    if let Some(old) = old {
        if offset - old.offset > lag {
            return Err(fail("gap"));
        }

        if actor.is_none() && offset != old.offset {
            start = Some(old.offset);
        }

        idle = old.projection == projection;
        position = old.position.checked_add(1).ok_or_else(|| fail("capacity"))?;
    }

    let token = secret()?;
    let mut value = json!({"target":target,"previous":previous,"cursor":token,"position":position,"idle":idle});

    value["state"] = state;

    if let Some(i) = start {
        value = book.page(target, i, Some(value), wire)?;
    } else {
        value["records"] = Value::Array(Vec::new());
    }

    session.cursor = Some(Cursor { target, token, position, offset, projection });

    Ok(value)
}
