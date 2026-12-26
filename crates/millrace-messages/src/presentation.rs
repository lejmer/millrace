//! Short locale-dependent labels. Machine identifiers never pass through Fluent.
use super::catalogue::{Locale, Message};

macro_rules! labels {
    ($($label:ident => $key:ident),* $(,)?) => {
        #[derive(Clone, Copy)]
        pub enum Label { $($label,)* }

        impl Locale {
            pub fn label(self, label:Label)->String{
                self.text(match label {$(Label::$label => Message::$key,)*})
            }
        }
    }
}

labels! {
    Report => UiReport,
    Errors => UiErrors,
    Notes => UiNotes,
    Experiment => UiExperiment,
    Hypothesis => UiHypothesis,
    Query => UiQuery,
    Scenario => UiScenario,
    Model => UiModel,
    Given => UiGiven,
    Expect => UiExpect,
    Target => UiTarget,
    Derive => UiDerive,
    Inputs => UiInputs,
    Conditions => UiConditions,
    Premises => UiPremises,
    Intervention => UiIntervention,
    Results => UiResults,
    Baseline => UiBaseline,
    Treatment => UiTreatment,
    Change => UiChange,
    Value => UiValue,
    Output => UiOutput,
    Case => UiCase,
    Cases => UiCases,
    Excluded => UiExcluded,
    Counterexample => UiCounterexample,
    Refuted => UiRefuted,
    Entailed => UiEntailed,
    Open => UiOpen,
    Empty => UiEmpty,
    Solution => UiSolution,
    Conditional => UiConditional,
    Supports => UiSupports,
    Partial => UiPartial,
    Remove => UiRemove,
    If => UiIf,
    Then => UiThen,
    And => UiAnd,
    Or => UiOr,
    Guard => UiGuard,
    Steps => UiSteps,
    Compiling => UiCompiling,
    Binding => UiBinding,
    Preparing => UiPreparing,
    Running => UiRunning,
    Deriving => UiDeriving,
    Searching => UiSearching,
    Saving => UiSaving,
    Restoring => UiRestoring,
    Finished => UiFinished,
    Failed => UiFailed,
    Branches => UiBranches,
    Warnings => UiWarnings,
    Lot => UiLot,
    Lots => UiLots,
    Share => UiShare,
    Shares => UiShares,
    SinglePerLot => UiSinglePerLot,
    PerLot => UiPerlot,
    Evaluated => UiEvaluated,
    Sampled => UiSampled,
    When => UiWhen,
    Storage => UiStorage,
    Saved => UiSaved,
    More => UiMore,
}
