use millrace_protocol::host::{Client, Command, Document};
use std::io::BufReader;
use std::process::{Command as Process, Stdio};

#[test]
fn rust_client_uses_the_private_pipe() {
    let mut process = Process::new(env!("CARGO_BIN_EXE_millrace"))
        .arg("host")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let mut input = BufReader::new(process.stdout.take().unwrap());
    let mut output = process.stdin.take().unwrap();
    let client = Client::connect(&mut input).unwrap();

    let doc = Document {
        uri: "fund.mr".into(),
        text: include_str!("../../../docs/language/examples/rebalancing.mr").into(),
    };

    let build = Command::Build { base: 0, files: vec![doc], manifest: None };
    let model = client.call(&build, &mut input, &mut output).unwrap();

    assert_eq!(model["revision"], 1);

    let study = Command::Study {
        revision: 1,
        name: "FirstBuyLot".into(),
        steps: 128,
        offset: 0,
    };

    let report = client.call(&study, &mut input, &mut output).unwrap();

    assert_eq!(report["evidence"]["complete"], true);
    drop(output);
    assert!(process.wait().unwrap().success());
}
