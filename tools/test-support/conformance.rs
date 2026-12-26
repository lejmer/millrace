//! Written control modules shared by the frontend and CLI tests.

pub const DOCUMENT: &str = include_str!("../../docs/language/conformance.md");

pub fn controls(document: &str) -> impl Iterator<Item = (&str, &str)> {
    document.split("```mr").skip(1).map(|block| {
        let (_, body) = block.split_once('\n').expect("expected a newline after the mr fence");

        let (program, _) = body.split_once("```").expect("unclosed mr fence in conformance.md");

        let name = program
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("module controls."))
            .and_then(|name| name.strip_suffix(';'))
            .expect("expected a controls module in conformance.md");

        (name, program)
    })
}
