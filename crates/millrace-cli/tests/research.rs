use serde_json::{Value, json};
use std::process::Command;

const SOURCE: &str = include_str!("../../../examples/research/credit.mr");
const JOB: &str = include_str!("../../../examples/research/credit.json");

fn execute(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_millrace")).args(args).output().unwrap();

    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    String::from_utf8(output.stdout).unwrap()
}

fn run(source: &str, job: &Value) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");
    let manifest = dir.path().join("job.json");

    std::fs::write(&file, source).unwrap();
    std::fs::write(&manifest, job.to_string()).unwrap();

    serde_json::from_str(&execute(&[
        "research",
        "--format",
        "json",
        file.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
    ]))
    .unwrap()
}

#[test]
fn generation_and_replay_bind_source_catalogue_proxy_and_vintage() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");
    let manifest = dir.path().join("job.json");
    let generated = dir.path().join("result.mr");
    let target = generated.to_str().unwrap();

    std::fs::write(&file, SOURCE).unwrap();
    std::fs::write(&manifest, JOB).unwrap();

    let args = [
        "research",
        "--format",
        "json",
        file.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
        "--emit",
        target,
    ];

    let list: Value = serde_json::from_str(&execute(&[
        "research",
        "--format",
        "json",
        file.to_str().unwrap(),
        "--manifest",
        manifest.to_str().unwrap(),
        "--assumptions",
        "desk.reserve",
    ]))
    .unwrap();

    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["revision"], 1);

    let report: Value = serde_json::from_str(&execute(&args)).unwrap();

    assert_eq!(report["source"], std::fs::read_to_string(target).unwrap());
    assert_eq!(report["selected"]["cut"], 3);
    assert_eq!(report["output_dependencies"]["inputs"], json!(["funds", "reserve"]));
    assert_eq!(report["contract_dependencies"]["shared_predicates"], json!(["ValidReserve"]));
    assert_eq!(report["executable_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(report["assumptions"][0]["revision"], 2);
    assert_eq!(report["assumptions"][1]["revision"], 1);
    assert_eq!(report["family"], 12);

    let result = &report["status"]["Evaluated"];

    assert_eq!(result["misses"], 1);
    assert_eq!(result["null_misses"], 5);
    assert_eq!(result["beats_null"], false);
    assert_eq!(result["holdout"][7]["feature"]["revision"], 1);
    assert_eq!(report, run(SOURCE, &serde_json::from_str(JOB).unwrap()));
    execute(&["check", target]);

    for study in ["AboveCut", "BelowCut"] {
        assert!(execute(&["study", target, study]).contains("Entailed"));
    }

    assert!(
        !Command::new(env!("CARGO_BIN_EXE_millrace"))
            .args(args)
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn unavailable_evidence_and_failed_searches_do_not_become_positive_claims() {
    let mut job: Value = serde_json::from_str(JOB).unwrap();

    job["budget"] = json!(1);

    let hints = job["hints"].clone();

    job["hints"].as_array_mut().unwrap().push(json!({"cut": 3, "high": true}));

    let partial = run(SOURCE, &job);

    assert_eq!(partial["status"], "Incomplete");
    assert!(partial["selected"].is_null());
    assert_eq!(partial["ranked"].as_array().unwrap().len(), 1);
    job["hints"] = hints;
    job["budget"] = json!(20);
    job["dataset"]["features"][4]["available"] = json!(11);

    let leak = run(SOURCE, &job);

    assert_eq!(leak["status"]["RejectedData"]["Future"], 10);
    job["proxy"] = Value::Null;

    let sim = run(SOURCE, &job);

    assert_eq!(sim["status"], "SimulationOnly");

    let no_match = run(&SOURCE.replace("funds > reserve", "funds > reserve + reserve + reserve"), &job);

    assert_eq!(no_match["status"], "NoMatch");
    assert_eq!(no_match["ranked"].as_array().unwrap().len(), 10);
    assert_ne!(no_match["fingerprint"], sim["fingerprint"]);
    job["context"]["known"] = json!(110);
    assert_eq!(run(SOURCE, &job)["selected"]["cut"], 4);
}

#[test]
fn written_supports_cross_the_original_word_limit() {
    let mut source = String::from(
        "module wide;\nmodel AccountTest { in x: int; def ready = x > 0; out ready: bool; }\nscenario S { model desk: AccountTest; }\nquery Wide { using S; domain desk.x in {0, 1};\n",
    );

    for i in 0..70 {
        source.push_str(&format!("premise P{i} = desk.x > 0;\ncandidate P{i};\n"));
    }

    source.push_str("target desk.ready; find minimal supports; }\n");

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("wide.mr");

    std::fs::write(&file, source).unwrap();

    let text = execute(&["study", file.to_str().unwrap(), "Wide"]);

    assert!(text.contains("70 minimal supports") && text.contains("{P69}"), "{text}");
}

#[test]
fn unused_ports_and_predicates_are_not_required_evidence() {
    let src = SOURCE.replace(
        "param reserve: int;",
        "param reserve: int; in dormant: int; premise Idle = dormant > 0;",
    );

    let report = run(&src, &serde_json::from_str(JOB).unwrap());

    assert_eq!(report["assumptions"].as_array().unwrap().len(), 2);
    assert_eq!(report["selected"]["cut"], 3);
}

#[test]
fn blocked_holdout_requires_a_single_sampling_design() {
    let mut job: Value = serde_json::from_str(JOB).unwrap();

    job["independent_blocks"] = json!([10, 22]);
    assert_eq!(run(SOURCE, &job)["status"]["RejectedData"], "Dependence");
    job["dataset"]["independent_holdout"] = json!(false);

    let report = run(SOURCE, &job);
    let result = &report["status"]["Evaluated"];

    assert_eq!(result["effective_sample_size"], 2.0);
    assert_eq!(result["misses"], 1);
    assert_eq!(result["independent_blocks"], json!([10, 22]));
    assert!(result["radius"].is_null());

    job["memberships"] = json!({"shock:opening": [10, 12], "subject:7": [12, 14]});
    assert_eq!(run(SOURCE, &job)["status"]["Evaluated"]["effective_sample_size"], 2.);

    for pair in [[8, 10], [10, 22], [10, 11]] {
        job["memberships"]["subject:7"] = json!(pair);
        assert_eq!(run(SOURCE, &job)["status"]["RejectedData"], "Dependence");
    }
}

#[test]
fn written_supports_resume_across_processes_only_on_matching_sources() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("source.mr");
    let checkpoint = dir.path().join("supports.cursor");
    let src = include_str!("../../../docs/language/examples/rebalancing.mr");

    std::fs::write(&file, src).unwrap();

    let source = file.to_str().unwrap();
    let saved = checkpoint.to_str().unwrap();

    let first = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .args([
            "study",
            source,
            "SufficientConditions",
            "--branches",
            "1",
            "--save",
            saved,
        ])
        .output()
        .unwrap();

    assert!(first.status.success());
    assert!(String::from_utf8_lossy(&first.stdout).contains("Incomplete search"));
    assert!(String::from_utf8_lossy(&first.stderr).contains("MR-O002"));

    let more = ["study", source, "SufficientConditions", "--resume", saved];

    assert_eq!(execute(&more), execute(&["study", source, "SufficientConditions"]));
    std::fs::write(&file, format!("{src}\n")).unwrap();

    let stale = Command::new(env!("CARGO_BIN_EXE_millrace")).args(more).output().unwrap();

    assert!(!stale.status.success() && stale.stdout.is_empty());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("MR-C009"));
}

#[test]
fn external_credit_series_reproduce_every_decision_and_pin_the_capture() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");
    let manifest = dir.path().join("job.json");
    let csv = dir.path().join("observations.csv");

    std::fs::write(&file, SOURCE).unwrap();

    let rows = include_str!("../../../examples/research/credit.csv");

    std::fs::write(&csv, rows).unwrap();

    let mut job: Value = serde_json::from_str(JOB).unwrap();
    let original = run(SOURCE, &job);

    let read = || {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .args(["research", "--format", "json"])
            .arg(&file)
            .arg("--manifest")
            .arg(&manifest)
            .arg("--observations")
            .arg(&csv)
            .output()
            .unwrap()
    };

    std::fs::write(&manifest, job.to_string()).unwrap();
    assert!(!read().status.success());

    job["dataset"]["features"] = json!([]);
    job["dataset"]["labels"] = json!([]);
    std::fs::write(&manifest, job.to_string()).unwrap();

    let projected = read();

    assert!(projected.status.success(), "{}", String::from_utf8_lossy(&projected.stderr));

    let report: Value = serde_json::from_slice(&projected.stdout).unwrap();

    for field in [
        "vintage",
        "status",
        "selected",
        "ranked",
        "assumptions",
        "proxy",
    ] {
        assert_eq!(report[field], original[field], "{field}");
    }

    assert_eq!(report["observations_sha256"].as_str().unwrap().len(), 64);

    let changed = rows.replace("feature,24,27,2,", "feature,24,28,2,");

    assert_ne!(changed, rows);
    std::fs::write(&csv, changed).unwrap();

    let later: Value = serde_json::from_slice(&read().stdout).unwrap();

    assert_ne!(later["observations_sha256"], report["observations_sha256"]);
    assert_eq!(later["status"], original["status"]);

    std::fs::write(&csv, rows.replace("label,", "unknown,")).unwrap();
    assert!(!read().status.success());
}

#[test]
fn shared_shocks_survive_renaming_and_a_different_recipient() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");
    let manifest = dir.path().join("credit.json");

    std::fs::write(&file, SOURCE).unwrap();

    let evaluate = |series: &str, shock: &str, observer: u64| {
        let mut job: Value = serde_json::from_str(JOB).unwrap();

        job["context"]["observer"] = json!(observer);
        job["proxy"]["observer"] = json!(observer);
        job["memberships"] = json!({ (shock): [10] });

        job["registration"] = json!({
            "series": series,
            "protocol": "credit",
            "authority": "synthetic release register"
        });

        std::fs::write(&manifest, job.to_string()).unwrap();

        let output = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .env("MILLRACE_HISTORY", dir.path())
            .args(["research", "--format", "json"])
            .arg(&file)
            .output()
            .unwrap();

        assert!(output.status.success(), "{output:?}");

        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };

    let first = evaluate("bank", "shock:auction", 1);

    assert_eq!(first["disclosure"], "registered");
    assert_eq!(evaluate("firm", "shock:auction", 2)["disclosure"], "reused");
    assert_eq!(evaluate("shop", "shock:news", 2)["disclosure"], "registered");
    assert_eq!(evaluate("bank", "shock:auction", 1), first);
}

#[test]
fn offline_research_joins_both_histories_before_publication() {
    use sha2::{Digest, Sha256};
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let source = root.join("credit.mr");
    let manifest = root.join("credit.json");
    let csv = root.join("feed.csv");

    fs::write(&source, SOURCE).unwrap();
    fs::write(&csv, include_str!("../../../examples/research/credit.csv")).unwrap();

    let invoke = |history: &tempfile::TempDir, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .current_dir(root)
            .env("MILLRACE_HISTORY", history.path())
            .args(["research", "--format", "json"])
            .args(args)
            .output()
            .unwrap()
    };

    let report = |output: std::process::Output| {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };

    let capture = |name: &str| {
        let mut job: Value = serde_json::from_str(JOB).unwrap();

        job["registration"] = json!({"series":"synthetic", "protocol":name, "authority":"desk"});
        job["memberships"] = json!({"shock:opening":[10]});
        job["dataset"]["features"] = json!([]);
        job["dataset"]["labels"] = json!([]);
        fs::write(&manifest, job.to_string()).unwrap();

        report(invoke(&first, &["credit.mr", "--observations", "feed.csv", "--bundle", name]))
    };

    let fresh = capture("one.mrb");
    let spent = capture("two.mrb");

    assert_eq!(fresh["disclosure"], "registered");
    assert_eq!(spent["disclosure"], "reused");

    for path in [source, manifest, csv] {
        fs::remove_file(path).unwrap();
    }

    assert_eq!(report(invoke(&second, &["one.mrb", "--emit", "proxy.mr"])), fresh);

    let verify = ["one.mrb", "--verify-source", "proxy.mr"];

    assert_eq!(report(invoke(&second, &verify)), fresh);

    let proxy = root.join("proxy.mr");
    let original_source = fs::read_to_string(&proxy).unwrap();

    assert!(original_source.contains("// Premises SHA-256"));
    fs::write(&proxy, original_source.replace("// Premises SHA-256", "// Detached")).unwrap();

    let changed_source = invoke(&second, &verify);

    assert!(!changed_source.status.success());
    assert!(changed_source.stdout.is_empty());
    assert_eq!(report(invoke(&second, &["two.mrb"])), spent);
    assert_eq!(report(invoke(&other, &["two.mrb"])), spent);
    assert_eq!(report(invoke(&other, &["two.mrb"])), spent);

    // Conflicting recipient history cannot be overwritten by the sender.
    assert!(!invoke(&other, &["one.mrb", "--output", "conflict"]).status.success());
    assert!(!root.join("conflict").exists());
    assert!(!invoke(&second, &["one.mrb", "--manifest", "other.json"]).status.success());

    let original = fs::read(root.join("one.mrb")).unwrap();
    let path = root.join("changed.mrb");

    let rejected = || {
        assert!(!invoke(&second, &["changed.mrb", "--emit", "generated.mr"]).status.success());
        assert!(!root.join("generated.mr").exists());
    };

    fs::write(&path, &original[..original.len() - 1]).unwrap();
    rejected();

    let mut changed = original.clone();

    *changed.last_mut().unwrap() ^= 1;
    fs::write(&path, changed).unwrap();
    rejected();

    // Even a well-formed header with a new checksum must match the rerun.
    let end = 16 + u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
    let mut header: Value = serde_json::from_slice(&original[16..end]).unwrap();

    header["job"]["seal"]["evidence"] = json!(vec![0_u8; 32]);

    let body = serde_json::to_vec(&header).unwrap();
    let mut edited = original[..12].to_vec();

    edited.extend((body.len() as u32).to_le_bytes());
    edited.extend(&body);
    edited.extend(Sha256::digest(&body));
    edited.extend(&original[end + 32..]);
    fs::write(&path, edited).unwrap();
    rejected();
}

#[test]
fn equivalent_prediction_loss_requires_positive_evidence_and_fresh_exposure() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");
    let manifest = file.with_extension("json");

    std::fs::write(&file, SOURCE).unwrap();

    let mut job: Value = serde_json::from_str(JOB).unwrap();

    job["registration"] = json!({"series":"synthetic", "protocol":"loss", "authority":"desk"});

    let data = &mut job["dataset"];

    data["as_of"] = json!(2100);
    data["decisions"] = json!((1..=1000).map(|i| 2 * i).collect::<Vec<_>>());

    for (name, offset) in [("features", 0), ("labels", 1)] {
        let rows = (1..=1000)
            .map(|i| {
                let t = i * 2 + offset;

                json!({"event":t, "available":t, "revision":1, "value":0})
            })
            .collect::<Vec<_>>();

        data[name] = json!(rows);
    }

    let mut check = |margin: f64, history: &str| {
        job["equivalence_margin"] = json!(margin);
        std::fs::write(&manifest, job.to_string()).unwrap();

        let root = dir.path().join(history);

        std::fs::create_dir_all(&root).unwrap();

        let result = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .env("MILLRACE_HISTORY", root)
            .args(["research", "--format", "json"])
            .arg(&file)
            .output()
            .unwrap();

        assert!(result.status.success(), "{result:?}");

        serde_json::from_slice::<Value>(&result.stdout).unwrap()
    };

    let wide = check(0.2, "one");

    assert_eq!(wide["equivalent_loss"], true);
    assert_eq!(wide["status"]["Evaluated"]["beats_null"], false);
    assert_eq!(check(0.01, "two")["equivalent_loss"], false);
    assert_eq!(check(0.2, "two")["equivalent_loss"], Value::Null);

    job["equivalence_margin"] = json!(1.);
    std::fs::write(&manifest, job.to_string()).unwrap();

    let invalid = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .env("MILLRACE_HISTORY", dir.path())
        .arg("research")
        .arg(&file)
        .output()
        .unwrap();

    assert!(!invalid.status.success());
}

#[test]
fn competing_protocols_share_one_durable_disclosure_history() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");

    std::fs::write(&file, SOURCE).unwrap();

    let invoke = |protocol: &str| {
        let mut job: Value = serde_json::from_str(JOB).unwrap();

        job["looks"] = json!([6, 12]);

        job["registration"] = json!({
            "series": "desk-daily-credit",
            "protocol": protocol,
            "authority": "synthetic release register"
        });

        let manifest = dir.path().join(format!("{protocol}.json"));

        std::fs::write(&manifest, job.to_string()).unwrap();

        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .env("MILLRACE_HISTORY", dir.path())
            .args(["research", "--format", "json"])
            .arg(&file)
            .arg("--manifest")
            .arg(manifest)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    };

    let collect = |child: std::process::Child| {
        let output = child.wait_with_output().unwrap();

        assert!(output.status.success());

        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };

    let children = ["alpha", "beta"].map(invoke);
    let reports = children.map(collect);

    assert_eq!(reports.iter().filter(|r| r["disclosure"] == "registered").count(), 1);

    for (name, report) in ["alpha", "beta"].into_iter().zip(reports) {
        assert_eq!(collect(invoke(name)), report);

        let score = &report["status"]["Evaluated"];
        let reused = report["disclosure"] == "reused";

        assert_eq!(report["planned_looks"], json!([6, 12]));

        assert_eq!(
            score["looks"].as_array().unwrap().len(),
            if reused {
                0
            } else {
                2
            }
        );

        assert_eq!(
            score["family"],
            if reused {
                12
            } else {
                24
            }
        );

        assert_eq!(
            report["status"]["Evaluated"]["radius"].is_null(),
            report["disclosure"] == "reused"
        );
    }

    for name in ["alpha", "beta"] {
        let destination = dir.path().join(name);

        let output = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .env("MILLRACE_HISTORY", dir.path())
            .args(["research", "--output-format", "csv", "--output"])
            .arg(&destination)
            .arg(&file)
            .arg("--manifest")
            .arg(dir.path().join(format!("{name}.json")))
            .output()
            .unwrap();

        assert!(output.status.success(), "{output:?}");

        let scores = std::fs::read_to_string(destination.join("scores.csv")).unwrap();
        let rules = std::fs::read_to_string(destination.join("assumptions.csv")).unwrap();

        assert!(rules.lines().next().unwrap().ends_with("expires,withdrawn"));

        let looks = std::fs::read_to_string(destination.join("looks.csv")).unwrap();
        let report = collect(invoke(name));

        assert!(scores.contains(report["fingerprint"].as_str().unwrap()));
        assert!(scores.contains(report["disclosure"].as_str().unwrap()));
        assert_eq!(looks.lines().count(), 3);

        assert_eq!(
            looks.lines().last().unwrap().ends_with(r",\N,\N"),
            report["disclosure"] == "reused"
        );
    }

    // A torn final frame also invalidates a retry of an earlier request.
    let history = dir
        .path()
        .read_dir()
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "history"))
        .unwrap();

    let file = std::fs::OpenOptions::new().write(true).open(history).unwrap();

    file.set_len(file.metadata().unwrap().len() - 1).unwrap();
    drop(file);

    let refused = invoke("alpha").wait_with_output().unwrap();

    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
}

#[test]
fn calibrated_rule_cannot_hide_a_late_label_behind_a_parent_fit() {
    let mut job: Value = serde_json::from_str(JOB).unwrap();

    job["context"]["known"] = json!(9);
    job["context"]["effective"] = json!(9);
    job["rules"][0]["available"] = json!(9);
    job["rules"][0]["calibration"] = json!("limit");

    job["fits"] = json!({
        "limit": {
            "method": "integer ceiling",
            "frozen": 9,
            "parents": ["balances"],
            "inputs": []
        },
        "balances": {
            "method": "maximum balance at approval",
            "frozen": 7,
            "parents": [],
            "inputs": [
                {"decision": 6, "feature_revision": 1, "label_revision": 1}
            ]
        },
        "inactive": {"method": "other desk", "frozen": 31, "inputs": []}
    });

    let clean = run(SOURCE, &job);

    assert_eq!(clean["fits"].as_object().unwrap().len(), 2);
    assert_eq!(clean["fits"]["balances"], job["fits"]["balances"]);
    assert_eq!(clean["selected"]["cut"], 3);

    job["feature_fits"] = json!([{"decision": 10, "revision": 1, "fit": "limit"}]);
    assert_eq!(run(SOURCE, &job)["feature_fits"], job["feature_fits"]);

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("credit.mr");
    let manifest = dir.path().join("credit.json");

    std::fs::write(&file, SOURCE).unwrap();

    for (field, replacement) in [
        ("/feature_fits/0/decision", json!(8)),
        ("/feature_fits/0/revision", json!(2)),
        ("/fits/balances/inputs/0/decision", json!(10)),
        ("/fits/balances/inputs/0/decision", json!(8)),
        ("/fits/balances/inputs/0/feature_revision", json!(2)),
        ("/fits/balances/inputs/0/label_revision", json!(2)),
        ("/fits/balances/frozen", json!(6)),
    ] {
        let mut changed = job.clone();

        *changed.pointer_mut(field).unwrap() = replacement;
        std::fs::write(&manifest, changed.to_string()).unwrap();

        let rejected = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("research")
            .arg(&file)
            .output()
            .unwrap();

        assert!(!rejected.status.success());
        assert!(String::from_utf8_lossy(&rejected.stderr).contains("MR-D005"));
        assert!(rejected.stdout.is_empty());
    }
}
