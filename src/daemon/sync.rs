//! Locking that survives a panic on another thread.

use std::sync::{Mutex, MutexGuard};

/// Locks `mutex`, carrying on with whatever it holds if a thread panicked while holding it.
///
/// Everything this crate keeps behind a mutex (open channels, the current client, the trust
/// table) stays valid between statements, so one failed thread must not take every other
/// device's stream down with it, which a plain `.lock().unwrap()` would.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn lock_still_works_after_a_holder_panicked() {
        let shared = Arc::new(Mutex::new(1));
        let clone = shared.clone();
        let _ = std::thread::spawn(move || {
            let _guard = clone.lock().unwrap();
            panic!("poison the mutex");
        })
        .join();
        assert!(shared.is_poisoned());
        *lock(&shared) += 1;
        assert_eq!(*lock(&shared), 2);
    }
}
