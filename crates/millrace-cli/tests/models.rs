use std::path::Path;
use std::process::Command;
fn run(text: &str, name: &str, args: &[&str]) -> Result<String, String> {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(format!("{name}.mr"));
    std::fs::write(&path, text).unwrap();
    let p = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .arg("run")
        .arg(&path)
        .arg(name)
        .args(args)
        .output()
        .unwrap();
    if p.status.success() {
        Ok(String::from_utf8(p.stdout).unwrap())
    } else {
        Err(String::from_utf8(p.stderr).unwrap())
    }
}
#[test]
fn subtraction() {
    let text = "module m; using std.finance; unit SEK: Currency(2); unit EUR: Currency(2); model Adjustment { in target_b: Money<SEK>; in current: Money<SEK>; out value: Money<SEK>; def value = target_b - current; }";
    assert_eq!(
        run(text, "Adjustment", &["target_b=120", "current=72"])
            .unwrap()
            .trim(),
        "value = 48"
    );
    assert_eq!(
        run(text, "Adjustment", &["target_b=55", "current=60"])
            .unwrap()
            .trim(),
        "value = -5"
    );
    let bad = run(
        &text.replace("current: Money<SEK>", "current: Money<EUR>"),
        "Adjustment",
        &[],
    )
    .unwrap_err();
    assert!(
        bad.contains("MR-B004") && bad.contains("target_b - current") && bad.contains("^^"),
        "{bad}"
    )
}
#[test]
fn guards_and_faults() {
    let s = "module ex; model Example { param enabled: bool = false; def shared = if enabled then 1 / 0 else 4 / 2; out one: rational = shared; out two: rational = shared ensures(result < 1); }";
    assert_eq!(run(s, "Example", &["--out=one"]).unwrap().trim(), "one = 2");
    assert!(
        run(s, "Example", &["--out=two"])
            .unwrap_err()
            .contains("MR-C005")
    );
    assert!(
        run(s, "Example", &["enabled=true"])
            .unwrap_err()
            .contains("MR-C006")
    );
    let dynamic = s.replace("param enabled: bool = false", "in enabled: bool");
    assert!(
        run(&dynamic, "Example", &["--out=two", "enabled=false"])
            .unwrap_err()
            .contains("MR-R004")
    );
    assert!(
        run(&dynamic, "Example", &["enabled=true"])
            .unwrap_err()
            .contains("MR-R003")
    );
}
#[test]
fn fund() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/language/examples/rebalancing.mr");
    for row in include_str!("../../../docs/fixtures/rebalance.csv")
        .lines()
        .skip(1)
    {
        let r: Vec<_> = row.split(',').collect();
        let p = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("run")
            .arg(&path)
            .arg("RebalancingFund")
            .args([
                format!("wealth={}", r[1]),
                format!("weight_a={}/10000", r[2]),
                format!("weight_b={}/10000", r[3]),
                format!("return_a={}/{}", r[4], r[5]),
                format!("price_b={}", r[6]),
                format!("lot_size={}", r[7]),
                format!("venue_open={}", r[8]),
                "return_b=0".into(),
                "net_flow=0".into(),
            ])
            .output()
            .unwrap();
        assert!(
            p.status.success(),
            "{row} {}",
            String::from_utf8_lossy(&p.stderr)
        );
        assert_eq!(
            String::from_utf8(p.stdout).unwrap().replace('\r', ""),
            format!(
                "adjustment_b = {}\nbuy_lots = {}\nbuy_shares = {}\n",
                r[9], r[10], r[11]
            ),
            "{}",
            r[0]
        );
    }
}

#[test]
fn command_errors_and_renderers() {
    let launch = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_millrace"))
            .args(args)
            .output()
            .unwrap()
    };
    let help = launch(&["run", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("NAME=VALUE"));
    for args in [
        vec!["run"],
        vec!["run", "a.mr", "M", "bad"],
        vec!["check", "--unknown"],
    ] {
        assert_eq!(launch(&args).status.code(), Some(2));
    }
    let source = "module ex;\n// 😃\nmodel Render { in x: int; in y: bool; out z: int = x + y; }";
    let args = ["--locale", "sv", "--diagnostic-format", "json"];
    let result = run(source, "Render", &args).unwrap_err();
    let json: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert_eq!(json["code"], "MR-B004");
    assert_eq!(json["primary"]["line"], 3);
    assert_eq!(json["primary"]["bytes"][0], source.find("x +").unwrap());
    assert_eq!(json["related"][0]["bytes"][0], source.find("y; }").unwrap());
    assert!(json["message"].as_str().unwrap().contains("Oförenliga"));
    let plain = run(source, "Render", &["--color", "never"]).unwrap_err();
    assert!(plain.contains("x + y") && !plain.contains('\u{1b}'));
    assert!(
        run(source, "Render", &["--color", "always"])
            .unwrap_err()
            .contains('\u{1b}')
    );
}
#[test]
fn example_and_rank_warning() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/language/examples");
    let text = include_str!("../../../docs/language/examples/algorithms.mr");
    assert_eq!(run(text, "Example", &[]).unwrap().trim(), "answer = 12");
    assert!(
        run(text, "Example", &["limit=0"])
            .unwrap_err()
            .contains("MR-C005")
    );
    let result = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .arg("eval")
        .arg(examples.join("algebra.mr"))
        .args(["estimate", "--evidence", "--diagnostic-format=json"])
        .output()
        .unwrap();
    assert!(result.status.success());
    let stdout = String::from_utf8(result.stdout).unwrap();
    assert!(stdout.contains("[7/10, 7/10]") && stdout.contains("residual_squared[0] = 1/5"));
    let json: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();
    assert_eq!(json["code"], "MR-W003");
    assert_eq!(json["severity"], "warning");
}
