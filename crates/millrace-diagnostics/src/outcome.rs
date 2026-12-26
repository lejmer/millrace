/// A diagnostic class determines its consequence, independent of presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticOutcome {
    CompileTimeError,
    RuntimeError,
    Warning,
    OpenObligation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub enum DiagnosticCode {
    InvalidSelection,
    InvalidExperiment,
    InvalidPremise,
    InvalidConstraint,
    UnprovenRequirement,
    RequirementViolated,
    UndefinedRequirement,
    ConflictingRequirements,
    RuntimeRequirementViolated,
    InvalidBatch,
    InvalidInput,
    ArithmeticFailure,
    NoDependencyPath,
    CancelledDependency,
    OpenThreshold,
    OpenSupportSearch,
    InvalidSupportCursor,
}

impl DiagnosticCode {
    /// Stable external spelling. Enum order is not a wire format.
    pub const fn id(self) -> &'static str {
        match self {
            Self::InvalidExperiment => "MR-C008",
            Self::InvalidSelection => "MR-C001",
            Self::InvalidPremise => "MR-C002",
            Self::InvalidConstraint => "MR-C003",
            Self::UnprovenRequirement => "MR-C004",
            Self::RequirementViolated => "MR-C005",
            Self::ConflictingRequirements => "MR-C007",
            Self::UndefinedRequirement => "MR-C006",
            Self::RuntimeRequirementViolated => "MR-R004",
            Self::InvalidBatch => "MR-R001",
            Self::InvalidInput => "MR-R002",
            Self::ArithmeticFailure => "MR-R003",
            Self::NoDependencyPath => "MR-W001",
            Self::CancelledDependency => "MR-W002",
            Self::OpenThreshold => "MR-O001",
            Self::OpenSupportSearch => "MR-O002",
            Self::InvalidSupportCursor => "MR-C009",
        }
    }

    pub const fn outcome(self) -> DiagnosticOutcome {
        match self {
            Self::InvalidSelection
            | Self::InvalidExperiment
            | Self::InvalidPremise
            | Self::InvalidConstraint
            | Self::ConflictingRequirements
            | Self::UndefinedRequirement
            | Self::RequirementViolated
            | Self::UnprovenRequirement => DiagnosticOutcome::CompileTimeError,
            Self::InvalidBatch | Self::RuntimeRequirementViolated | Self::InvalidInput | Self::ArithmeticFailure => {
                DiagnosticOutcome::RuntimeError
            }
            Self::NoDependencyPath | Self::CancelledDependency => DiagnosticOutcome::Warning,
            Self::OpenThreshold | Self::OpenSupportSearch => DiagnosticOutcome::OpenObligation,
            Self::InvalidSupportCursor => DiagnosticOutcome::CompileTimeError,
        }
    }
}

/// Passes keep their own structured evidence. Classification requires no formatting.
pub trait Diagnostic {
    fn code(&self) -> DiagnosticCode;

    /// Primary occurrence and an optional related declaration or use.
    fn sites(&self) -> [Option<crate::DiagnosticSite>; 2] {
        [None, None]
    }

    fn outcome(&self) -> DiagnosticOutcome {
        self.code().outcome()
    }
}
