use std::path::Path;
use std::process::Command;
fn run(text: &str, name: &str, args: &[&str]) -> Result<String, String> {
    let path = std::env::temp_dir().join(format!("millrace-{}-{name}.mr", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let p = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .arg("run")
        .arg(&path)
        .arg(name)
        .args(args)
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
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
    assert!(bad.contains("MR-B004") && bad.lines().count() == 2, "{bad}")
}
#[test]
fn guards_and_faults() {
    let s = "module ex; model Example { param enabled: bool = false; def shared = if enabled then 1 / 0 else 4 / 2; out one: rational = shared; out two: rational = shared ensures(result < 1); }";
    assert_eq!(run(s, "Example", &["--out=one"]).unwrap().trim(), "one = 2");
    assert!(
        run(s, "Example", &["--out=two"])
            .unwrap_err()
            .contains("MR-R004")
    );
    assert!(
        run(s, "Example", &["enabled=true"])
            .unwrap_err()
            .contains("Arithmetic")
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
