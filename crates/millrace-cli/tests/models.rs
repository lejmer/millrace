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
        .arg("--quiet")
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
        run(text, "Adjustment", &["target_b=120", "current=72"]).unwrap().trim(),
        "value = 0.48 SEK"
    );

    assert_eq!(
        run(text, "Adjustment", &["target_b=55", "current=60"]).unwrap().trim(),
        "value = -0.05 SEK"
    );

    let bad = run(&text.replace("current: Money<SEK>", "current: Money<EUR>"), "Adjustment", &[]).unwrap_err();

    assert!(
        bad.contains("MR-B004") && bad.contains("target_b - current") && bad.contains("^^"),
        "{bad}"
    )
}

#[test]
fn guards_and_faults() {
    let s = "module ex; model Example { param enabled: bool = false; def shared = if enabled then 1 / 0 else 4 / 2; out one: rational = shared; out two: rational ensures(result < 1) = shared; }";

    assert_eq!(run(s, "Example", &["--out=one"]).unwrap().trim(), "one = 2");
    assert!(run(s, "Example", &["--out=two"]).unwrap_err().contains("MR-C005"));
    assert!(run(s, "Example", &["enabled=true"]).unwrap_err().contains("MR-C006"));

    let dynamic = s.replace("param enabled: bool = false", "in enabled: bool");

    assert!(
        run(&dynamic, "Example", &["--out=two", "enabled=false"])
            .unwrap_err()
            .contains("MR-R004")
    );

    assert!(run(&dynamic, "Example", &["enabled=true"]).unwrap_err().contains("MR-R003"));
}

#[test]
fn fund() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/language/examples/rebalancing.mr");

    for row in include_str!("../../../docs/fixtures/rebalance.csv").lines().skip(1) {
        let r: Vec<_> = row.split(',').collect();

        let p = Command::new(env!("CARGO_BIN_EXE_millrace"))
            .arg("run")
            .arg(&path)
            .arg("RebalancingFund")
            .arg("--format=json")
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

        assert!(p.status.success(), "{row} {}", String::from_utf8_lossy(&p.stderr));

        let doc: serde_json::Value = serde_json::from_slice(&p.stdout).unwrap();

        let values: Vec<_> = doc["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["kind"] == "output")
            .map(|v| (v["name"].as_str().unwrap(), &v["value"]))
            .collect();

        let expected = |i: usize| r[i].parse::<i64>().unwrap();

        assert_eq!(
            values,
            vec![
                ("adjustment_b", &serde_json::json!({"ratio":[expected(9),1]})),
                ("buy_lots", &serde_json::json!({"int":expected(10)})),
                ("buy_shares", &serde_json::json!({"int":expected(11)})),
            ],
            "{}",
            r[0]
        );
    }
}

#[test]
fn command_errors_and_renderers() {
    let launch = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_millrace")).args(args).output().unwrap();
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
    assert!(run(source, "Render", &["--color", "always"]).unwrap_err().contains('\u{1b}'));
}

#[test]
fn locale_changes_only_the_diagnostic_text() {
    let source = "module m; model M { in x:int; out v:int requires(x>1,x<2) = x; }";

    let report = |language| {
        let stderr = run(source, "M", &["x=0", "--locale", language, "--diagnostic-format=json"]).unwrap_err();

        serde_json::from_str::<serde_json::Value>(&stderr).unwrap()
    };

    let en = report("en");
    let sv = report("sv_SE.UTF-8");

    assert_eq!(en["code"], "MR-C007");
    assert_eq!(sv["code"], en["code"]);
    assert_eq!(sv["severity"], en["severity"]);
    assert_eq!(sv["primary"]["bytes"], en["primary"]["bytes"]);
    assert_eq!(sv["related"][0]["bytes"], en["related"][0]["bytes"]);
    assert!(sv["related"][0]["bytes"].is_array());
    assert!(en["message"].as_str().unwrap().contains("The bound on"));
    assert!(sv["message"].as_str().unwrap().contains("Gränsen för"));

    let syntax = run("module ; model M {}", "M", &["--locale", "sv-SE"]).unwrap_err();

    assert!(syntax.contains("Förväntade en identifierare"));
}

#[test]
fn example_and_rank_warning() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/language/examples");
    let text = include_str!("../../../docs/language/examples/algorithms.mr");

    assert_eq!(run(text, "Example", &[]).unwrap().trim(), "answer = 12");
    assert!(run(text, "Example", &["limit=0"]).unwrap_err().contains("MR-C005"));

    let result = Command::new(env!("CARGO_BIN_EXE_millrace"))
        .arg("eval")
        .arg(examples.join("algebra.mr"))
        .args(["estimate", "--evidence", "--diagnostic-format=json"])
        .output()
        .unwrap();

    assert!(result.status.success());

    let stdout = String::from_utf8(result.stdout).unwrap();

    assert!(stdout.contains("[7/10, 7/10]") && stdout.contains("1/5"));

    let json: serde_json::Value = serde_json::from_slice(&result.stderr).unwrap();

    assert_eq!(json["code"], "MR-W003");
    assert_eq!(json["severity"], "warning");
}

#[test]
fn dynamic_model_calls_are_lazy_and_scoped() {
    let s = "module m; func divide(pos x:int,y:int=x)->rational=x/y;
        model M {in enabled:bool; in x:int;out a:rational=if enabled then value else 9;
        out b:rational=value;def value=divide(x);}";

    assert_eq!(run(s, "M", &["enabled=false", "x=0", "--out=a"]).unwrap().trim(), "a = 9");
    assert!(run(s, "M", &["enabled=false", "x=0"]).unwrap_err().contains("MR-R003"));
    assert_eq!(run(s, "M", &["enabled=true", "x=5"]).unwrap().trim(), "a = 1\nb = 1");
    assert!(run(&s.replace("=x/y", "=enabled"), "M", &["enabled=true", "x=5"]).is_err());

    let cycle = s.replace("def value=divide(x);", "def value=divide(c);def c=value;");

    assert!(run(&cycle, "M", &[]).unwrap_err().contains("MR-B003"));
}

#[test]
fn typed_model_arguments_and_dimension_checks() {
    let s = r"module m; func fit(pos a:matrix<rational,?,?>,pos b:vector<rational,?>)->vector<rational,?> = a\b;
      model M{in a:matrix<rational,?,?>; in b:vector<rational,?>; out x:vector<rational,?> = fit(a,b);}";

    assert_eq!(run(s, "M", &["a=[[1,1],[2,2]]", "b=[1,3]"]).unwrap().trim(), "x = [7/10, 7/10]");

    for a in ["[[1,2]]", "[[1],[1,2]]"] {
        assert!(run(s, "M", &[&format!("a={a}"), "b=[1,2]"]).is_err())
    }

    let columns = "module m; model M {in a:matrix<real,?,2>; out n:int=cols(a);}";

    assert_eq!(run(columns, "M", &["a=[]"]).unwrap().trim(), "n = 2");

    let z = "module m; model M {in z:complex<rational>; out r:rational=real_part(z^2);}";

    assert_eq!(run(z, "M", &["z=[0,1]"]).unwrap().trim(), "r = -1");
}

#[test]
fn shared_model_evidence_and_static_proofs() {
    let s = r"module m; model M {in b:vector<rational,2>; def x=[[1,1],[2,2]]; out a:rational=answer[0]; out c:rational=answer[1];def answer = x\b;}";
    let s = s.replace("def x=", "const x:matrix<rational,2,2> = ");
    let result = run(&s, "M", &["b=[1,3]", "--evidence", "--locale=en"]).unwrap();

    assert_eq!(
        result
            .lines()
            .filter(|line| line.contains("Effective rank") && line.ends_with("  1"))
            .count(),
        1
    );

    assert_eq!(result.matches("0.7").count(), 2);

    let s = "module m; func f(pos x:int)->int static requires(x>0) = x; model M {in x:int;out answer:int=f(x);}";

    assert!(run(s, "M", &["x=1"]).unwrap_err().contains("MR-C004"));

    let fixed = s.replace("in x:int;", "param x:int=1;");

    assert_eq!(run(&fixed, "M", &[]).unwrap().trim(), "answer = 1");
    assert!(run(&fixed, "M", &["x=0"]).unwrap_err().contains("MR-C005"));
}

#[test]
fn independent_obligations() {
    let s = "module m; model M {in x:int;in y:int;out v:int requires(x>1,x<2) = x;out raw:int=x;}";
    let selected = ["x=0", "y=0", "--out=v"];

    for condition in ["x>1,x<2", "x>=2,x<=1", "x==2,x<2", "x>y,y>=x"] {
        let text = s.replace("x>1,x<2", condition);
        let err = run(&text, "M", &selected).unwrap_err();

        assert!(err.contains("MR-C007"), "{condition} {err}");
        assert_eq!(run(&text, "M", &["x=-1", "--out=raw"]).unwrap().trim(), "raw = -1");
    }

    let guard = s.replace("requires(x>1,x<2)", "when(x){requires(x>0)}");

    assert!(run(&guard, "M", &selected).unwrap_err().contains("MR-C003"));

    let guarded = s.replace("requires(x>1,x<2)", "when(false){static requires(x>0)}");

    assert!(run(&guarded, "M", &selected).is_ok());

    let identity = s.replace("requires(x>1,x<2)", "static requires(x==x)");

    assert!(run(&identity, "M", &selected).is_ok());

    let fixed = "module m;model M {param x:int=0;param flag:bool=false;out y:rational=if flag then 1/x else 0;}";

    assert_eq!(run(fixed, "M", &[]).unwrap().trim(), "y = 0");
    assert!(run(fixed, "M", &["flag=true"]).unwrap_err().contains("MR-C006"));
}

#[test]
fn check_initializers_without_ports() {
    for f in ["", "func identity(pos a:int)->int=a;"] {
        let value = if f.is_empty() {
            "base"
        } else {
            "identity(base)"
        };

        let s = format!(
            "module m; {f} model M {{in x:int; param y:int=base+1; const offset:int={value}; const base:int=2;out answer:int=x+y+offset;}}"
        );

        assert_eq!(run(&s, "M", &["x=1"]).unwrap().trim(), "answer = 6");
        assert_eq!(run(&s, "M", &["x=1", "y=0"]).unwrap().trim(), "answer = 3");

        for bad in ["x", "if false then x else 1", "y"] {
            let modified = s.replace("base:int=2", &format!("base:int={bad}"));

            assert!(run(&modified, "M", &["x=1"]).is_err(), "{modified}");
        }

        let failed = s.replace("in x:int;", "in x:int;const unused:rational=1/0;");

        assert!(run(&failed, "M", &["x=1"]).is_err());
    }
}
