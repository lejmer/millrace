/// Read-only observation. Only the request owner can cancel work.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cancelled;

pub trait Cancellation: Send + Sync {
    fn cancelled(&self) -> bool;

    fn check(&self) -> Result<(), Cancelled> {
        if self.cancelled() {
            Err(Cancelled)
        } else {
            Ok(())
        }
    }
}

impl<F: Fn() -> bool + Sync + Send> Cancellation for F {
    fn cancelled(&self) -> bool {
        self()
    }
}
