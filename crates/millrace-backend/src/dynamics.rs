//! One kernel per activation group. Ports are pre-authorised values only.
use millrace_diagnostics::dynamics::Fault;
use millrace_symbols::dynamics::Value;

pub trait Kernels {
    fn revision(&self) -> [u8; 32];

    fn evaluate(&mut self, entry: u32, inputs: &[Option<Value>], results: &mut Vec<Value>) -> Result<(), Fault>;

    fn validate_post(&mut self, entry: u32, inputs: &[Option<Value>]) -> Result<(), Fault>;
}

impl Kernels for () {
    fn revision(&self) -> [u8; 32] {
        [0; 32]
    }

    fn evaluate(&mut self, _: u32, _: &[Option<Value>], _: &mut Vec<Value>) -> Result<(), Fault> {
        Err(Fault::Kernel)
    }

    fn validate_post(&mut self, _: u32, _: &[Option<Value>]) -> Result<(), Fault> {
        Err(Fault::Kernel)
    }
}
