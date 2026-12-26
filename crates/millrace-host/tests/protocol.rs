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
        let rows = page["records"].as_array().unwrap();

        assert_eq!(rows.len(), (620 - offset).min(256));

        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["delivery"], (offset + i) / 2);
        }
    }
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
