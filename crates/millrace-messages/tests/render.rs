use millrace_core::{AssumptionId, DeliveryId, InboxId, RootId};
use millrace_diagnostics::{
    CompileError, ConstraintError, DiagnosticBag, Issue, IssueKind, LedgerError, PremiseError, ScheduleError,
    SourceFile, SourceRevision, SourceSpan,
};
use millrace_messages::{Locale, render, render_compile, render_ledger};
use millrace_symbols::AssumptionRef;

fn span(file: u64) -> SourceSpan {
    SourceFile {
        revision: SourceRevision { file, revision: 1 },
        text: "abc",
    }
    .span(0..1)
    .unwrap()
}

#[test]
fn one_report_retains_the_original_evidence_across_modules_and_languages() {
    let error = CompileError::Constraint {
        root: RootId(42),
        reference: AssumptionRef { id: AssumptionId(17), revision: 3 },
        reason: ConstraintError::Premise(PremiseError::Stale { available: 9 }),
    };

    let original = Issue::compile(span(0), error).with_related(span(1));
    let report = original.clone().at_use(span(2));

    assert_eq!(report.span, span(2));
    assert_eq!(&*report.related, &[span(0), span(1)]);
    assert_eq!(report.detail(), original.detail());
    assert_eq!(report.kind.code(), "MR-C002");

    let english = render(&report, Locale::select("xx"));
    let swedish = render(&report, Locale::select("SV-se"));

    assert_eq!(english, render(&original, Locale::default()));
    assert!(english.contains("The catalogue contains revision"));
    assert!(swedish.contains("Katalogen innehåller revision"));
    assert!(!swedish.contains("Output"));
    assert!(swedish.contains(&render_compile(&error, Locale::select("sv"))));

    for value in ["42", "17", "3", "9"] {
        assert!(english.contains(value) && swedish.contains(value));
    }
}

#[test]
fn bag_union_shares_reports_and_keeps_distinct_evidence_and_occurrences() {
    let first = Issue::rank_loss(span(0), (3, 3), 1);
    let second = Issue::rank_loss(span(0), (3, 3), 2);
    let mut another_use = first.clone();

    another_use.occurrence = 1;

    let bag: DiagnosticBag = [first, second, another_use].into_iter().collect();
    let union = DiagnosticBag::merge([&bag, &bag]);

    assert_eq!(union.iter().len(), 3);

    for (before, after) in bag.iter().zip(union.iter()) {
        assert!(std::ptr::eq(before, after));
    }

    assert!(render(union.iter().next().unwrap(), Locale::select("sv")).contains("rang"));
}

#[test]
fn source_text_is_literal_data() {
    let text = "{ $detail } ÅÄÖ";
    let report = Issue::source(span(0), IssueKind::Unknown, text);

    assert!(render(&report, Locale::select("sv")).contains(text));
}

#[test]
fn nested_schedule_failures_use_the_callers_locale() {
    let error = LedgerError::Schedule(ScheduleError::UnknownInbox { delivery: DeliveryId(14), inbox: InboxId(71) });

    let message = render_ledger(&error, Locale::select("sv_SE.UTF-8"));

    assert!(message.contains("okänd inkorg"));
    assert!(message.contains("14") && message.contains("71"));
}
