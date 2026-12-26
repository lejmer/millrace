//! A trusted worker executable has the same pinned plan and no authority
//! to publish. The coordinator can replace it between any two cuts.
#[allow(dead_code)]
#[path = "economy/scenario.rs"]
mod scenario;

use millrace::{
    dynamics::{Run, compile_scenario},
    partitions::{Coordinator, Limits, Receipt, execute},
};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

const LIMITS: Limits = Limits {
    partitions: 4,
    dependencies: 16,
    cut_bytes: 4 << 20,
    message_bytes: 1 << 20,
    attempts: 2,
    steps: 1024,
};

fn main() {
    let plan = compile_scenario(scenario::economy(400, scenario::stochastic())).unwrap();

    if std::env::args().nth(1).as_deref() == Some("--worker") {
        let mut msg = Vec::new();

        std::io::stdin()
            .take(LIMITS.message_bytes as u64 + 1)
            .read_to_end(&mut msg)
            .unwrap();

        let response = execute(&plan, &mut (), LIMITS, &msg, || false).unwrap();

        std::io::stdout().write_all(&response).unwrap();
        return;
    }

    let studies = [0, 1].map(|replicate| (&plan, millrace::dynamics::Realisation { replicate, ..plan.realisation }));
    let mut coordinator = Coordinator::new(&studies, LIMITS).unwrap();

    for tick in [7, 11] {
        coordinator.begin(tick).unwrap();

        let workers = std::array::from_fn::<_, 2, _>(|i| {
            let mut worker = Command::new(std::env::current_exe().unwrap())
                .arg("--worker")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();

            worker
                .stdin
                .take()
                .unwrap()
                .write_all(&coordinator.dispatch(i, &[]).unwrap())
                .unwrap();

            worker
        });

        for worker in workers.into_iter().rev() {
            let out = worker.wait_with_output().unwrap();

            assert!(out.status.success());
            assert_eq!(coordinator.receive(&out.stdout).unwrap(), Receipt::Accepted);
        }

        coordinator.publish(tick).unwrap();
        coordinator = Coordinator::restore(&studies, LIMITS, &coordinator.checkpoint().unwrap()).unwrap();
    }

    for (i, (plan, driver)) in studies.iter().enumerate() {
        let mut serial = Run::replicate(plan, &[], *driver).unwrap();

        for tick in [7, 11] {
            serial.advance(tick, &mut ()).unwrap()
        }

        let observed = coordinator.read(i).unwrap();

        assert_eq!(serial.checkpoint().unwrap(), observed.checkpoint().unwrap());

        println!(
            "Replicate {i} matched {} serial records through tick {}",
            observed.trace().len(),
            observed.tick()
        )
    }
}
