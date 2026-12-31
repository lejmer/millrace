//! One kernel per activation group. Ports are pre-authorised values only.
use millrace_diagnostics::dynamics::Fault;
use millrace_symbols::dynamics::Value;

/// A demand can only select a pre-authorised port. The runtime supplies
/// its value from the frozen snapshot, including any access fault.
#[derive(Clone, Copy)]
pub struct Ports<'a> {
    pub count: usize,
    /// The kernel supplies checked bounds. Only the runtime can address innovations.
    pub draw: &'a dyn Fn(u64, bool, millrace_symbols::clocks::Primitive) -> Result<Value, Fault>,
    pub read: &'a dyn Fn(usize) -> Result<Value, Fault>,
}

pub trait Kernels {
    /// External configuration and initial provider state, independent
    /// of the compiled revision and of resettable evaluation scratch.
    fn configuration(&self) -> [u8; 32];

    fn revision(&self) -> [u8; 32];

    fn evaluate(&mut self, entry: usize, inputs: Ports<'_>, results: &mut Vec<Option<Value>>) -> Result<(), Fault>;

    fn validate_post(&mut self, entry: usize, inputs: Ports<'_>) -> Result<(), Fault>;
}

impl Kernels for () {
    fn configuration(&self) -> [u8; 32] {
        [0; 32]
    }

    fn revision(&self) -> [u8; 32] {
        [0; 32]
    }

    fn evaluate(&mut self, _: usize, _: Ports<'_>, _: &mut Vec<Option<Value>>) -> Result<(), Fault> {
        Err(Fault::Kernel)
    }

    fn validate_post(&mut self, _: usize, _: Ports<'_>) -> Result<(), Fault> {
        Err(Fault::Kernel)
    }
}
