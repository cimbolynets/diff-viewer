//! What runs the compiler and its bridge. Every engine is given the same scripts, and does the same
//! with them (`tests.rs`).

// The one place that picks the system's.
#[cfg_attr(target_os = "macos", path = "jsc.rs")]
mod system;

use anyhow::Result;
use std::time::Duration;

/// What the scripts call as `host(what, argument)`; `None` is `undefined` there.
pub(super) type Host = fn(&str, &str) -> Option<String>;

/// A script engine with a global scope of its own, on the thread it was started on.
pub(super) trait ScriptEngine {
    /// Runs a script that comes with the app.
    fn eval(&self, name: &str, source: &str) -> Result<()>;

    /// What the scripts' global function `name` returns for `argument`, as text.
    fn call(&self, name: &str, argument: &str) -> Result<String>;

    /// Much of what was made isn't used any more: it goes while the thread rests next ([`Rest`]).
    fn tidy(&self);
}

/// Starts the system's engine. Its scripts can call `host`.
pub(super) fn start(host: Host) -> Result<Box<dyn ScriptEngine>> {
    Ok(Box::new(system::Context::new(host)?))
}

/// How a thread waits while its engine isn't used: engines clean up meanwhile.
pub(crate) trait Rest {
    /// Waits for `time`, or until woken.
    fn rest(&self, time: Duration);

    fn waker(&self) -> Box<dyn Waker>;
}

pub(crate) trait Waker: Send {
    fn wake(&self);
}

/// Of this thread.
pub(crate) fn rest() -> Box<dyn Rest> {
    Box::new(system::RunLoop::current())
}
