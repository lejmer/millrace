use millrace_execution_ir::dynamics::{IntegrationGroup, IntegrationPlan};
use millrace_symbols::dynamics::{Method, Process};

struct Components {
    parent: Vec<usize>,
    size: Vec<usize>,
}

impl Components {
    fn root(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }

        i
    }

    fn join(&mut self, i: usize, j: usize) {
        let (mut a, mut b) = (self.root(i), self.root(j));

        if a == b {
            return;
        }

        if self.size[a] < self.size[b] {
            std::mem::swap(&mut a, &mut b);
        }

        self.parent[b] = a;
        self.size[a] += self.size[b];
    }
}

/// A corrector consumes predicted neighbour values, including for a
/// one-way link. Sharing a random path alone imposes no such dependency.
pub(super) fn partition_processes(processes: &[Process]) -> IntegrationPlan {
    let n = processes.len();
    let mut components = Components { parent: (0..n).collect(), size: vec![1; n] };
    let mut clock_sources = vec![];
    let mut grid = None;
    let mut monotone_guards = Vec::new();

    for (i, p) in processes.iter().enumerate() {
        if let Some(clock) = p.clock {
            components.join(i, clock.process as usize);

            if clock_sources.is_empty() {
                clock_sources.resize(n, false);
            }

            clock_sources[clock.process as usize] = true;
        }

        for &(j, _) in &p.links {
            components.join(i, j as usize);
        }

        if p.guard.is_some() {
            if matches!(p.method, Method::Linear | Method::IntegratedHazard) {
                monotone_guards.push(i);
            } else if let Some(other) = grid {
                components.join(i, other);
            } else {
                grid = Some(i);
            }
        }
    }

    let mut groups = Vec::new();
    let mut slots = vec![usize::MAX; n];
    let mut offset = 0;

    // Reserve the first range for grid monitoring. Each range's end
    // doubles as its insertion cursor while packing the member table.
    for i in grid.into_iter().chain(0..n) {
        let root = components.root(i);

        if slots[root] == usize::MAX {
            let monitored = grid == Some(i);

            slots[root] = groups.len();

            groups.push(IntegrationGroup {
                members: offset..offset,
                max_step: if monitored {
                    1
                } else {
                    u64::MAX
                },
                grid: monitored,
            });

            offset += components.size[root];
        }
    }

    let mut members = vec![0; n];

    // One layer of time change. Propose clock endpoints before all
    // consumers. Authoring order does not select a different path.
    let indices = (0..n)
        .filter(|&i| processes[i].clock.is_none())
        .chain((0..n).filter(|&i| processes[i].clock.is_some()));

    for i in indices {
        let p = &processes[i];
        let group = &mut groups[slots[components.root(i)]];

        group.max_step = group.max_step.min(p.max_step);
        members[group.members.end] = i;
        group.members.end += 1;
    }

    IntegrationPlan {
        clock_sources: clock_sources.into(),
        members: members.into(),
        shortest_step: groups.iter().map(|g| g.max_step).min().unwrap_or(u64::MAX),
        groups: groups.into(),
        monotone_guards: monotone_guards.into(),
    }
}
