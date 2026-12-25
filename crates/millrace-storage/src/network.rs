//! Intrusive adjacency in two dense arrays. No allocation per link.
//! List order is private. Dispatch sorts proposals by their semantic keys.
use millrace_diagnostics::dynamics::Fault;
use millrace_execution_ir::network::NetworkPlan;
use millrace_symbols::network::{Change, Channel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Visits {
    pub roles: usize,
    pub links: usize,
}

const END: u32 = u32::MAX;

#[derive(Default)]
struct Lists {
    first: Vec<u32>,
    neighbours: Vec<(u32, u32)>,
}

impl Lists {
    fn new(heads: usize, items: usize) -> Self {
        Self {
            first: vec![END; heads],
            neighbours: vec![(END, END); items],
        }
    }

    fn set(&mut self, head: u32, item: u32, enabled: bool) {
        let first = &mut self.first[head as usize];

        if enabled {
            self.neighbours[item as usize] = (END, *first);

            if *first != END {
                self.neighbours[*first as usize].0 = item;
            }

            *first = item;
        } else {
            let (prev, next) = self.neighbours[item as usize];

            if prev == END {
                *first = next;
            } else {
                self.neighbours[prev as usize].1 = next;
            }

            if next != END {
                self.neighbours[next as usize].0 = prev;
            }
        }
    }

    fn items(&self, head: u32) -> impl Iterator<Item = usize> + '_ {
        let mut i = self.first[head as usize];

        std::iter::from_fn(move || {
            if i == END {
                return None;
            }

            let here = i as usize;

            i = self.neighbours[here].1;

            Some(here)
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Life {
    Ready,
    Live,
    Ended,
}

impl Life {
    fn initial(live: bool) -> Self {
        if live {
            Self::Live
        } else {
            Self::Ready
        }
    }

    fn transition(self, open: bool) -> Result<Self, Fault> {
        match (self, open) {
            (Self::Ready, true) => Ok(Self::Live),
            (Self::Live, false) => Ok(Self::Ended),
            _ => Err(Fault::Revision),
        }
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    life: Life,
    incoming: u32,
    outgoing: u32,
    revision: u64,
}

#[derive(Default)]
pub struct Index {
    vertices: Vec<Vertex>,
    links: Vec<Life>,
    publishers: Lists,
    edges: Lists,
    scratch: Scratch,
}

#[derive(Default)]
struct Scratch {
    vertices: Vec<(usize, Vertex)>,
    edges: Vec<(usize, bool)>,
    deltas: Vec<(usize, Delta)>,
}

#[derive(Clone, Copy)]
enum Delta {
    Membership(bool),
    Incoming(bool),
    Outgoing(bool),
}

impl Index {
    pub fn new(p: &NetworkPlan, routes: usize) -> Self {
        let mut result = Self {
            vertices: p
                .roles
                .iter()
                .map(|r| Vertex {
                    life: Life::initial(r.active),
                    incoming: 0,
                    outgoing: 0,
                    revision: 0,
                })
                .collect(),
            links: p.links.iter().map(|e| Life::initial(e.active)).collect(),
            publishers: Lists::new(routes, p.roles.len()),
            edges: Lists::new(p.roles.len(), p.links.len()),
            scratch: Scratch::default(),
        };

        for (i, e) in p.links.iter().enumerate().filter(|(_, e)| e.active) {
            result.edges.set(e.from, i as u32, true);
            result.vertices[e.to as usize].incoming += 1;

            let source = &mut result.vertices[e.from as usize];

            if source.outgoing == 0 {
                result
                    .publishers
                    .set(p.bindings[e.from as usize].unwrap().trigger, e.from, true);
            }

            source.outgoing += 1;
        }

        result
    }

    pub fn publishers(&self, route: u32) -> impl Iterator<Item = usize> + '_ {
        self.publishers.items(route)
    }

    pub fn outgoing(&self, role: u32) -> impl Iterator<Item = usize> + '_ {
        self.edges.items(role)
    }

    pub fn degrees(&self, i: usize) -> (u32, u32) {
        let v = self.vertices[i];

        (v.incoming, v.outgoing)
    }

    pub fn connected(&self, i: usize) -> bool {
        self.links[i] == Life::Live
    }

    pub fn revision(&self, i: usize) -> u64 {
        self.vertices[i].revision
    }

    pub fn active(&self, i: usize) -> bool {
        self.vertices[i].life == Life::Live
    }

    /// Prove final degrees and lifetimes before touching the committed lists.
    /// No intermediate removal can expose an unbound required port.
    pub fn apply(&mut self, p: &NetworkPlan, sequence: u64, changes: &[Change]) -> Result<Visits, Fault> {
        if changes.is_empty() {
            return Err(Fault::Missing);
        }

        let work = &mut self.scratch;

        work.deltas.clear();
        work.edges.clear();
        work.vertices.clear();

        for &change in changes {
            match change {
                Change::Enter(key) | Change::Retire(key) => {
                    let i = p.role(key).ok_or(Fault::Missing)?;

                    work.deltas.push((i, Delta::Membership(matches!(change, Change::Enter(_)))));
                }
                Change::Connect(key) | Change::Disconnect(key) => {
                    let i = p.link(key).ok_or(Fault::Missing)?;
                    let open = matches!(change, Change::Connect(_));

                    self.links[i].transition(open)?;
                    work.edges.push((i, open));

                    let e = p.links[i];

                    work.deltas.push((e.from as usize, Delta::Outgoing(open)));
                    work.deltas.push((e.to as usize, Delta::Incoming(open)));
                }
            }
        }

        work.edges.sort_unstable_by_key(|e| e.0);

        if work.edges.windows(2).any(|p| p[0].0 == p[1].0) {
            return Err(Fault::Duplicate);
        }

        work.deltas.sort_unstable_by_key(|x| x.0);

        for group in work.deltas.chunk_by(|a, b| a.0 == b.0) {
            let i = group[0].0;
            let mut v = self.vertices[i];
            let mut membership = false;

            for &(_, change) in group {
                match change {
                    Delta::Membership(open) => {
                        if membership {
                            return Err(Fault::Duplicate);
                        }

                        v.life = v.life.transition(open)?;
                        membership = true;
                    }
                    Delta::Incoming(open) => {
                        v.incoming = v
                            .incoming
                            .checked_add_signed(if open {
                                1
                            } else {
                                -1
                            })
                            .ok_or(Fault::Conflict)?
                    }
                    Delta::Outgoing(open) => {
                        v.outgoing = v
                            .outgoing
                            .checked_add_signed(if open {
                                1
                            } else {
                                -1
                            })
                            .ok_or(Fault::Conflict)?
                    }
                }
            }

            if v.life != Life::Live {
                if v.incoming != 0 || v.outgoing != 0 {
                    return Err(Fault::Access);
                }
            } else {
                let d = p.definitions[p.roles[i].definition as usize];

                if d.input.is_some_and(|input| !input.mode.accepts(v.incoming as usize))
                    || v.outgoing > 1 && d.output.is_some_and(|o| o.port.channel == Channel::Request)
                {
                    return Err(Fault::Conflict);
                }
            }

            v.revision = sequence;
            work.vertices.push((i, v));
        }

        for &(i, v) in &work.vertices {
            if (self.vertices[i].outgoing == 0) != (v.outgoing == 0) {
                self.publishers.set(p.bindings[i].unwrap().trigger, i as u32, v.outgoing != 0);
            }

            self.vertices[i] = v;
        }

        for &(i, on) in &work.edges {
            self.edges.set(p.links[i].from, i as u32, on);

            self.links[i] = if on {
                Life::Live
            } else {
                Life::Ended
            };
        }

        Ok(Visits {
            roles: work.vertices.len(),
            links: work.edges.len(),
        })
    }
}
