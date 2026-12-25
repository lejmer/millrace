use millrace_base::{Cancellation, Cancelled};
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Duration;

#[derive(Default, Clone)]
pub struct CancellationToken(Arc<AtomicBool>);
impl CancellationToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release)
    }
}
impl Cancellation for CancellationToken {
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
/// A cell belongs to one immutable set of dependencies. Child revisions
/// reuse the cell only for unchanged keys. A cancelled computation can retry.
pub struct Query<T> {
    state: Mutex<State<T>>,
    ready: Condvar,
    interests: AtomicUsize,
}
enum State<T> {
    Vacant,
    Running,
    Ready(Arc<T>),
}
impl<T> Default for Query<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new(State::Vacant),
            ready: Condvar::new(),
            interests: AtomicUsize::new(0),
        }
    }
}
struct Interest<'a>(&'a AtomicUsize);
impl Drop for Interest<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
struct Producer<'a, T>(&'a Query<T>);
impl<T> Drop for Producer<'_, T> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        if matches!(*state, State::Running) {
            *state = State::Vacant;
        }
        self.0.ready.notify_all();
    }
}
impl<T: Send + Sync> Query<T> {
    pub fn cached(&self) -> Option<Arc<T>> {
        if let State::Ready(v) = &*self.state.lock().unwrap() {
            Some(v.clone())
        } else {
            None
        }
    }
    pub fn get(
        &self,
        token: &dyn Cancellation,
        build: impl FnOnce(&dyn Cancellation) -> Result<T, Cancelled>,
    ) -> Result<Arc<T>, Cancelled> {
        token.check()?;
        self.interests.fetch_add(1, Ordering::AcqRel);
        let _interest = Interest(&self.interests);
        let mut state = self.state.lock().unwrap();
        loop {
            token.check()?;
            match &*state {
                State::Ready(v) => return Ok(v.clone()),
                State::Running => {
                    state = self
                        .ready
                        .wait_timeout(state, Duration::from_millis(5))
                        .unwrap()
                        .0
                }
                State::Vacant => break,
            }
        }
        *state = State::Running;
        drop(state);
        let _producer = Producer(self);
        let stop = || token.cancelled() && self.interests.load(Ordering::Acquire) == 1;
        let v = Arc::new(build(&stop)?);
        stop.check()?;
        *self.state.lock().unwrap() = State::Ready(v.clone());
        token.check()?;
        Ok(v)
    }
}
#[cfg(test)]
mod tests {
    use super::{CancellationToken, Ordering, Query};
    #[test]
    fn cancellation_retries() {
        let q = Query::default();
        let token = CancellationToken::default();
        assert!(
            q.get(&token, |_| {
                token.cancel();
                Ok(42)
            })
            .is_err()
        );
        assert_eq!(*q.get(&|| false, |_| Ok(12)).unwrap(), 12);
    }
    #[test]
    fn shared_wait() {
        let cell = Query::default();
        let token = CancellationToken::default();
        std::thread::scope(|s| {
            let owner = s.spawn(|| {
                cell.get(&token, |stop| {
                    while cell.interests.load(Ordering::Acquire) < 2 {
                        std::thread::yield_now()
                    }
                    token.cancel();
                    stop.check()?;
                    Ok(42)
                })
            });
            while cell.interests.load(Ordering::Acquire) == 0 {
                std::thread::yield_now()
            }
            while !matches!(*cell.state.lock().unwrap(), super::State::Running) {
                std::thread::yield_now()
            }
            assert_eq!(*cell.get(&|| false, |_| unreachable!()).unwrap(), 42);
            assert!(owner.join().unwrap().is_err());
        });
    }
}
