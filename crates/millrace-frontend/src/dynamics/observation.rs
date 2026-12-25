use super::{BTreeSet, Binding, EffectIr, Fault, Map, ReadIr, ScenarioIr, SourceSpan};

pub(super) struct Producers<'a> {
    sources: Map<String, Option<&'a Binding>>,
    occupied: BTreeSet<u32>,
}

impl<'a> Producers<'a> {
    pub fn index(s: &ScenarioIr, bindings: &'a [Binding]) -> Self {
        let mut sources = Map::new();

        for b in bindings {
            let actor = &s.actors[b.actor as usize];

            for key in [&b.declaration, actor] {
                let previous = sources.entry(key.clone()).or_insert(Some(b));

                if previous.is_some_and(|p| p.actor != b.actor) {
                    *previous = None;
                }
            }
        }

        let mut occupied = BTreeSet::new();

        occupied.extend(
            s.events
                .iter()
                .filter(|e| e.occurred >= s.start || e.at.tick > s.start)
                .map(|e| e.route),
        );

        occupied.extend(s.market.positions.iter().flat_map(|p| [p.fill, p.report]).flatten());
        occupied.extend(s.market.venues.iter().map(|v| v.clearing_route));
        occupied.extend(s.calendars.iter().map(|c| c.route));
        occupied.extend(s.processes.iter().filter_map(|p| p.guard.map(|g| g.route)));

        for a in s.routes.iter().flat_map(|r| &r.actions) {
            if let EffectIr::Send { route, .. } | EffectIr::Transfer { notice: Some((route, _)), .. } = a.effect {
                occupied.insert(route);
            }
        }

        Self { sources, occupied }
    }
}

/// Resolve after all producers have been checked. Binding order is immaterial.
pub(super) struct ObservationLink {
    pub key: String,
    pub route: u32,
    pub delay: u64,
    pub site: SourceSpan,
}

impl ObservationLink {
    pub fn resolve(
        &self,
        s: &mut ScenarioIr,
        producers: &mut Producers<'_>,
        published: &Map<(u32, String), u32>,
    ) -> Result<(), Fault> {
        let target = &s.routes[self.route as usize];
        let exact = producers.sources.contains_key(self.key.as_str());

        let (source, output) = if !exact && let Some((source, key)) = self.key.rsplit_once('.') {
            (source, Some(key))
        } else {
            (self.key.as_str(), None)
        };

        let b = producers.sources.get(source).ok_or(Fault::Missing)?.ok_or(Fault::Conflict)?;

        if b.actor != target.source {
            return Err(Fault::Access);
        }

        let from = b.route.ok_or(Fault::Missing)?;
        let origin = s.routes.get(from as usize).ok_or(Fault::Missing)?;

        let fields = if let Some(name) = output {
            let result = *published.get(&(b.actor, name.to_owned())).ok_or(Fault::Missing)?;

            vec![ReadIr::Result(result)]
        } else {
            if origin.fields != target.fields || origin.event != target.event {
                return Err(Fault::Type);
            }

            (0..target.fields.len() as u32).map(ReadIr::Field).collect()
        };

        // A named producer cannot be bypassed by another delivery on the same route.
        if !producers.occupied.insert(self.route) {
            return Err(Fault::Conflict);
        }

        s.routes[from as usize]
            .actions
            .push(EffectIr::Send { route: self.route, delay: self.delay, fields }.into());

        Ok(())
    }
}
