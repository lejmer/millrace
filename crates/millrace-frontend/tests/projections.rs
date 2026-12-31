use millrace::{BytecodeBackend, Data, ModelProgram};
use millrace_frontend::Workspace;
use millrace_numerics::{Number, Rational};
use millrace_source::{SourceRevision, SourceSnapshot};
use millrace_symbols::dynamics::Realisation;

const CALCULUS: &str = include_str!("../../../examples/probability/calculus.mr");
const MARKET: &str = include_str!("../../../examples/probability/market.mr");
const COINS: &str = include_str!("../../../examples/probability/coins.mr");

fn workspace(text: &str) -> Workspace {
    Workspace::standard()
        .update(SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "test.mr", text).unwrap())
        .unwrap()
}

fn run(
    text: &str,
    module: &str,
    model: &str,
    outputs: &[&str],
    test: impl FnOnce(&mut millrace::ActivationWorker<'_>, &[millrace::RootId]),
) {
    let w = workspace(text);
    let diagnostics = w.diagnostics(1, &|| false).unwrap();

    assert!(!diagnostics.has_errors(), "{diagnostics:?}");

    let m = w.model(module, model, &|| false).unwrap().unwrap();
    let m = m.as_ref().as_ref().unwrap();
    let roots = outputs.iter().map(|name| m.outputs[*name].0).collect::<Vec<_>>();
    let site = w.source(1).unwrap().span(0..0).unwrap();
    let program = ModelProgram::compile(m, &roots, site).unwrap();
    let prepared = program.prepare(&BytecodeBackend { instruction_limit: 10000 }).unwrap();

    test(&mut prepared.worker(), &roots);
}

fn numbers(w: &mut millrace::ActivationWorker<'_>, roots: &[millrace::RootId]) -> Vec<f64> {
    let values = w.evaluate_values(&Default::default()).unwrap();

    roots
        .iter()
        .map(|root| {
            let x = &values[root];

            let Data::Num(Number::Real(x)) = x else {
                panic!("expected real")
            };

            *x
        })
        .collect()
}

#[test]
fn differentiate_only_the_requested_graph() {
    run(
        CALCULUS,
        "calculus",
        "Analysis",
        &["value", "direct", "derivative"],
        |w, roots| {
            assert_eq!(numbers(w, roots), [30., 30., 11.]);
        },
    );

    let bad = CALCULUS.replace("polynomial(value)", "polynomial(exponential)");
    let w = workspace(&bad);
    let bound = w.model("calculus", "Analysis", &|| false).unwrap().unwrap();
    let issue = bound.as_ref().as_ref().unwrap_err();

    assert_eq!(issue.kind, millrace_diagnostics::IssueKind::MissingInterpretation);
    assert!(!issue.related.is_empty());
}

#[test]
fn reject_binding_and_visibility_errors() {
    for bad in [
        CALCULUS.replace("x = _", ""),
        CALCULUS.replace("x = 4.0", "y = 4.0"),
        CALCULUS.replace("x = 4.0", "x = 4.0, x = 5.0"),
        CALCULUS.replace(".bind(x = 4.0)", ""),
        CALCULUS.replace("polynomial(value)", "polynomial(x)"),
        CALCULUS.replace(
            "def curve = polynomial(value);",
            "def local: real = 1.0; def curve = polynomial(value + local);",
        ),
    ] {
        assert!(workspace(&bad).diagnostics(1, &|| false).unwrap().has_errors(), "{bad}");
    }
}

#[test]
fn normal_aliases_and_replay() {
    run(
        MARKET,
        "market",
        "Analysis",
        &["expected", "realized", "variance"],
        |w, roots| {
            let first = numbers(w, roots);

            assert_eq!(first[0], 20.);
            assert_eq!(first[2], 4.);
            assert_eq!(numbers(w, roots), first);
            w.set_realisation(Realisation::default(), 1);

            let second = numbers(w, roots);

            assert_ne!(first[1], second[1]);
            assert_eq!(second[2], 4.);
            w.set_realisation(Realisation::default(), 0);
            assert_eq!(numbers(w, roots), first);
        },
    );

    let independent = MARKET
        .replace(
            "    out domestic:",
            "    sample other: real = normal(mean = 0.0, deviation = 1.0) independent;\n\n    out domestic:",
        )
        .replace("3.0 * shock", "3.0 * other");

    for (source, variance) in [
        (independent.clone(), 34.),
        (independent.replace("independent;", "shared common;"), 4.),
    ] {
        run(&source, "market", "Analysis", &["variance"], |w, roots| {
            assert_eq!(numbers(w, roots), [variance])
        });
    }
}

#[test]
fn exact_joint_extraction_keeps_coordinate_identity() {
    run(COINS, "coins", "Pair", &["repeated", "independent"], |w, _| {
        let fold = |s: &mut [Rational; 6], values: &[Data], mass: Rational| {
            let [Data::Num(Number::Int(x)), Data::Num(Number::Int(y))] = values else {
                panic!("expected joint values")
            };

            for (sum, v) in s.iter_mut().zip([1, *x, *y, x * x, y * y, x * y]) {
                *sum = sum.checked_add(mass.checked_mul(v.into()).unwrap()).unwrap();
            }

            Ok(())
        };

        let empty = [Rational::from(0); 6];

        assert!(w.fold_finite(&Default::default(), 2, empty, fold).is_err());

        let [total, x, y, xx, yy, xy] = w.fold_finite(&Default::default(), 21, empty, fold).unwrap();

        assert_eq!((total, x, y), (Rational::ONE, Rational::HALF, Rational::HALF));

        let centered = |m: Rational| m.checked_sub(Rational::new(1, 4).unwrap()).unwrap();

        assert_eq!(centered(xx), Rational::new(3, 4).unwrap());
        assert_eq!(centered(yy), Rational::new(3, 8).unwrap());
        assert_eq!(centered(xy), Rational::new(3, 8).unwrap());
    });
}

#[test]
fn higher_order_interpretation_lifts_only_captured_inputs() {
    let source = CALCULUS
        .replace(
            "model Analysis",
            r#"func differentiate(pos f: model(x: real) -> real) -> model(x: Dual) -> Dual
    = f via Differentiation;

model Analysis"#,
        )
        .replace("curve via Differentiation", "differentiate(curve)")
        .replace(
            "    out direct:",
            r#"    def unused = polynomial(exponential);
    def fixed = curve.bind(x = 4.0);
    def lifted = fixed via Differentiation;

    out captured: real = lifted.result.derivative;
    out direct:"#,
        );

    run(
        &source,
        "calculus",
        "Analysis",
        &["captured", "value", "derivative"],
        |w, roots| {
            assert_eq!(numbers(w, roots), [0., 30., 11.]);
        },
    );
}

#[test]
fn binding_is_persistent_and_order_independent() {
    let source = r#"module binding;

model Difference
{
    in z: real;
    in a: real;

    out value: real = z - a;
}

model Analysis
{
    model diff: Difference(z = _, a = _);

    def delta = diff(value);
    def from_ten = delta.bind(z = 10.0);

    out first: real = from_ten.bind(a = 3.0).result;
    out second: real = from_ten.bind(a = 5.0).result;
    out third: real = delta.bind(a = 10.0, z = 5.0).result;
}
"#;

    run(source, "binding", "Analysis", &["first", "second", "third"], |w, roots| {
        assert_eq!(numbers(w, roots), [7., 5., -5.]);
    });
}

#[test]
fn ambiguous_open_inputs_are_not_implicitly_coupled() {
    let source = CALCULUS.replace(
        "    def curve = polynomial(value);",
        r#"    model other: Polynomial(x = _);

    def curve = self(other.value + polynomial.value);"#,
    );

    assert!(workspace(&source).diagnostics(1, &|| false).unwrap().has_errors());
}

#[test]
fn normal_interpretation_refuses_a_random_denominator() {
    let source = MARKET.replace("domestic - foreign", "domestic / foreign");
    let w = workspace(&source);
    let model = w.model("market", "Analysis", &|| false).unwrap().unwrap();
    let m = model.as_ref().as_ref().unwrap();
    let site = w.source(1).unwrap().span(0..0).unwrap();
    let program = ModelProgram::compile(m, &[m.outputs["expected"].0], site).unwrap();

    assert!(program.prepare(&BytecodeBackend { instruction_limit: 10000 }).is_err());
}

#[test]
fn evidence_and_transforms_are_library_values() {
    let source = r#"module verification;

using std.transforms.fourier;
using std.probability;
using std.probability.finite;

func classify(pos status: EvidenceStatus) -> real =
    match status
    {
        case EvidenceStatus.Equivalent { yield 1.0; }
        case EvidenceStatus.Different { yield 2.0; }
        case EvidenceStatus.Consistent { yield 3.0; }
        case EvidenceStatus.Inconclusive { yield 4.0; }
    };

model Results
{
    def x = coin(probability = 0.25);
    def zero: complex = cartesian(0.0, 0.0);
    def one: complex = cartesian(1.0, 0.0);
    def spectrum = fft([zero, one, zero, zero]);

    out phase: real = imag_part(spectrum[1]);
    out exact: real = classify(compare(left = x, right = x));
    out consistent: real =
        classify(compare_interval(lower = -0.02, upper = 0.02, tolerance = 0.03));
    out different: real =
        classify(compare_interval(lower = 0.04, upper = 0.09, tolerance = 0.03));
    out undecided: real =
        classify(compare_interval(lower = 0.02, upper = 0.09, tolerance = 0.03));
    out close: real =
        if approx_equal(left = 1.01, right = 1.0, absolute = 0.0, relative = 0.01)
        then 1.0 else 0.0;
}
"#;

    run(
        source,
        "verification",
        "Results",
        &[
            "phase",
            "exact",
            "consistent",
            "different",
            "undecided",
            "close",
        ],
        |w, roots| {
            assert_eq!(numbers(w, roots), [-1., 1., 3., 2., 4., 1.]);
        },
    );
}

#[test]
fn normal_transform_has_normalization_and_phase() {
    let source = MARKET.replace(
        "    out realized:",
        r#"    out zero: real = real_part(distribution.cf(frequency = 0.0));
    out phase: real = imag_part(distribution.log_cf(frequency = 0.5));
    out realized:"#,
    );

    run(&source, "market", "Analysis", &["zero", "phase"], |w, roots| {
        assert_eq!(numbers(w, roots), [1., 10.]);
        assert!(w.fold_finite(&Default::default(), 1, (), |_, _, _| Ok(())).is_ok());
    });

    run(MARKET, "market", "Analysis", &["realized"], |w, _| {
        assert!(w.fold_finite(&Default::default(), 100, (), |_, _, _| Ok(())).is_err());
    });
}

#[test]
fn match_analytic_moments_against_independently_evaluated_samples() {
    run(MARKET, "market", "Analysis", &["realized"], |w, roots| {
        let first = numbers(w, roots);

        let moments = |worker: &mut millrace::ActivationWorker<'_>| {
            worker
                .fold_samples(&Default::default(), 0..16384, (0., 0.), |(mean, m2), i, row| {
                    let [Data::Num(Number::Real(x))] = row else {
                        panic!()
                    };

                    let delta = x - *mean;

                    *mean += delta / (i + 1) as f64;
                    *m2 += delta * (x - *mean);

                    Ok(())
                })
                .unwrap()
        };

        let (mean, m2) = moments(w);

        assert_eq!(moments(w), (mean, m2));
        assert_eq!(numbers(w, roots), first);

        let variance = m2 / 16383.;

        assert!((mean - 20.).abs() < 6. * (variance / 16384.).sqrt());
        assert!((variance - 4.).abs() < 0.3);
    });
}

#[test]
fn tuple_order_survives_a_function_boundary() {
    let source = MARKET
        .replace(
            "model Analysis",
            r#"func pair(pos selection: model() -> (real, real)) -> (real, real)
    = selection.result;

model Analysis"#,
        )
        .replace(
            "    out realized:",
            r#"    def values = pair(prices(foreign, domestic));

    out reconstructed: real = values[1] - values[0];
    out realized:"#,
        );

    run(&source, "market", "Analysis", &["reconstructed", "realized"], |w, roots| {
        let row = numbers(w, roots);

        assert_eq!(row[0], row[1]);
    });
}

#[test]
fn open_sampler_arguments_reuse_innovations_across_bindings() {
    let source = r#"module paired;

using std.probability.normal;

model Draw
{
    in location: real;

    sample x: real = normal(mean = location, deviation = 2.0) independent;

    out value: real = x;
}

model Analysis
{
    model draw: Draw(location = _);

    def p = draw(value);
    def difference_law = p.bind(location = 2.0) via NormalLaw;

    out shift: real = p.bind(location = 5.0).result - p.bind(location = 2.0).result;
    out expected: real = difference_law.result.mean();
    out variance: real = difference_law.result.var();
}
"#;

    run(source, "paired", "Analysis", &["shift", "expected", "variance"], |w, roots| {
        for i in 0..10 {
            w.set_realisation(Realisation::default(), i);

            let row = numbers(w, roots);

            assert!((row[0] - 3.).abs() < 1e-12);
            assert_eq!(row[1..], [2., 4.]);
        }
    });
}

#[test]
fn suffix_bindings_use_the_enclosing_scope() {
    let source = CALCULUS.replace(
        "    out direct: real = at_four(curve);",
        r#"    out direct: real = polynomial(value).bind(x = z).result;

    def z: real = 4.0;"#,
    );

    run(&source, "calculus", "Analysis", &["direct"], |w, roots| {
        assert_eq!(numbers(w, roots), [30.]);
    });
}

#[test]
fn evidence_status_needs_no_import() {
    let source = r#"module status;

const example: EvidenceStatus = EvidenceStatus.Inconclusive;
"#;

    assert!(!workspace(source).diagnostics(1, &|| false).unwrap().has_errors());
}

#[test]
fn explicit_rules_cannot_erase_a_source_contract() {
    let source = CALCULUS
        .replace("    constant: constant;", "    constant: constant;\n    square: square_dual;")
        .replace(
            "func square(pos x: real) -> real = x * x;",
            r#"func square_dual(pos x: Dual) -> Dual = multiply(left = x, right = x);

func square(pos x: real) -> real
    requires(x >= 0.0)
    = x * x;"#,
        );

    assert!(workspace(&source).diagnostics(1, &|| false).unwrap().has_errors());

    let unchecked = source.replace("    requires(x >= 0.0)\n", "");

    run(&unchecked, "calculus", "Analysis", &["derivative"], |w, roots| {
        assert_eq!(numbers(w, roots), [11.]);
    });
}

#[test]
fn conditional_integer_ranges_use_the_realized_bounds_for_each_branch() {
    let source = r#"module ranges;

using std.probability.uniform;

model Experiment
{
    sample limit: int = uniform_int(low = 1, high = 2) independent;
    sample left: int = uniform_int(low = 1, high = limit) shared same;
    sample right: int = uniform_int(low = 1, high = limit) shared same;

    out result_value: int = if left == right then left else 0;
}
"#;

    run(source, "ranges", "Experiment", &["result_value"], |w, _| {
        let probability = w
            .fold_finite(&Default::default(), 6, Rational::from(0), |acc, row, weight| {
                if row == [Data::Num(Number::Int(1))] {
                    *acc = acc.checked_add(weight).unwrap();
                }

                Ok(())
            })
            .unwrap();

        assert_eq!(probability, Rational::new(3, 4).unwrap());

        use millrace_studies::Atom::Integer;

        let site = workspace(source).source(1).unwrap().span(0..0).unwrap();
        let inputs = Default::default();

        let mut law = std::collections::BTreeMap::from([
            (vec![Integer(1)], probability),
            (vec![Integer(2)], Rational::new(1, 4).unwrap()),
        ]);

        assert!(w.check_finite_law(&inputs, 6, &law, site).unwrap());
        assert!(w.check_finite_law(&inputs, 1, &law, site).is_err());
        law.values_mut().for_each(|mass| *mass = Rational::HALF);
        assert!(!w.check_finite_law(&inputs, 6, &law, site).unwrap());
        law.pop_last();
        assert!(w.check_finite_law(&inputs, 6, &law, site).is_err());
        law.insert(vec![Integer(3)], Rational::HALF);
        assert!(!w.check_finite_law(&inputs, 6, &law, site).unwrap());
    });

    let incompatible = source.replace(
        "right: int = uniform_int(low = 1, high = limit)",
        "right: int = uniform_int(low = 1, high = 2)",
    );

    run(&incompatible, "ranges", "Experiment", &["result_value"], |w, _| {
        let issue = w.fold_finite(&Default::default(), 32, (), |_, _, _| Ok(())).unwrap_err();

        assert_eq!(issue.kind, millrace_diagnostics::IssueKind::Unsupported);
    });
}

#[test]
fn enumeration_visits_only_live_coordinates() {
    let guarded = COINS.replace("first.face + second.face", "if first.face == 1 then second.face else 0");

    run(&guarded, "coins", "Pair", &["independent"], |w, _| {
        let mass = w
            .fold_finite(&Default::default(), 9, Rational::from(0), |acc, row, weight| {
                if row == [Data::Num(Number::Int(1))] {
                    *acc = acc.checked_add(weight).unwrap();
                }

                Ok(())
            })
            .unwrap();

        assert_eq!(mass, Rational::new(1, 16).unwrap());
    });
}

#[test]
fn infer_finite_space_from_a_nested_constructor_call() {
    let source = r#"module exact;

using std.probability.finite;

func agree() -> bool
    = equivalent(left = coin(probability = 0.25), right = coin(probability = 0.25));

func average() -> rational = coin(probability = 0.25).mean();

func success() -> real? = coin(probability = 0.25).log_pmf(value = 1);

func outside() -> real? = coin(probability = 0.25).log_pmf(value = 2);
"#;

    let w = workspace(source);

    assert_eq!(w.evaluate("exact", "agree").unwrap().to_string(), "true");

    assert_eq!(
        w.evaluate("exact", "average").unwrap(),
        Data::Num(Number::Ratio(Rational::new(1, 4).unwrap()))
    );

    assert_eq!(w.evaluate("exact", "outside").unwrap(), Data::Absent);
    assert_eq!(w.evaluate("exact", "success").unwrap().to_string(), 0.25_f64.ln().to_string());
}

#[test]
fn probability_methods_resolve_by_receiver_with_multiple_imports() {
    let source = MARKET
        .replace(
            "using std.probability.normal;",
            "using std.probability.normal;\nusing std.probability.finite;",
        )
        .replace(
            "    out realized:",
            r#"    def trial = coin(probability = 0.25);

    out success: real = to_real(trial.mean());
    out density: real = distribution.pdf(value = distribution.mean());
    out cumulative: real = distribution.cdf(value = 20.0);
    out covariance: real = distribution.covar(other = distribution);
    out correlation: real = distribution.corr(other = distribution);
    out transform: real = distribution.laplace_transform(argument = 0.5);

    out realized:"#,
        );

    run(
        &source,
        "market",
        "Analysis",
        &[
            "success",
            "expected",
            "density",
            "cumulative",
            "covariance",
            "correlation",
            "transform",
        ],
        |w, roots| {
            let row = numbers(w, roots);
            let density = 0.5 / (2.0 * std::f64::consts::PI).sqrt();

            assert_eq!(row[..2], [0.25, 20.0]);
            assert!((row[2] - density).abs() < 1e-14);
            assert_eq!(row[3..6], [0.5, 4.0, 1.0]);
            assert!((row[6] - (-9.5_f64).exp()).abs() < 1e-16);
        },
    );
}
