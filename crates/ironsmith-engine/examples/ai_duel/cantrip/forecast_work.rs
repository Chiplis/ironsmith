//! Opt-in limit for discarded simulations only. The normal game and v115 actor
//! never enter this scope. Count every staged mana activation across nested
//! payment queries, including activations that turn out to be invalid.
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Meter {
    remaining: usize,
    exceeded: bool,
}

thread_local! {
    static ACTIVE: Cell<Option<Meter>> = const { Cell::new(None) };
}

struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        ACTIVE.set(None);
    }
}

/// The caller owns a disposable forecast. A partial forecast must never escape
/// the scope as a legal, illegal, terminal, or otherwise scored game state.
pub fn measured<T>(limit: usize, run: impl FnOnce() -> T) -> (usize, Option<T>) {
    assert!(ACTIVE.get().is_none(), "cannot reset an active forecast");
    ACTIVE.set(Some(Meter {
        remaining: limit,
        exceeded: false,
    }));
    let _restore = Restore;
    let result = run();
    let meter = ACTIVE.get().unwrap();
    (limit - meter.remaining, (!meter.exceeded).then_some(result))
}

pub(crate) fn charge() -> bool {
    let Some(mut m) = ACTIVE.get() else {
        return true;
    };
    if m.remaining > 0 {
        m.remaining -= 1;
    } else {
        m.exceeded = true;
    }
    ACTIVE.set(Some(m));
    !m.exceeded
}

pub(crate) fn exceeded() -> bool {
    ACTIVE.get().is_some_and(|m| m.exceeded)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn nested(n: usize) -> usize {
        if n == 0 || !charge() {
            return 0;
        }
        1 + nested(n - 1) + nested(n - 1)
    }

    #[test]
    fn nested_queries_share_a_single_budget() {
        assert_eq!(measured(31, || nested(5)), (31, Some(31)));
        assert_eq!(measured(30, || nested(5)), (30, None));
        assert_eq!(measured(512, || nested(32)), (512, None));
        assert!(!exceeded());
        assert_eq!(nested(10), 1023);
    }
    #[test]
    fn equality_and_failures() {
        assert_eq!(measured(0, || 2), (0, Some(2)));
        assert_eq!(measured(0, charge), (0, None));
        let (_, v) = measured(1, || {
            assert!(charge());
            assert!(!exceeded());
            assert!(!charge());
            assert!(exceeded());
            assert!(!charge());
            1
        });
        assert!(v.is_none());
        assert_eq!(measured(1, charge), (1, Some(true)));
    }
    #[test]
    fn no_leak_across_threads_or_failed_joins() {
        assert_eq!(
            measured(0, || std::thread::spawn(charge).join().unwrap()),
            (0, Some(true))
        );
        let bad = std::panic::catch_unwind(|| measured(1, || measured(9, charge)));
        assert!(bad.is_err());
        assert_eq!(measured(1, charge), (1, Some(true)));
    }
}
