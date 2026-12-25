//! One subscriber. Replace the publisher at each committed boundary
//! without walking all the other eligible publishers.
use millrace::dynamics::{
    Delivery, Fault, Kind, ReadIr, Retention, RouteIr, Run, ScenarioIr, Time, Value, compile_scenario,
};
use millrace::network::{
    Binding, Change, Channel, Definition, Input, Link, Multiplicity, NetworkIr, Origin, Output, Port, Response, Role,
    Subsystem, Visits,
};
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;
use std::hint::black_box;
use std::time::Instant;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

const EDITS: u32 = 256;

fn population(n: u32) -> ScenarioIr {
    let port = Port { kind: Kind::Int, channel: Channel::Event };

    let mut network = NetworkIr {
        subsystems: vec![Subsystem { key: 1, parent: None }],
        definitions: vec![
            Definition {
                key: 1,
                input: Some(Input { port, mode: Multiplicity::One }),
                output: None,
            },
            Definition {
                key: 2,
                input: None,
                output: Some(Output { port, argument: Kind::Int, delay: 0, policy: 0 }),
            },
        ],
        responses: vec![Response::Pass],
        bindings: Vec::with_capacity(n as usize + 1),
        roles: Vec::with_capacity(n as usize + 1),
        links: Vec::with_capacity(n as usize),
    };

    network.roles.push(Role {
        key: 0,
        definition: 0,
        entity: 1,
        subsystem: 0,
        inbox: Some(1),
        active: true,
    });

    network.bindings.push(None);

    for i in 1..=n {
        let key = u64::from(i);

        network.roles.push(Role {
            key,
            definition: 1,
            entity: 0,
            subsystem: 0,
            inbox: None,
            active: i == 1,
        });

        network.bindings.push(Some(Binding {
            trigger: 0,
            argument: ReadIr::Literal(Value::Int(i64::from(i))),
            origin: Origin::Endogenous,
            driver: None,
        }));

        network.links.push(Link { key, from: i, to: 0, active: i == 1 });
    }

    let route = |name: &str, recipient, fields| RouteIr {
        name: name.into(),
        event: name.into(),
        fields,
        source: 0,
        recipient,
        validity: None,
        ordered: false,
        call: None,
        actions: vec![],
    };

    ScenarioIr {
        actors: vec!["Issuer".into(), "Consumer".into()],
        network: Some(Box::new(network)),
        ticks_per_second: 1,
        batch_limit: 10,
        work_limit: 1000,
        retention: Retention::Required { archive: vec![1], trace: false },
        routes: vec![
            route("Activate", 0, vec![]),
            route("Report", 1, vec![Kind::Int]),
        ],
        events: (1..=u64::from(EDITS) + 1)
            .map(|id| Delivery {
                id,
                route: 0,
                occurrence: id,
                at: Time::new(id, 0),
                occurred: id,
                revision: 0,
                fields: Default::default(),
                precedence: None,
            })
            .collect(),
        ..Default::default()
    }
}

fn measure<T>(phase: &str, n: u32, f: impl FnOnce() -> T) -> T {
    let region = Region::new(ALLOCATOR);
    let start = Instant::now();
    let result = black_box(f());
    let ns = start.elapsed().as_nanos();
    let stats = region.change();
    let net = stats.bytes_allocated as i64 - stats.bytes_deallocated as i64;

    println!(
        "{phase},{n},{ns},{},{},{},{net}",
        stats.allocations, stats.reallocations, stats.bytes_allocated
    );

    result
}

fn replacement(i: u64) -> [Change; 4] {
    [
        Change::Disconnect(i),
        Change::Retire(i),
        Change::Enter(i + 1),
        Change::Connect(i + 1),
    ]
}

fn sample(n: u32) {
    let all = Region::new(ALLOCATOR);
    let s = measure("build", n, || population(n));
    let p = measure("compile", n, || compile_scenario(s).unwrap());
    let mut run = measure("prepare", n, || Run::new(&p).unwrap());

    measure("first", n, || run.advance(1, &mut ()).unwrap());

    let mut times = [0u64; EDITS as usize];

    measure("replace_dispatch", n, || {
        for i in 1..=u64::from(EDITS) {
            let start = Instant::now();
            let visits = run.edit(run.sequence(), &replacement(i)).unwrap();

            times[i as usize - 1] = start.elapsed().as_nanos() as u64;
            assert_eq!(visits, Visits { roles: 3, links: 2 });
            run.advance(i + 1, &mut ()).unwrap();
        }
    });

    times.sort_unstable();
    println!("edit_median,{n},{},0,0,0,0", times[127]);
    println!("edit_p99,{n},{},0,0,0,0", times[253]);

    let saved = measure("save", n, || run.checkpoint().unwrap());

    measure("rejected", n, || {
        for _ in 0..10_000 {
            assert_eq!(
                run.edit(run.sequence(), &[Change::Disconnect(u64::from(EDITS) + 1)]),
                Err(Fault::Conflict)
            );
        }
    });

    assert_eq!(saved, run.checkpoint().unwrap());

    let other = measure("restore", n, || Run::restore(&p, &saved).unwrap());

    assert_eq!(saved, other.checkpoint().unwrap());

    let inbox = other.inbox(1, 1).unwrap();

    assert_eq!(inbox.len(), EDITS as usize + 1);

    for (i, d) in inbox.iter().enumerate() {
        assert_eq!(d.fields.get(0), Some(Value::Int(i as i64 + 1)));
    }

    measure("drop", n, || drop((other, run, saved)));
    drop(p);

    let stats = all.change();

    assert_eq!(stats.bytes_allocated, stats.bytes_deallocated);
}

fn dense(n: u32) {
    let all = Region::new(ALLOCATOR);
    let mut s = population(n);
    let net = s.network.as_mut().unwrap();

    net.definitions[0].input.as_mut().unwrap().mode = Multiplicity::Sum;

    for r in &mut net.roles {
        r.active = true;
    }

    for e in &mut net.links {
        e.active = true;
    }

    let p = compile_scenario(s).unwrap();
    let mut r = Run::new(&p).unwrap();

    measure("dense_first", n, || r.advance(1, &mut ()).unwrap());
    r.advance(2, &mut ()).unwrap();
    measure("dense_warm", n, || r.advance(3, &mut ()).unwrap());

    let expected = i64::from(n) * i64::from(n + 1) / 2;
    let inbox = r.inbox(1, 1).unwrap();

    assert_eq!(inbox.len(), 3);
    assert!(inbox.iter().all(|e| e.fields.get(0) == Some(Value::Int(expected))));
    drop(r);
    drop(p);

    let stats = all.change();

    assert_eq!(stats.bytes_allocated, stats.bytes_deallocated);
}

fn main() {
    println!("phase,n,ns,allocations,reallocations,requested,net");

    for n in [512, 1024, 16_384, 262_144] {
        sample(n);
        dense(n);
    }
}
