#[path = "support/client.rs"]
mod support;

use millrace_host::Host;
use serde_json::{Value, json};
use support::{Client, build};

fn request(host: &mut Host, hello: &Value, command: Value) -> Value {
    let frame = json!({"v":1,"session":hello["session"],"key":hello["key"],"command":command});

    host.request(&serde_json::to_vec(&frame).unwrap())
}

#[test]
fn rust_authoring_and_paged_history() {
    let mut client = Client::open();
    let command = build(310);

    client.send(command.clone()).unwrap();

    let graph = client.send(json!({"op":"inspect","revision":1})).unwrap();

    assert_eq!(graph["manifest"], command["manifest"]);

    let target = client.send(json!({"op":"start","revision":1})).unwrap()["target"].take();

    client
        .send(
            json!({"op":"control","target":target,"version":0,"action":{"kind":"resume","through":310,"quantum":1000}}),
        )
        .unwrap();

    for offset in [0, 1, 255, 256, 512, 619, 620] {
        let page = client.send(json!({"op":"trace","target":target,"offset":offset})).unwrap();
        let mut wire = Vec::new();

        client.wire(json!({"op":"trace","target":target,"offset":offset}), &mut wire);
        assert_eq!(serde_json::from_slice::<Value>(&wire).unwrap()["ok"], page);

        let rows = page["records"].as_array().unwrap();

        assert_eq!(rows.len(), (620 - offset).min(256));

        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["delivery"], (offset + i) / 2);
        }
    }
}

#[test]
fn owner_successor_can_span_multiple_history_pages() {
    let (mut host, hello) = Host::open(None, usize::MAX, 620).unwrap();

    let mut send = |command| request(&mut host, &hello, command)["ok"].take();

    assert_eq!(send(build(310))["revision"], 1);

    let target = send(json!({"op":"start","revision":1}))["target"].take();
    let before = send(json!({"op":"snapshot","target":target}));

    send(json!({"op":"control","target":target,"version":0,"action":{"kind":"resume","through":310,"quantum":1000}}));

    let delta = send(json!({"op":"changes","target":target,"cursor":before["cursor"]}));
    let rows = delta["records"].as_array().unwrap();

    assert_eq!(rows.len(), 620);
    assert_eq!(rows[619]["delivery"], 309);

    let next = send(json!({"op":"changes","target":target,"cursor":delta["cursor"]}));

    assert_eq!(next["idle"], true);
    assert_eq!(next["records"], json!([]));
}

#[test]
fn admission_precedes_mutation() {
    let cmd = build(1);

    let (mut host, hello) = Host::open(None, serde_json::to_vec(&cmd).unwrap().len() + 68, 256).unwrap();

    assert_eq!(request(&mut host, &hello, cmd)["ok"]["revision"], 1);

    assert_eq!(
        request(&mut host, &hello, json!({"op":"start","revision":1}))["error"]["code"],
        "audit_full"
    );

    let state = request(&mut host, &hello, json!({"op":"list"}));

    assert_eq!(state["ok"]["audit"], 1);
    assert_eq!(state["ok"]["runs"], json!([]));
}

#[test]
fn exclusive_restart_invalidates_sessions_and_rejects_damaged_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let open = || Host::open(Some(&path), 1 << 20, 256);

    let (mut host, hello) = open().unwrap();

    assert!(open().is_err());
    assert_eq!(request(&mut host, &hello, build(2))["ok"]["revision"], 1);
    drop(host);

    let (mut host, _) = open().unwrap();

    assert_eq!(request(&mut host, &hello, json!({"op":"list"}))["error"]["code"], "denied");
    drop(host);

    let mut bytes = std::fs::read(&path).unwrap();

    bytes[32] ^= 1;
    std::fs::write(&path, &bytes).unwrap();
    assert!(open().is_err());
    bytes[32] ^= 1;
    std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    assert!(open().is_err());
}

#[test]
fn wire_and_tree_agree_on_tails_and_actor_scope() {
    let mut client = Client::open();

    client.send(support::population(300)).unwrap();

    let target = client.send(json!({"op":"start","revision":1})).unwrap()["target"].take();
    let mut buffer = vec![];

    for offset in [0, 256, 300] {
        let cmd = json!({"op":"columns","target":target,"version":0,"offset":offset});

        client.wire(cmd.clone(), &mut buffer);

        assert_eq!(
            serde_json::from_slice::<Value>(&buffer).unwrap()["ok"],
            client.send(cmd).unwrap()
        );
    }

    let grant = client.send(json!({"op":"grant","target":target,"actor":299})).unwrap();

    client.as_reader(grant);

    let state = client.send(json!({"op":"snapshot","target":target})).unwrap()["state"].take();

    assert_eq!(state["accounts"], json!([{"account":299,"balance":299,"unit":0}]));
    assert_eq!(state["routes"], json!([]));
}

#[test]
fn cancelled_reads_and_byte_refusals_do_not_publish() {
    let limit = 180_000;

    let (mut host, h) = Host::with_budget(None, 1 << 20, 256, limit).unwrap();

    let command = build(1);

    assert_eq!(request(&mut host, &h, command)["ok"]["revision"], 1);

    let token = millrace_compilation::CancellationToken::default();

    token.cancel();

    let frame = json!({"v":1,"session":h["session"],"key":h["key"],"command":{"op":"inspect","revision":1}});

    assert_eq!(
        host.cancellable(&serde_json::to_vec(&frame).unwrap(), token)["error"]["code"],
        "cancelled"
    );

    // A small live run fits. Bound the loop by the budget itself, since
    // every accepted command consumes at least its encoded length.
    let mut accepted = 0;

    for _ in 0..limit {
        let start = request(&mut host, &h, json!({"op":"start","revision":1}));

        if start.get("error").is_some() {
            assert_eq!(start["error"]["code"], "memory");
            break;
        }

        accepted += 1;
    }

    assert!(accepted > 0 && accepted < limit);
    assert_eq!(request(&mut host, &h, json!({"op":"list"}))["ok"]["audit"], accepted + 1);
}

#[test]
fn old_journals_stay_readable() {
    use sha2::{Digest, Sha256};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("v1");

    let (mut host, h) = Host::open(None, 1 << 20, 256).unwrap();

    let cmd = build(2);
    let answer = request(&mut host, &h, cmd.clone());
    let result = Sha256::digest(serde_json::to_vec(&answer["ok"]).unwrap());
    let bytes = serde_json::to_vec(&cmd).unwrap();

    let chain = Sha256::new()
        .chain_update([0; 32])
        .chain_update(&bytes)
        .chain_update(result)
        .finalize();

    let mut legacy = b"MRLOG001".to_vec();

    legacy.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    legacy.extend_from_slice(&bytes);
    legacy.extend_from_slice(&result);
    legacy.extend_from_slice(&chain);
    std::fs::write(&path, legacy).unwrap();

    let (mut host, h) = Host::open(Some(&path), 1 << 20, 256).unwrap();

    assert_eq!(request(&mut host, &h, json!({"op":"list"}))["ok"]["head"], 1);
}

#[test]
fn recovery_cannot_spend_new_memory_on_a_refused_batch() {
    fn start(host: &mut Host, h: &Value) -> u64 {
        assert_eq!(request(host, h, build(310))["ok"]["revision"], 1);
        assert_eq!(request(host, h, json!({"op":"start","revision":1}))["ok"]["target"]["run"], 1);

        request(host, h, json!({"op":"list"}))["ok"]["memory"]["reserved"]
            .as_u64()
            .unwrap()
    }

    let (mut probe, h) = Host::open(None, 1 << 20, 256).unwrap();

    let baseline = start(&mut probe, &h) as usize;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");

    let (mut host, h) = Host::with_budget(Some(&path), 1 << 20, 256, baseline + 4096).unwrap();

    start(&mut host, &h);

    let target = json!({"revision":1,"run":1});

    let status = request(
        &mut host,
        &h,
        json!({"op":"control","target":target,"version":0,
        "action":{"kind":"resume","quantum":1024,"through":310}}),
    )["ok"]
        .take();

    let records = status["records"].as_u64().unwrap();

    assert!(records > 0 && records < 620 && records.is_multiple_of(2));
    assert_eq!(status["diagnostics"][0]["evidence"]["fault"], "Exhausted");

    let snapshot = json!({"op":"snapshot","target":target});
    let before = request(&mut host, &h, snapshot.clone())["ok"]["state"].take();

    assert_eq!(before["pending"], 310 - records / 2);
    drop(host);

    let (mut host, h) = Host::open(Some(&path), 1 << 20, 256).unwrap();

    assert_eq!(request(&mut host, &h, snapshot)["ok"]["state"], before);
}

#[test]
fn cancelled_mutation_still_returns_a_recoverable_receipt() {
    let (mut host, h) = Host::open(None, 1 << 20, 256).unwrap();

    let session = millrace_protocol::host::Client::from_grant(h.clone()).unwrap();
    let token = millrace_compilation::CancellationToken::default();

    token.cancel();

    let cmd = serde_json::from_value(build(1)).unwrap();

    let first = session
        .invoke_with_retry(&cmd, Some("install"), |frame| Ok(host.cancellable(frame, token)))
        .unwrap();

    let repeated = session
        .invoke_with_retry(&cmd, Some("install"), |frame| Ok(host.request(frame)))
        .unwrap();

    assert_eq!(first, repeated);
    assert_eq!(request(&mut host, &h, json!({"op":"list"}))["ok"]["audit"], 1);
}

#[test]
fn summary_equality_includes_hidden_tail_balances() {
    let mut client = Client::open();
    let mut command = support::population(300);

    client.send(command.clone()).unwrap();
    command["base"] = json!(1);
    command["manifest"]["scenario"]["accounts"][299]["opening"] = json!(0);
    client.send(command).unwrap();

    let mut start = |revision: u64| client.send(json!({"op":"start","revision":revision})).unwrap()["target"].take();
    let left = start(1);
    let right = start(2);
    let comparison = client.send(json!({"op":"compare","left":left,"right":right})).unwrap();

    assert_eq!(comparison["left"]["balances"].as_array().unwrap().len(), 256);
    assert_eq!(comparison["left"]["balances"], comparison["right"]["balances"]);
    assert_eq!(comparison["same_summary"], false);
    assert!(comparison["first"].is_null());
}

#[test]
fn inspection_preserves_template_edges_and_member_scope() {
    let mut client = Client::open();
    let job: Value = serde_json::from_str(include_str!("../../../examples/dynamics/population.json")).unwrap();
    let source = include_str!("../../../docs/language/examples/population.mr");

    client
        .send(json!({"op":"build","base":0,"files":[{"uri":"population.mr","text":source}],"manifest":job}))
        .unwrap();

    let graph = client.send(json!({"op":"inspect","revision":1})).unwrap();
    let actors = &graph["plan"]["actors"];

    assert_eq!(actors.as_array().unwrap().len(), 2);
    assert_eq!(actors[1]["slots"], json!({"start":1,"end":13}));

    let link = graph["plan"]["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "attendance")
        .unwrap();

    assert_eq!(link["source"], actors[1]["id"]);
    assert_eq!(link["recipient"], actors[0]["id"]);

    assert_eq!(
        link["slots"]["end"].as_u64().unwrap() - link["slots"]["start"].as_u64().unwrap(),
        12
    );

    let target = client.send(json!({"op":"start","revision":1})).unwrap()["target"].take();
    let grant = client.send(json!({"op":"grant","target":target,"actor":12})).unwrap();

    client.as_reader(grant);

    let response = client.send(json!({"op":"snapshot","target":target})).unwrap();
    let state = &response["state"];

    assert_eq!(state["name"], "workers[11]");
    assert_eq!(state["member_key"], "11");
    assert_eq!(state["routes"].as_array().unwrap().len(), 4);
}

#[test]
fn series_respect_scope_and_branch_history_without_retaining_a_trace() {
    let (mut host, owner) = Host::open(None, 1 << 24, 1).unwrap();

    let mut command = support::population(300);
    let scenario = &mut command["manifest"]["scenario"];

    scenario["work_limit"] = json!(1000);
    scenario["retention"] = json!({"Required":{"archive":[],"trace":false}});

    command["manifest"]["series"] = json!({"arm":"baseline","period":2,"requests":[
        {"name":"mine","source":{"Balance":0},"audience":{"Actor":0}},
        {"name":"private","source":{"Balance":1}},
        {"name":"cross","source":{"Distribution":{"first":0,"count":300}},"audience":"Research"},
        {"name":"events","source":{"Deliveries":0},"audience":"Research"}
    ]});

    assert_eq!(request(&mut host, &owner, command)["ok"]["revision"], 1);

    let target = request(&mut host, &owner, json!({"op":"start","revision":1}))["ok"]["target"].take();
    let grant = |actor: Value| json!({"op":"grant","target":target,"actor":actor});
    let researcher = request(&mut host, &owner, grant(Value::Null))["ok"].take();
    let actor = request(&mut host, &owner, grant(json!(0)))["ok"].take();
    let other = request(&mut host, &owner, grant(json!(1)))["ok"].take();
    let page = |name: &str| json!({"op":"series","target":target,"first":0,"periods":1,"name":name});

    let control = |version: u64, through: u64| {
        json!({
            "op": "control",
            "target": target,
            "version": version,
            "action": {"kind": "resume", "quantum": 200, "through": through},
        })
    };

    assert_eq!(request(&mut host, &owner, control(0, 1))["ok"]["records"], 0);

    let checkpoint =
        request(&mut host, &owner, json!({"op":"checkpoint","target":target,"version":1}))["ok"]["checkpoint"].take();

    assert_eq!(request(&mut host, &researcher, page("private"))["error"]["code"], "denied");
    assert_eq!(request(&mut host, &actor, page("cross"))["error"]["code"], "denied");
    assert_eq!(request(&mut host, &other, page("mine"))["error"]["code"], "denied");

    let own = request(&mut host, &actor, page("mine"));

    assert_eq!(own["ok"]["rows"][0]["value"]["Money"]["minor"], 0);
    assert!(own["ok"].get("evidence").is_none());

    let first = request(&mut host, &researcher, page("cross"));

    assert_eq!(first["ok"]["next"], 256);

    let mut next = page("cross");

    next["offset"] = json!(256);
    next["version"] = json!(1);

    let end = request(&mut host, &researcher, next.clone());

    assert_eq!(end["ok"]["rows"].as_array().unwrap().len(), 44);
    assert_eq!(end["ok"]["rows"][43]["value"]["Money"]["minor"], 299);
    assert_eq!(request(&mut host, &owner, control(1, 7))["ok"]["version"], 2);
    assert_eq!(request(&mut host, &researcher, next)["error"]["code"], "stale_command");

    let mut query = page("events");

    query["periods"] = json!(u64::from(u32::MAX) + 1);

    let event_rows = request(&mut host, &researcher, query.clone());

    assert_eq!(event_rows["ok"]["rows"][0]["value"]["Int"], 1);
    assert_eq!(event_rows["ok"]["rows"][3]["value"]["Int"], 0);

    let branch = request(
        &mut host,
        &owner,
        json!({"op":"branch","target":target,"checkpoint":checkpoint}),
    )["ok"]["target"]
        .take();

    query["target"] = branch;
    assert_eq!(request(&mut host, &researcher, query.clone())["error"]["code"], "denied");
    assert_eq!(request(&mut host, &owner, query)["ok"]["rows"].as_array().unwrap().len(), 1);

    let mut resume = control(2, 599);

    resume["action"]["quantum"] = json!(u64::from(u32::MAX) + 1);
    assert_eq!(request(&mut host, &owner, resume)["ok"]["version"], 3);

    let mut window = page("mine");

    window["periods"] = json!(300);

    let first = request(&mut host, &actor, window.clone());

    assert_eq!(first["ok"]["next"], 256);
    assert!(first["ok"].get("version").is_none());

    window["offset"] = json!(256);

    assert_eq!(
        request(&mut host, &actor, window.clone())["ok"]["rows"]
            .as_array()
            .unwrap()
            .len(),
        44
    );

    window["version"] = json!(3);
    assert_eq!(request(&mut host, &actor, window)["error"]["code"], "denied");
}

#[test]
fn study_plan_needs_no_provider_and_links_to_its_source() {
    let mut client = Client::open();
    let source = include_str!("../../../examples/empirical/payoff.mr");

    client
        .send(json!({"op":"build","files":[{"uri":"payoff.mr","text":source}],"manifest":null,"base":0}))
        .unwrap();

    let page = |offset| json!({"op":"study_plan","revision":1,"name":"Initial","offset":offset});
    let result = client.send(page(5)).unwrap();

    assert_eq!(result["total"], 7);
    assert_eq!(result["rows"].as_array().unwrap().len(), 2);
    assert_eq!(result["rows"][0]["details"]["physical"], "last_price");
    assert_eq!(result["rows"][0]["site"]["uri"], "payoff.mr");
    assert_eq!(result["rows"][1]["details"]["known_at"], 11);
    assert!(!result.to_string().contains("prices.csv"));
    assert_eq!(client.send(page(7)).unwrap()["rows"], json!([]));
}

#[test]
fn study_inputs_are_request_local_and_replace_neither_the_source_nor_the_cache() {
    let mut client = Client::open();
    let source = include_str!("../../../examples/empirical/payoff.mr").replace("data/prices.csv", "../unavailable.csv");

    client
        .send(json!({"op":"build","files":[{"uri":"payoff.mr","text":source}],"manifest":null,"base":0}))
        .unwrap();

    let csv = include_str!("../../../examples/empirical/data/prices.csv");
    let encode = |text: &str| text.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();

    let run =
        |name: &str, inputs: Value| json!({"op":"study_inputs","name":name,"steps":100,"revision":1,"inputs":inputs});

    let good = json!([["quotes", encode(csv)]]);
    let initial = client.send(run("Initial", good.clone())).unwrap();
    let projected = client.send(run("Projected", good.clone())).unwrap();
    let revised = client.send(run("Revised", good.clone())).unwrap();

    assert_eq!(initial["cases"], projected["cases"]);
    assert_ne!(initial["cases"], revised["cases"]);

    let evidence = &initial["context"]["observations"][0];

    assert_eq!(evidence["reads"], 1);
    assert_eq!(evidence["known_at"], 11);
    assert_eq!(evidence["snapshot"].as_array().unwrap().len(), 32);

    let changed = json!([["quotes", encode(&csv.replace("104.50", "105.50"))]]);
    let edited = client.send(run("Initial", changed)).unwrap();

    assert_ne!(initial["cases"], edited["cases"]);
    assert_ne!(evidence["snapshot"], edited["context"]["observations"][0]["snapshot"]);

    for input in [
        json!([]),
        json!([["quotes", "0"]]),
        json!([["quotes", "zz"]]),
        json!([["other", encode(csv)]]),
        json!([good[0], good[0]]),
    ] {
        assert!(client.send(run("Initial", input)).is_err());
    }

    assert!(
        client
            .send(json!({"op":"study","revision":1,"steps":100,"name":"Initial"}))
            .is_err()
    );

    assert_eq!(initial, client.send(run("Initial", good)).unwrap());
}

#[test]
fn paired_decisions_are_invariant_to_an_unavailable_correction() {
    let mut client = Client::open();
    let source = include_str!("../../../examples/tour/inventory.mr");

    client
        .send(json!({"op":"build","files":[{"uri":"inventory.mr","text":source}],"manifest":null,"base":0}))
        .unwrap();

    let mut study = |csv: &str| {
        let data = csv.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();

        client
            .send(json!({
                "op":"study_inputs","name":"ReorderEarlier","steps":100,"revision":1,"inputs":[["orders",data]]
            }))
            .unwrap()
    };

    let csv = include_str!("../../../examples/tour/data/orders.csv");
    let original = study(csv);
    let revised = study(&csv.replace(",1,16", ",1,9999"));
    let visible = study(&csv.replace(",0,13", ",0,16"));

    assert_eq!(original["cases"], revised["cases"]);
    assert_ne!(original["cases"], visible["cases"]);
    assert_eq!(original["eligible"], 1);
    assert_eq!(original["context"]["conditions"].as_array().unwrap().len(), 2);
}

#[test]
fn frame_size_does_not_change_command_semantics() {
    let (mut host, hello) = Host::open(None, usize::MAX, 256).unwrap();

    let request = json!({"v":1,"session":hello["session"],"key":hello["key"],"command":{"op":"list"}});
    let mut frame = serde_json::to_vec(&request).unwrap();
    let expected = host.request(&frame);

    assert!(expected.get("ok").is_some());
    frame.resize((8 << 20) + 1, b' ');
    assert_eq!(host.request(&frame), expected);
}
