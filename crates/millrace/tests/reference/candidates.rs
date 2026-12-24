use super::{fund, research, threshold};
use millrace::{
    AssumptionCategory, AssumptionContentIr, AssumptionId, AssumptionIr, AssumptionRef,
    ConstraintIr, ConstraintRole, ConstraintUseIr, ModelBuilder, OperandIr, PredicateIr,
};
pub fn expanded(k: u64) -> ModelBuilder {
    let mut model = research::build().unwrap();
    for i in 4..k {
        let reference = AssumptionRef {
            id: AssumptionId(400 + i),
            revision: 1,
        };
        model
            .declare_assumption(AssumptionIr {
                reference,
                name: "also open".into(),
                category: AssumptionCategory::Scenario,
                statement: "open".into(),
                rationale: "measure independent candidate IDs".into(),
                scope: "decision".into(),
                origin: file!().into(),
                content: AssumptionContentIr::Constraint(ConstraintIr {
                    guard: None,
                    predicate: PredicateIr::Holds(OperandIr::Input(fund::OPEN)),
                }),
            })
            .unwrap();
        model
            .attach_constraint(ConstraintUseIr {
                root: threshold::query().root,
                reference,
                role: ConstraintRole::Candidate,
            })
            .unwrap();
    }
    model
}
