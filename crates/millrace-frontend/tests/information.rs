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

#[test]
fn static_flow_uses_only_conditions_established_for_this_obligation() {
    let source = r"module m;
        model Choice {
            obs hidden: bool;
            param enabled: bool;
            out selected: int = if enabled then (if hidden then 2 else 1) else 0;
        }
        expt Trial
            RULE
        {
            model choice: Choice;
            bind choice.hidden = true;
            domain choice.enabled in { false, true };
            record choice.selected;
        }";

    // Ask the IR checker for a proof even for a normal ensures clause.
    // Success with a residual runtime check would miss this regression.
    let check = "ensures(!depends_on(choice.selected, choice.hidden))";

    for (rule, valid) in [
        ("CHECK", false),
        ("when (choice.hidden) { requires(choice.enabled == false) } CHECK", true),
        ("requires(choice.enabled == false) CHECK", true),
        ("when (choice.enabled == false) { CHECK }", true),
        ("when (choice.enabled == true) { CHECK }", false),
        (
            "when (choice.enabled == true) { requires(choice.enabled == false) } CHECK",
            false,
        ),
        ("ensures(choice.enabled == false) CHECK", false),
        ("ensures(depends_on(choice.selected, choice.enabled))", true),
        ("ensures(depends_only_on(choice.selected, choice.enabled, choice.hidden))", true),
    ] {
        let w = project(&source.replace("RULE", &rule.replace("CHECK", check)));
        let bound = w.study("m", "Trial", &|| false).unwrap().unwrap().unwrap();
        let mut study = bound.study.clone();

        study.information[0].mandatory = true;

        let result = millrace_studies::study::check_information(bound.model(), &study);

        assert_eq!(result.is_ok(), valid, "{rule} {:?}", result.err());
    }
}

#[test]
fn filters_narrow_comparisons_and_domains_replace_defaults() {
    let source = r"module m;
        model Choice {
            obs hidden: bool;
            param score: int = 0;
            out selected: int = if score > 0 then (if hidden then 2 else 1) else 0;
        }
        expt Trial
            ensures(depends_on(choice.selected, choice.hidden))
        {
            model choice: Choice;
            bind choice.hidden = true;
            domain choice.score in { 0, 1 };
            FILTER
            record choice.selected;
        }";

    for (filter, valid) in [
        ("", true),
        ("given choice.score <= 0;", false),
        ("given choice.score >= 0;", true),
        ("given choice.score > 0;", true),
    ] {
        let w = project(&source.replace("FILTER", filter));
        let result = w.study("m", "Trial", &|| false).unwrap().unwrap();

        assert_eq!(result.is_ok(), valid, "{filter} {:?}", result.err());
    }
}

#[test]
fn checked_selection_keeps_proof_scope_and_rejects_stale_guard_indices() {
    use millrace_studies::study::{Discharge, analyze_information};

    let source = EXAMPLE.replace(
        "expt Initial",
        "expt Initial
    ensures(available_at(option.intrinsic, first_release))
    when (false)
    {
        ensures(!depends_on(option.intrinsic, quotes))
    }",
    );

    let workspace = project(&source);

    let bound = workspace
        .study("empirical.payoff", "Initial", &|| false)
        .unwrap()
        .unwrap()
        .unwrap();

    let plan = analyze_information(bound.model(), &bound.study).unwrap();
    let states: Vec<_> = plan.obligations().map(|(_, state)| state).collect();

    assert_eq!(states, [Discharge::Established, Discharge::Inactive]);

    let mut edited = bound.study.clone();

    edited.guards.clear();

    assert!(analyze_information(bound.model(), &edited).is_err());
    assert_eq!(plan.obligations().count(), 2);
}

#[test]
fn a_missing_hypothesis_cannot_be_proved_by_an_ir_client() {
    use millrace_studies::study::{Budget, check, run};

    let workspace = project(include_str!("../../../examples/tour/traffic.mr"));

    let bound = workspace
        .study("traffic", "AddingCapacityNeverHurts", &|| false)
        .unwrap()
        .unwrap()
        .unwrap();

    let mut study = bound.study.clone();
    let backend = millrace_vm::BytecodeBackend { instruction_limit: 1_000_000 };

    let report = run(bound.model(), &study, &backend, Budget::default()).unwrap();

    assert_eq!(report.eligible, 3);
    assert_eq!(report.cases.len(), 1);

    study.target = None;

    assert!(check(bound.model(), &study, &backend).is_err());
    assert!(run(bound.model(), &study, &backend, Budget::default()).is_err());
}
