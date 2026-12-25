//! The one boundary for satex's own bugs: a panic inside [`caught`] ends that piece of work as a
//! [`Bug`] its caller reports, and whatever was gathered before stands. The run, each lint rule,
//! each language-server message and each command go through it.

use std::cell::RefCell;

thread_local! {
    /// `Some` inside [`caught`]; the inner value is where a panic began.
    static AT: RefCell<Option<Option<String>>> = const { RefCell::new(None) };
}

/// A panic [`caught`] contained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bug {
    /// The panic's message.
    pub what: String,
    /// `file:line:col` of the panic.
    pub at: String,
}

impl Bug {
    /// The one wording a bug is reported in; `doing` names the work that stopped (`here`, `in rule x`).
    pub fn message(&self, doing: &str) -> String {
        format!("satex hit a bug {doing} and stopped ({} at {}). Please report it", self.what, self.at)
    }
}

/// A panic inside a guard is its caller's to report, not printed (but with `RUST_BACKTRACE`). [`caught`] installs
/// this itself. A program with a panic hook of its own that must see every panic calls it first, then sets its own.
pub fn install() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let printed = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let guarded = AT.with_borrow_mut(|at| {
                at.as_mut().map(|at| *at = Some(info.location().map(|l| l.to_string()).unwrap_or_default())).is_some()
            });
            if !guarded || std::env::var_os("RUST_BACKTRACE").is_some() {
                printed(info);
            }
        }));
    });
}

/// Whether this thread runs inside [`caught`].
pub(super) fn guarded() -> bool {
    AT.with_borrow(Option::is_some)
}

/// `f`, `guarded` or not, or what unwound out of it, and where the panic began.
pub(super) fn run<T>(guarded: bool, f: impl FnOnce() -> T) -> (std::thread::Result<T>, Option<String>) {
    let outer = AT.replace(guarded.then_some(None));
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    (run, AT.replace(outer).flatten())
}

/// Goes on with what another thread's [`run`] gave, for the guard around this one.
pub(super) fn resume(payload: Box<dyn std::any::Any + Send>, at: Option<String>) -> ! {
    if at.is_some() {
        AT.set(Some(at));
    }
    std::panic::resume_unwind(payload)
}

/// `f`, or the panic that ended it. An unwinding no panic began (`resume_unwind`, as an abandoned
/// question does) is no bug and goes on. Guards nest: the innermost one around a panic gets it.
pub fn caught<T>(f: impl FnOnce() -> T) -> Result<T, Bug> {
    install();
    crate::util::beat();
    let (run, at) = run(true, f);
    let payload = match run {
        Ok(value) => return Ok(value),
        Err(payload) => payload,
    };
    let Some(at) = at else { std::panic::resume_unwind(payload) };
    let what = payload.downcast_ref::<&str>().map(|s| s.to_string());
    Err(Bug { what: what.or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_default(), at })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bug is a value naming its message and place; the work before it and after it is untouched.
    #[test]
    fn a_panic_is_a_bug_with_its_place() {
        let bug = caught(|| -> u8 { panic!("lost {}", 1) }).unwrap_err();
        assert_eq!(bug.what, "lost 1");
        assert!(bug.at.starts_with(file!()), "{}", bug.at);
        assert_eq!(caught(|| 7), Ok(7));
    }

    /// The innermost guard gets the panic, so a rule's bug never ends the command around it.
    #[test]
    fn guards_nest() {
        let outer = caught(|| caught(|| -> u8 { panic!("inner") }).unwrap_err().what);
        assert_eq!(outer.as_deref(), Ok("inner"));
    }

    /// A stale request unwinds by `resume_unwind`: it must reach whoever abandons it, not become a finding.
    #[test]
    fn an_unwinding_without_a_panic_passes() {
        struct Stale;
        let passed = std::panic::catch_unwind(|| caught(|| std::panic::resume_unwind(Box::new(Stale))));
        assert!(passed.is_err_and(|payload| payload.is::<Stale>()));
    }

    /// Work a guarded rule hands to the pool is inside the guard, with the place of its panic.
    #[test]
    fn a_bug_in_a_pool_worker_is_contained() {
        let bug = caught(|| crate::util::parallel(2, &[1, 2], |_| -> u8 { panic!("lost") })).unwrap_err();
        assert_eq!(bug.what, "lost");
        assert!(bug.at.starts_with(file!()), "{}", bug.at);
    }
}
