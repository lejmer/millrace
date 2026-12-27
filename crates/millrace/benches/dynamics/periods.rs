//! Fixed pending work. A self-scheduled message once per tick, no archive.
use super::{ALLOCATOR, Region, black_box, measure, series};
use millrace::dynamics::{Account, Commit, EffectIr, Kind, Progress, ReadIr, Retention, Run, Value, compile_scenario};
use millrace::market::Provider;
use millrace::series::{Audience, Plan, Request, SeriesIr, Source};

pub(super) fn measure_series() {
    for population in [2, 4096] {
        let mut scenario = series(1);

        scenario.work_limit = 1_000_000;
        scenario.retention = Retention::Required { archive: vec![], trace: false };
        scenario.routes[0].fields.push(Kind::Int);
        scenario.events[0].fields = [Value::Int(1)].into_iter().collect();

        scenario.routes[0]
            .actions
            .push(EffectIr::Send { route: 0, delay: 1, fields: vec![ReadIr::Field(0)] }.into());

        scenario.accounts = (0..population)
            .map(|id| Account {
                unit: 0,
                owner: 0,
                opening: i64::from(id % 16),
                delegates: vec![],
            })
            .collect();

        scenario.market.provider = Some(Provider::issue(9, &scenario.accounts));

        let p = measure("economic_compile", population.into(), || compile_scenario(scenario).unwrap());

        let requests = [
            Source::Balance(0),
            Source::Observation { route: 0, field: 0 },
            Source::Deliveries(0),
            Source::Distribution { first: 0, count: population },
        ]
        .into_iter()
        .enumerate()
        .map(|(i, source)| Request {
            name: i.to_string(),
            source,
            expected: None,
            audience: Audience::Owner,
        })
        .collect();

        let grid = measure("series_bind", population.into(), || {
            Plan::bind(&p, SeriesIr { arm: "control".into(), period: 10, requests }).unwrap()
        });

        for n in [100, 10000, 100000] {
            let end = n + 9;
            let mut plain = Run::new(&p).unwrap();

            plain.advance(9, &mut ()).unwrap();
            measure("plain", n, || plain.advance(end, &mut ()).unwrap());

            let all = Region::new(ALLOCATOR);
            let mut r = Run::new(&p).unwrap();

            let (mut stream, mut batch) =
                measure("series_init", n, || (grid.stream(&r, false).unwrap(), Commit::new(true)));

            let mut rows = 0;
            let mut mass = 0;

            let mut advance = |to| {
                loop {
                    let step = r.step_into(to, &mut (), &mut batch).unwrap();

                    stream
                        .observe(&r, step, &batch, &mut |s| {
                            if s.request == 2 {
                                assert_eq!(s.value, Some(Value::Int(10)));
                            }

                            rows += 1;
                            mass += s.frequency.unwrap_or(0);
                            black_box(s);

                            Ok::<_, ()>(())
                        })
                        .unwrap();

                    if step == Progress::Complete {
                        break;
                    }
                }
            };

            advance(9);
            measure("series_run", n, || advance(end));

            let stats = all.change();

            assert_eq!(mass, u64::from(population) * (n / 10 + 1));
            assert_eq!(rows, (3 + u64::from(population.min(16))) * (n / 10 + 1));
            assert_eq!(plain.checkpoint().unwrap(), r.checkpoint().unwrap());

            println!(
                "live,{n},{population},{rows},{}",
                stats.bytes_allocated - stats.bytes_deallocated
            );

            measure("series_drop", n, || drop((stream, batch, r)));
        }
    }
}
