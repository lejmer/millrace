use crate::{Reply, fail};
use millrace_protocol::host::{Command, Target, VERSION};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub struct Cursor {
    pub target: Target,
    pub token: String,
    pub offset: usize,
    pub position: u64,
    pub projection: [u8; 32],
}

pub struct Session {
    verifier: [u8; 32],
    grant: Option<Target>,
    pub actor: Option<u32>,
    pub cursor: Option<Cursor>,
}

pub fn secret() -> Reply<String> {
    let mut bytes = [0; 32];

    getrandom::fill(&mut bytes).map_err(|_| fail("entropy"))?;

    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Default)]
pub struct Sessions {
    next: u64,
    active: BTreeMap<u64, Session>,
}

impl Sessions {
    pub fn issue(&mut self, grant: Option<Target>, actor: Option<u32>) -> Reply {
        if self.active.len() >= 256 {
            return Err(fail("capacity"));
        }

        let key = secret()?;
        let verifier = Sha256::digest(key.as_bytes()).into();
        let session = self.next.checked_add(1).ok_or_else(|| fail("capacity"))?;

        self.next = session;
        self.active.insert(session, Session { grant, actor, verifier, cursor: None });

        Ok(json!({"v":VERSION,"session":session,"key":key,"target":grant,"actor":actor}))
    }

    pub fn retire(&mut self, target: Target) {
        self.active.retain(|_, session| session.grant != Some(target));
    }

    pub fn revoke(&mut self, id: u64) -> Reply {
        if id == 1 || self.active.remove(&id).is_none() {
            return Err(fail("denied"));
        }

        Ok(json!({"revoked":id}))
    }

    pub fn authenticate(&mut self, id: u64, key: &str) -> Reply<&mut Session> {
        let s = self.active.get_mut(&id).ok_or_else(|| fail("denied"))?;

        if key.len() != 64 || Sha256::digest(key.as_bytes())[..] != s.verifier {
            return Err(fail("denied"));
        }

        Ok(s)
    }
}

impl Session {
    pub fn authorize(&self, c: &Command) -> Reply<()> {
        use Command::*;

        let Some(grant) = self.grant else {
            return Ok(());
        };

        let research = self.actor.is_none();

        let allowed = match *c {
            Series { target, .. } | Snapshot { target } | Changes { target, .. } | Inbox { target, .. } => {
                grant == target
            }
            Columns { target, .. } | Trace { target, .. } | Explain { target, .. } => research && grant == target,
            Inspect { revision }
            | Source { revision, .. }
            | Locate { revision, .. }
            | StudyPlan { revision, .. }
            | Study { revision, .. }
            | Generate { revision, .. } => research && grant.revision == revision,
            _ => false,
        };

        if !allowed {
            return Err(fail("denied"));
        }

        Ok(())
    }
}
