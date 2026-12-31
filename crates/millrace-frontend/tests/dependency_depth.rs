use millrace_frontend::Workspace;
use millrace_source::{SourceRevision, SourceSnapshot};
use std::fmt::Write;

fn check(body: &str) -> bool {
    let source = format!("module probe;\n\n{body}");
    let snapshot = SourceSnapshot::new(SourceRevision { file: 1, revision: 0 }, "probe.mr", source).unwrap();
    let w = Workspace::standard().update(snapshot).unwrap();

    !w.diagnostics(1, &|| false).unwrap().has_errors()
}

#[test]
fn renaming_private_members_preserves_validity() {
    for descending in [false, true] {
        let name = |i| {
            if descending {
                512 - i
            } else {
                i
            }
        };

        let mut model = String::from("model Test\n{\n    in x: int;\n");

        writeln!(model, "    def y{:04} = x;", name(0)).unwrap();

        for i in 1..=512 {
            writeln!(model, "    def y{:04} = y{:04} + 1;", name(i), name(i - 1)).unwrap();
        }

        writeln!(model, "    out answer: int = y{:04};\n}}", name(512)).unwrap();
        assert!(check(&model));
    }
}

#[test]
fn quantity_resolution_is_independent_of_cached_intermediates() {
    let mut types = String::from("qty T0 = int;\n");

    for i in 1..=160 {
        writeln!(types, "qty T{i} = T{};", i - 1).unwrap();
    }

    for extra in ["", "    in aux: T80;\n"] {
        let program = format!("{types}\nmodel Test\n{{\n{extra}    in x: T160;\n    out answer: int = x;\n}}");

        assert!(check(&program));
        assert!(!check(&program.replace("T0 = int", "T0 = T160")));
    }
}

#[test]
fn composition_follows_the_active_path() {
    let mut program = String::new();

    for i in 0..96 {
        writeln!(program, "model Part{i}\n{{\n    in x: int;\n    model child: Part{}(x = x);\n    out answer: int = child.answer;\n}}\n", i + 1).unwrap();
    }

    program.push_str("model Part96\n{\n    in x: int;\n    out answer: int = x;\n}\n");
    assert!(check(&program));
    assert!(!check(&program.replace("child: Part96", "child: Part0")));
}
