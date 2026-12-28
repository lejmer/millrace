//! Physical codes are separate from enum identity and internal ordinals.
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Encoding {
    Text(BTreeMap<Arc<str>, u32>),
    Integer(BTreeMap<i64, u32>),
}
