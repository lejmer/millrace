//! Declarative economic composition. One optional publication binding per role.
use millrace_expression_ir::network::{Binding, Response};
use millrace_symbols::network::{Definition, Link, Role, Subsystem};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkIr {
    pub subsystems: Vec<Subsystem>,
    pub definitions: Vec<Definition>,
    pub roles: Vec<Role>,
    pub bindings: Vec<Option<Binding>>,
    pub links: Vec<Link>,
    pub responses: Vec<Response>,
}
