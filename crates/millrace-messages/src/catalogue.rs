use millrace_diagnostics::{DiagnosticCode, Issue, IssueKind};
#[derive(Clone, Copy, Default)]
pub enum Locale {
    #[default]
    English,
    Swedish,
}
impl Locale {
    pub fn select(tag: &str) -> Self {
        if tag
            .split('-')
            .next()
            .is_some_and(|x| x.eq_ignore_ascii_case("sv"))
        {
            Self::Swedish
        } else {
            Self::English
        }
    }
}
pub fn render(issue: &Issue, locale: Locale) -> String {
    use millrace_diagnostics::ExpectedSyntax as Syntax;
    let (en, sv) = match issue.kind {
        IssueKind::ExpectedSyntax(syntax) => match syntax {
            Syntax::Declaration => ("Expected a declaration", "Förväntade en deklaration"),
            Syntax::DurationUnit => ("Expected a duration unit", "Förväntade en tidsenhet"),
            Syntax::Effect => ("Expected an effect", "Förväntade en effekt"),
            Syntax::Expression => ("Expected an expression", "Förväntade ett uttryck"),
            Syntax::Assignment => ("Expected an assignment", "Förväntade en tilldelning"),
            Syntax::Obligation => ("Expected an obligation", "Förväntade ett villkor"),
            Syntax::Field => ("Expected a field", "Förväntade ett fält"),
            Syntax::MetadataLiteral => (
                "Expected a metadata literal",
                "Förväntade ett metadatavärde",
            ),
        },
        IssueKind::InvalidToken => ("Invalid token", "Ogiltig symbol"),
        IssueKind::Expected => ("Expected", "Förväntade"),
        IssueKind::Unexpected => ("Unexpected input", "Oväntad indata"),
        IssueKind::DepthLimit => ("Nesting limit exceeded", "För många nästlade uttryck"),
        IssueKind::Duplicate => ("Duplicate declaration", "Dubbel deklaration"),
        IssueKind::Unknown => ("Unresolved name", "Okänt namn"),
        IssueKind::Cycle => ("Cyclic dependency", "Cykliskt beroende"),
        IssueKind::TypeMismatch => ("Incompatible types", "Oförenliga typer"),
        IssueKind::Missing => ("Missing value", "Värde saknas"),
        IssueKind::Unsupported => ("Unsupported operation", "Åtgärden stöds inte"),
        IssueKind::Domain => ("Outside the allowed domain", "Utanför tillåtet intervall"),
        IssueKind::Contract => ("Contract violation", "Kontraktsbrott"),
        IssueKind::Ambiguous => ("Ambiguous name", "Tvetydigt namn"),
        IssueKind::Inaccessible => ("Access denied", "Åtkomst nekad"),
        IssueKind::InvalidCall => ("Invalid call", "Ogiltigt anrop"),
        IssueKind::ResourceLimit => ("Resource limit exceeded", "Resursgräns överskriden"),
        IssueKind::RankLoss => ("Rank deficient matrix", "Rangdefekt matris"),
        IssueKind::Solver => (
            "Solver could not certify a result",
            "Lösaren kunde inte verifiera ett resultat",
        ),
        IssueKind::Existing(c) => existing(c),
    };
    let msg = match locale {
        Locale::English => en,
        Locale::Swedish => sv,
    };
    if issue.detail.is_empty() {
        msg.to_owned()
    } else {
        format!("{msg} · {}", issue.detail)
    }
}
fn existing(c: DiagnosticCode) -> (&'static str, &'static str) {
    match c {
        DiagnosticCode::InvalidSelection => ("Invalid selection", "Ogiltigt urval"),
        DiagnosticCode::InvalidExperiment => ("Invalid experiment", "Ogiltigt experiment"),
        DiagnosticCode::InvalidPremise => ("Invalid premise", "Ogiltig premiss"),
        DiagnosticCode::InvalidConstraint => ("Invalid constraint", "Ogiltigt villkor"),
        DiagnosticCode::UnprovenRequirement => ("Missing static proof", "Statiskt bevis saknas"),
        DiagnosticCode::RequirementViolated | DiagnosticCode::RuntimeRequirementViolated => {
            ("Requirement violated", "Kravet är inte uppfyllt")
        }
        DiagnosticCode::UndefinedRequirement => ("Undefined requirement", "Odefinierat krav"),
        DiagnosticCode::ConflictingRequirements => ("Conflicting requirements", "Motstridiga krav"),
        DiagnosticCode::InvalidBatch => ("Invalid batch", "Ogiltig sats"),
        DiagnosticCode::InvalidInput => ("Invalid input", "Ogiltig indata"),
        DiagnosticCode::ArithmeticFailure => ("Arithmetic failure", "Aritmetiskt fel"),
        DiagnosticCode::NoDependencyPath => ("No dependency path", "Beroende saknas"),
        DiagnosticCode::CancelledDependency => {
            ("Dependency cancels", "Beroendet tar ut sig självt")
        }
        DiagnosticCode::OpenThreshold => ("Unresolved threshold", "Olöst tröskelvärde"),
    }
}
#[cfg(test)]
mod tests {
    use super::{Locale, render};
    use millrace_diagnostics::{DiagnosticBag, Issue, IssueKind, SourceFile, SourceRevision};
    #[test]
    fn locale_and_occurrence() {
        let file = SourceFile {
            revision: SourceRevision {
                file: 0,
                revision: 0,
            },
            text: "abc",
        };
        let a = Issue::new(file.span(0..1).unwrap(), IssueKind::Expected, ";");
        let mut b = a.clone();
        b.occurrence = 1;
        let bag: DiagnosticBag = [a.clone(), b].into_iter().collect();
        let union = DiagnosticBag::merge([&bag, &bag]);
        assert_eq!(union.iter().len(), 2);
        assert!(std::ptr::eq(
            bag.iter().next().unwrap(),
            union.iter().next().unwrap()
        ));
        assert_eq!(
            render(&a, Locale::select("xx")),
            render(&a, Locale::English)
        );
        assert_ne!(
            render(&a, Locale::select("sv-SE")),
            render(&a, Locale::English)
        );
    }
}
