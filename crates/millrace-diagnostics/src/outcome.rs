/// A diagnostic class determines its consequence, independent of presentation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticOutcome {
    CompileTimeError,
    RuntimeError,
    Warning,
    OpenObligation,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
    OpenThreshold,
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
            Self::OpenThreshold => "MR-O001",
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
            Self::InvalidBatch
            | Self::RuntimeRequirementViolated
            | Self::InvalidInput
            | Self::ArithmeticFailure => DiagnosticOutcome::RuntimeError,
            Self::NoDependencyPath => DiagnosticOutcome::Warning,
            Self::OpenThreshold => DiagnosticOutcome::OpenObligation,
        }
    }
}

/// Passes keep their own structured evidence. Classification requires no formatting.
pub trait Diagnostic {
    fn code(&self) -> DiagnosticCode;
    fn outcome(&self) -> DiagnosticOutcome {
        self.code().outcome()
    }
}
