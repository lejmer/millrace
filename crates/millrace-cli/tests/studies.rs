use std::process::Command;

const FUND: &str = include_str!("../../../docs/language/examples/rebalancing.mr");
fn invoke(text: &str, name: &str, steps: usize) -> (bool, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("study.mr");
    std::fs::write(&path, text).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .arg("study")
        .arg(path)
        .arg(name)
        .arg("--steps")
        .arg(steps.to_string())
        .output()
        .unwrap();
    (
        result.status.success(),
        String::from_utf8(result.stdout).unwrap(),
        String::from_utf8(result.stderr).unwrap(),
    )
}
fn study(text: &str, name: &str) -> String {
    let (ok, out, err) = invoke(text, name, 128);
    assert!(ok, "{err}");
    out
}
#[test]
fn threshold_and_minimality() {
    let out = study(FUND, "FirstBuyLot");
    assert!(
        out.contains("if venue_open then return_a >= lot_size / 480")
            && out.contains("if !venue_open then false")
    );
    assert!(study(&FUND.replace("100_000", "50_000"), "FirstBuyLot").contains("lot_size / 240"));
    let (ok, out, err) = invoke(FUND, "FirstBuyLot", 2);
    assert!(
        ok && out.contains("Open obligation") && err.contains("MR-O001") && !out.contains("480")
    );
    let out = study(FUND, "SufficientConditions");
    assert!(out.contains("2 minimal supports"));
    assert!(out.contains("{fund.VenueAvailable, StrongShock}"));
    assert!(out.contains("{fund.VenueAvailable, PositiveShock, SingleShareLot}"));
    assert_eq!(out.matches("remove ").count(), 5);
    let more = study(
        &FUND.replace("{ 1, 2 }", "{ 1, 2, 3 }"),
        "SufficientConditions",
    );
    assert!(more.contains("{fund.VenueAvailable, StrongShock, SingleShareLot}"));
    assert!(!more.contains("{fund.VenueAvailable, StrongShock}"));
}
#[test]
fn intervention_and_falsification() {
    let (ok, out, err) = invoke(FUND, "LotSizeEffect", 128);
    assert!(
        ok && out.contains("4800 -> 4800")
            && out.matches("1 -> 0").count() == 2
            && err.contains("MR-W001")
    );
    let s = study(FUND, "LargerLotsReduceDemand");
    assert!(
        s.contains("Counterexample")
            && s.contains("return_a=1/200")
            && s.matches("buy_shares=2").count() == 2
    );
    let non_exhaustive = FUND.replace(
        " < baseline.fund.buy_shares",
        " <= baseline.fund.buy_shares",
    );
    assert!(study(&non_exhaustive, "LargerLotsReduceDemand").contains("Open obligation"));
    let duplicate = FUND.replace(
        "intervene fund.lot_size",
        "bind fund.lot_size=1; intervene fund.lot_size",
    );
    assert!(
        invoke(&duplicate, "LotSizeEffect", 128)
            .2
            .contains("MR-C008")
    );
}
#[test]
fn closed_venue() {
    let roles = include_str!("../../../docs/language/conformance.md")
        .split("```mr\n")
        .filter_map(|s| s.split_once("```"))
        .map(|x| x.0)
        .find(|s| s.starts_with("module controls.roles;"))
        .unwrap();
    assert!(study(roles, "Filter").contains("No eligible cases"));
    assert!(study(roles, "Support").contains("0 minimal supports"));
    assert!(study(roles, "Claim").contains("Counterexample"));
    let bad = roles.replace("expt Filter {", "expt Filter requires(v.Available) {");
    assert!(invoke(&bad, "Filter", 128).2.contains("MR-C005"));
    let finite = roles
        .replace("bind v.open = false;", "")
        .replace(
            "hyp Claim { using Closed;",
            "hyp Claim { using Closed; domain v.open in {true,false};",
        )
        .replace("find counterexample;", "prove;");
    assert!(study(&finite, "Claim").contains("Counterexample"));
    let true_only = finite.replace("{true,false}", "{true}");
    assert!(study(&true_only, "Claim").contains("Entailed"));
}
#[test]
fn generation_and_package_are_exclusive() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("fund.mr");
    let emitted = dir.path().join("selection.mr");
    let package = dir.path().join("selection.pkg");
    std::fs::write(&file, FUND).unwrap();
    let cli = || Command::new(env!("CARGO_BIN_EXE_millrace"));
    for name in ["FirstBuyLot", "LotSizeEffect"] {
        let output = cli()
            .arg("emit")
            .arg(&file)
            .arg(name)
            .arg("--output")
            .arg(&emitted)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), name == "FirstBuyLot")
    }
    let generated = std::fs::read_to_string(&emitted).unwrap();
    assert!(!generated.contains("LotSizeEffect"));
    assert_eq!(study(&generated, "FirstBuyLot"), study(FUND, "FirstBuyLot"));
    for first in [true, false] {
        let result = cli()
            .arg("package")
            .arg(&emitted)
            .arg(&package)
            .output()
            .unwrap();
        assert_eq!(result.status.success(), first)
    }
    assert!(
        cli()
            .arg("verify")
            .arg(&package)
            .output()
            .unwrap()
            .status
            .success()
    );
}
#[test]
fn contracts_precede_publication() {
    let invalid = FUND.replace("0.40", "1.00");
    let (ok, out, err) = invoke(&invalid, "FirstBuyLot", 128);
    assert!(!ok && out.is_empty() && err.contains("MR-C005"));
    let cancel = "module m; model A { in n: int; out y: int = n - n; } expt Change { model a: A; intervene a.n { baseline=1; treatment=2; } record a.y; }";
    let (ok, out, err) = invoke(cancel, "Change", 128);
    assert!(
        ok && out.contains("0 -> 0") && err.contains("MR-W002"),
        "{out} {err}"
    );
}

#[test]
fn an_excluded_case_never_demands_the_other_arm() {
    let s = "module m; model M {param n:int; out x:rational=1/n;}
        hyp H {model v:M; intervene v.n {baseline=1; treatment=0;}
          given baseline.v.x>2; expect treatment.v.x>0; find counterexample;}";
    assert!(study(s, "H").contains("No eligible cases"));
    let admitted = s.replace("baseline.v.x>2", "baseline.v.x>0");
    assert!(!invoke(&admitted, "H", 128).0);
    let separate = admitted.replace("treatment.v.x>0", "baseline.v.x>0");
    assert!(study(&separate, "H").contains("Entailed"));
}
#[test]
fn case_contracts_observe_phase_and_applicability() {
    let s = "module m;model M {param open:bool;out active:bool=open;}
        expt P when(v.open){ensures(v.active)} { model v:M;bind v.open=false;record v.active;}";
    assert!(study(s, "P").contains("false"));
    let bad = s.replace("when(v.open)", "when(true)");
    assert!(invoke(&bad, "P", 128).2.contains("MR-C005"));
    let excluded = bad.replace("record", "given v.open; record");
    assert!(study(&excluded, "P").contains("No eligible cases"));
    assert!(
        invoke(&excluded.replace("ensures", "requires"), "P", 128)
            .2
            .contains("MR-C005")
    );
}
