//! Public Rust API for authoring, compiling, running and inspecting economic models.
//!
//! Validation covers only the requested outputs and their dependencies.
//!
//! ```
//! use millrace::{
//!     CompileError, ExecutionPlan, ExpressionId, ExpressionIr, ModelBuilder, ModelIr, RootId,
//!     ValidatedModelSelection, lower_to_execution_plan, validate_outputs,
//! };
//!
//! let mut builder = ModelBuilder::new();
//! let ready = RootId(1);
//! let pending = RootId(2);
//! builder.define_expression(ExpressionId(10), ExpressionIr::One)?;
//! builder.declare_output(ready, ExpressionId(10))?;
//! builder.declare_output(pending, ExpressionId(20))?;
//!
//! let model: ModelIr = builder.into_ir();
//! let selection: ValidatedModelSelection<'_> = validate_outputs(&model, &[ready])?;
//! let plan: ExecutionPlan = lower_to_execution_plan(&selection);
//! assert_eq!(plan.outputs()[0].root, ready);
//! assert!(matches!(
//!     validate_outputs(&model, &[ready, pending]),
//!     Err(CompileError::UnknownExpression { root: RootId(2), expression: ExpressionId(20) })
//! ));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub use millrace_execution_ir::kernel_math::{Kernel, Problem};
pub use millrace_native as native;
pub use millrace_optimizer::kernel_math::{specialize, specialize_record};
pub use millrace_runtime::{parallel, partitions};
pub use millrace_vm::kernel_math::{Evaluator, Repeated};

mod research;

pub use millrace_accounting::{
    LoanPosition, OpeningBalances, OpeningError, PostingError, SettlementOutcome, SettlementStatus,
};
pub use millrace_assumption_ir::{
    AssumptionCatalogue, AssumptionCategory, AssumptionContentIr, AssumptionIr, Comparison, ConstraintIr,
    ConstraintRole, ConstraintUseIr, ConstraintUses, DuplicateAssumption, DuplicateConstraintUse, PredicateIr,
};
pub use millrace_backend::{Backend, Column, Destination, EvalError, PrepareError, ScratchLayout, Selection, Target};
pub use millrace_compilation::{
    compile_output, compile_outputs, compile_schedule, compile_settlement, lower_to_execution_plan,
    lower_to_schedule_plan, lower_to_settlement_plan, validate_outputs, validate_schedule, validate_settlement,
};
pub use millrace_core::{
    AccountId, AssumptionId, ClaimId, ColumnId, DeliveryId, ExpressionId, InboxId, InputId, InstanceId, InstrumentId,
    OccurrenceId, OperationId, RootId,
};
pub use millrace_diagnostics::{
    BindingError, CompileError, ConstraintError, Diagnostic, DiagnosticCode, DiagnosticOutcome, DiagnosticSite,
    InputSite, LedgerError, ObservationError, PremiseError, ScheduleError, SemanticError, SourceFile, SourceMap,
    SourceRevision, SourceSpan,
};
pub use millrace_execution_ir::{
    AccountPlan, AccountSlot, AdvanceGuardPlan, AdvancePlan, AdvanceSlot, CheckPlan, ClaimPlan, ClaimSlot,
    DeliveryPlan, DeliverySlot, ExecutionPlan, InstanceValidationError, MoneyReadPlan, NoticePlan, NoticeSlot,
    PlanInput, PlanInputSlot, PlanOperand, PlanOperation, PlanOutput, PlanStep, PlanStepId, ReadPlan, ReaderSlot,
    RequestPlan, RequirementCondition, RequirementPlan, SchedulePlan, SettlementPlan, SettlementTables,
};
pub use millrace_experiments::{
    ExperimentDesign, ExperimentError, ExperimentWarning, PairError, PairedRun, Trial, ValidatedExperiment,
    validate_experiment,
};
pub use millrace_expression_ir::{BinaryOperator, ExpressionIr, OperandIr};
pub use millrace_hypotheses::{
    CandidateSet, DecisionCase, MinimalSearch, Observation, PremiseStatus, PremiseTerm, PremiseTest, Region,
    SearchBudget, SearchError, SubsetOutcome, SupportAnalysis, SupportBranch, analyze_supports,
};
pub use millrace_model::{
    DuplicateEventDeclaration, DuplicateExpression, DuplicateInput, DuplicateLedger, DuplicateRoot, ModelBuilder,
};
pub use millrace_model_ir::{
    AccountIr, AdvanceGuardIr, AdvanceIr, CheckIr, ClaimIr, DeliveryIr, InboxIr, InputIr, LedgerIr, ModelIr, NoticeIr,
    OccurrenceIr, ScheduleIr,
};
pub use millrace_numerics::{ArithmeticError, Rational};
pub use millrace_protocol::{
    Audience, ComparisonError, ComparisonScratch, Decision, DecisionComparison, InputRead, Observable, OutputColumn,
    OutputValue, PremiseValue, ProjectionError, RESEARCH_VERSION, RESULT_VERSION, RealisedOperation, ReplayError,
    ResearchEnvelope, ResearchScope, ResearchSession, ResultProjection, StepValue, project_results,
};
pub use millrace_runtime::{
    ActivationError, BranchPoint, CheckedSettlement, Checkpoint, CheckpointError, CheckpointManifest, CommitDifference,
    CommittedBatch, Difference, EventBatch, EventQueue, InboxDifference, NumericalBinding, PaymentDecision,
    PreparedModel, RecipientView, RecordedAttempt, ReplayContext, ReplayRevision, ReplayRun, RunError,
    SettlementAttempt, SettlementBatch, SettlementInbox, SettlementRun, Simulation, StagedBatch, TraceCommit,
    TraceCursor,
};
pub use millrace_storage::{ColumnData, Population, PopulationError};
pub use millrace_symbolic_analysis::{
    AffineBound, DerivationRule, DerivationStep, DomainError, OpenReason, OpenThreshold, Relation, ThresholdDerivation,
    ThresholdDomain, ThresholdError, ThresholdQuery, check_definedness, derive_threshold,
};
pub use millrace_symbols::{
    AssumptionRef, BindingSource, Currency, EventPayload, EventType, InboxPolicy, InputAccess, InputBinding,
    InputDomainError, LogicalInstant, NumberDomain, ObservationSource, QuantityType, ScalarValue, Unit, ValueType,
};
pub use millrace_type_checker::{
    Applicability, RequirementResolution, ResolvedCheck, ResolvedConstraint, ResolvedInput, ResolvedRead,
    ResolvedRequest, ResolvedRequirement, TypedConstraintSelection, ValidatedModelSelection, ValidatedSchedule,
    ValidatedSettlement, analyze_constraints,
};
pub use millrace_value_analysis::{ValueFact, ValueFactTable, analyze_values};
pub use research::{ResearchAttempt, activate_research, capture_observation, capture_open, compile_research};

pub use millrace_vm::BytecodeBackend;

pub use millrace_compilation::procedure::{ProcedurePlan, compile_routines};
pub use millrace_expression_ir::routine::{Collection, Data, Routines};
pub use millrace_model_ir::BoundModel;
pub use millrace_runtime::Cell;
pub use millrace_studies::{
    ActivationWorker, ModelProgram, PreparedActivation, calibration, default_inputs, estimation, forecast, hybrid,
    observations, study, value_from_cell,
};
pub use millrace_vm::procedure::{Cause as ProcedureCause, Failure as ProcedureFailure, Limits, Machine};

pub mod optimization;

pub mod dynamics;

pub mod market;

pub mod network;

pub mod inference;

pub use millrace_experiments::{comparison, empirical, estimators, pricing, results, series};
pub use millrace_numerics::statistics;
