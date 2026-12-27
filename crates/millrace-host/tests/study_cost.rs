//! Admission is distinct from a limited or inconclusive scientific result.
use millrace_host::Host;
use serde_json::{Value, json};

fn scenario(limit: usize, count: usize, width: usize, compare: bool) -> Value {
    let (mut host, mut auth) = Host::with_budget(None, 64 << 20, 256, limit).unwrap();

    let grant = auth.as_object_mut().unwrap();

    grant.remove("actor");
    grant.remove("target");

    let mut send = |command: Value| {
        auth["command"] = command;

        host.request(&serde_json::to_vec(&auth).unwrap())
    };

    let outputs = (0..width).map(|i| format!("out y{i}: int=x; ")).collect::<String>();
    let records = (0..width).map(|i| format!("record m.y{i}; ")).collect::<String>();

    let source = format!(
        "module many; model M {{in x: int; {outputs}}} expt Run {{model m: M; domain m.x in 1..={count}; {records}}}"
    );

    let build = send(json!({"op":"build","files":[{"uri":"many.mr","text":source}],"manifest":null,"base":0}));

    assert_eq!(build["ok"]["revision"], 1, "{build}");

    let response = if compare {
        send(json!({"op":"compare_studies","name":"Run","left":1,"right":1,"steps":1024}))
    } else {
        send(json!({"op":"study","revision":1,"name":"Run","steps":1024,"offset":0}))
    };

    // A refusal must neither poison the session nor leak a reservation.
    assert!(send(json!({"op":"inspect","revision":1}))["ok"].is_object());

    response
}

#[test]
fn more_rows_or_wider_values_can_exhaust_a_fixed_allowance() {
    let limit = 19 << 20;

    assert_eq!(scenario(limit, 2000, 1, false)["ok"]["case_count"], 2000);
    assert_eq!(scenario(limit, 2000, 8, false)["error"]["code"], "memory");
    assert_eq!(scenario(limit, 4096, 1, false)["error"]["code"], "memory");
}

#[test]
fn comparison_admits_both_reports_together() {
    assert_eq!(scenario(36 << 20, 2000, 1, true)["error"]["code"], "memory");
    assert_eq!(scenario(40 << 20, 2000, 1, true)["ok"]["verdict"], "identical");
}
