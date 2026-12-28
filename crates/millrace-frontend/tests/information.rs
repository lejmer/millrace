use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};

fn project(code: &str) -> Workspace {
    let source = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "study.mr", code).unwrap();

    Workspace::standard().update(source).unwrap()
}

const EXAMPLE: &str = include_str!("../../../examples/empirical/payoff.mr");

#[test]
fn knowledge_and_dependency_contracts_are_checked_without_reading_files() {
    for (contract, valid) in [
        ("ensures(depends_on(option.intrinsic, quotes))", true),
        ("ensures(!depends_on(option.intrinsic, quotes))", false),
        ("ensures(depends_only_on(option.intrinsic, quotes))", true),
        ("ensures(available_at(option.intrinsic, first_release))", true),
        ("ensures(available_at(option.intrinsic, expiry))", false),
        ("ensures(known_by(option.intrinsic, option, first_release))", true),
        ("ensures(known_by(option.intrinsic, unknown, correction))", false),
        ("requires(depends_on(option.intrinsic, quotes))", false),
        ("static requires(depends_on(option.spot, quotes))", true),
        ("when (false) { ensures(!depends_on(option.intrinsic, quotes)) }", true),
        ("when (true) { ensures(!depends_on(option.intrinsic, quotes)) }", false),
    ] {
        let source = EXAMPLE.replace("expt Initial", &format!("expt Initial {contract}"));
        let w = project(&source);
        let study = w.study("empirical.payoff", "Initial", &|| false).unwrap().unwrap();

        assert_eq!(study.is_ok(), valid, "{contract} {:?}", study.err());
    }
}

#[test]
fn guard_influence_counts_but_a_proved_inactive_operand_does_not() {
    let code = r"module m;
        model Choice {
            obs hidden: bool;
            param enabled: bool;
            out selected: int = if enabled then (if hidden then 2 else 1) else 0;
        }
        expt Trial
            ensures(!depends_on(choice.selected, choice.hidden))
        {
            model choice: Choice;
            bind choice.hidden = true;
            bind choice.enabled = false;
            record choice.selected;
        }";

    for (from, to, valid) in [
        ("enabled = false", "enabled = false", true),
        ("enabled = false", "enabled = true", false),
        ("choice.selected, choice.hidden", "choice.selected, choice.enabled", false),
    ] {
        let w = project(&code.replace(from, to));
        let result = w.study("m", "Trial", &|| false).unwrap().unwrap();

        assert_eq!(result.is_ok(), valid, "{to} {:?}", result.err());
    }
}
