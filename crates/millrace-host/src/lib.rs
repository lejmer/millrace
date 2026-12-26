//! Serial command authority for a private pipe or an in-process editor.
mod audit;
mod book;
mod model;
mod run;
mod sessions;
mod study;
mod transport;

use audit::Audit;
use book::Book;
use millrace_protocol::host::{Command, FRAME, PAGE, Request, Target, VERSION};
use serde_json::{Value, json};
use sessions::{Cursor, Session, Sessions, secret};
use std::io;
use std::path::Path;
pub use transport::serve;

type Reply<T = Value> = Result<T, Value>;

fn fail(code: &str) -> Value {
    json!({"code":code})
}

pub struct Host {
    book: Book,
    latest: Option<study::ResultSet>,
    sessions: Sessions,
    audit: Audit,
    lag: usize,
}

impl Host {
    /// Only the owner of the private transport receives the bootstrap grant.
    pub fn open(path: Option<&Path>, audit_bytes: usize, lag: usize) -> io::Result<(Self, Value)> {
        if !(1..=PAGE).contains(&lag) {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let mut book = Book::default();

        let audit = Audit::open(path, audit_bytes, |bytes| {
            let c = serde_json::from_slice(bytes).map_err(|_| fail("journal"))?;

            book.apply(c)
        })?;

        let mut sessions = Sessions::default();
        let hello = sessions.issue(None, None).map_err(|_| io::ErrorKind::Other)?;

        Ok((Self { book, latest: None, sessions, audit, lag }, hello))
    }

    pub fn request(&mut self, frame: &[u8]) -> Value {
        let result = if frame.len() > FRAME {
            Err(fail("frame"))
        } else {
            serde_json::from_slice(frame)
                .map_err(|_| fail("request"))
                .and_then(|r| self.dispatch(r))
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

    fn dispatch(&mut self, request: Request<'_>) -> Reply {
        use Command::*;

        if request.v != VERSION {
            return Err(fail("version"));
        }

        if self.audit.fenced {
            return Err(fail("storage"));
        }

        let session = self.sessions.authenticate(request.session, &request.key)?;
        let cmd: Command = serde_json::from_str(request.command.get()).map_err(|_| fail("command"))?;

        session.authorize(&cmd)?;

        if cmd.audited() {
            let bytes = serde_json::to_vec(&cmd).map_err(|_| fail("encode"))?;

            self.audit.reserve(&bytes)?;

            let answer = self.book.apply(cmd)?;

            self.audit.commit(bytes, &answer)?;

            return Ok(answer);
        }

        match cmd {
            List => {
                let mut result = self.book.list();

                result["audit"] = json!(self.audit.len());

                Ok(result)
            }
            Grant { target, actor } => {
                self.book.worker(target)?;

                let m = self.book.model(target.revision)?;

                if actor.is_some_and(|id| id as usize >= m.simulation.as_ref().unwrap().plan.actors.len()) {
                    return Err(fail("actor"));
                }

                self.sessions.issue(Some(target), actor)
            }
            Revoke { session } => self.sessions.revoke(session),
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
                    self.latest = Some(model.evaluate(revision, name, steps)?);
                }

                Ok(model.study_page(self.latest.as_ref().unwrap(), offset))
            }
            CompareStudies { left, right, name, steps } => {
                let x = self.book.model(left)?;
                let y = self.book.model(right)?;

                self.latest = None;

                let a = x.evaluate(left, name.clone(), steps)?;
                let b = y.evaluate(right, name, steps)?;

                Ok(study::compare(x, &a, y, &b))
            }
            Generate { revision, name } => self.book.model(revision)?.generate(&name),
            Research { revision, job } => self.book.model(revision)?.research(job),
            Snapshot { target } => observe(&self.book, self.lag, session, target, None),
            Changes { target, cursor } => observe(&self.book, self.lag, session, target, Some(cursor)),
            Inbox { target, route, offset } => {
                let actor = session.actor;

                self.book
                    .worker(target)?
                    .ask(move |t| t.get(target.run)?.inbox(actor, route, offset))
            }
            Columns { target, version, offset } => self
                .book
                .worker(target)?
                .ask(move |t| t.get(target.run)?.columns(version, offset)),
            Trace { target, offset } => {
                let mut page = json!({"offset":offset});

                page["records"] = Value::Array(self.book.page(target, offset)?);

                Ok(page)
            }
            Explain { target, index } => self.book.explain(target, index),
            Compare { left, right } => self.book.compare(left, right),
            Audit { offset } => self.audit.read(offset),
            _ => Err(fail("command")),
        }
    }
}

// Pull from retained committed evidence only. No queue operation or JSON
// conversion runs during simulation, even with multiple stalled readers.
fn observe(book: &Book, lag: usize, session: &mut Session, target: Target, previous: Option<String>) -> Reply {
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
    let state = worker.ask(move |t| Ok(t.get(target.run)?.snapshot(actor)))?;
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

    let mut records = vec![];
    let mut position = 0;
    let mut idle = false;

    if let Some(old) = old {
        if offset - old.offset > lag {
            return Err(fail("gap"));
        }

        if actor.is_none() && offset != old.offset {
            records = book.page(target, old.offset)?;
        }

        idle = old.projection == projection;
        position = old.position.checked_add(1).ok_or_else(|| fail("capacity"))?;
    }

    let token = secret()?;
    let mut value = json!({"target":target,"previous":previous,"cursor":token,"position":position,"idle":idle});

    value["state"] = state;
    value["records"] = Value::Array(records);
    session.cursor = Some(Cursor { target, token, position, offset, projection });

    Ok(value)
}
