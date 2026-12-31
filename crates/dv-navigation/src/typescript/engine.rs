//! What runs the compiler and its bridge. Every engine is given the same scripts, and does the same
//! with them: the tests here and in `tests.rs` are for all of them.

// The one place that picks the system's.
#[cfg_attr(all(target_os = "macos", not(feature = "v8")), path = "jsc.rs")]
#[cfg_attr(any(not(target_os = "macos"), feature = "v8"), path = "v8.rs")]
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
    /// Waits for `time`, or until woken. Whether it wasn't: it may have been before it began to wait.
    fn rest(&self, time: Duration) -> bool;

    fn waker(&self) -> Box<dyn Waker>;
}

pub(crate) trait Waker: Send {
    fn wake(&self);
}

/// Of this thread.
pub(crate) fn rest() -> Box<dyn Rest> {
    Box::new(system::RunLoop::current())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn engine(source: &str) -> Box<dyn ScriptEngine> {
        let engine = start(|what, argument| (what == "read").then(|| format!("{argument}, read"))).unwrap();
        engine.eval("test.js", source).unwrap();
        engine
    }

    #[test]
    fn text_goes_in_and_out_as_it_is() {
        let engine = engine("function same(text) { return text; }\nfunction units(text) { return text.length; }");
        for text in ["", "plain", "größe 🦀\r\n\u{2028}\"\\"] {
            assert_eq!(engine.call("same", text).unwrap(), text);
            assert_eq!(engine.call("units", text).unwrap(), text.encode_utf16().count().to_string());
        }
        let long = "a line of text\n".repeat(200_000);
        assert_eq!(engine.call("same", &long).unwrap(), long);
    }

    #[test]
    fn scripts_ask_the_host() {
        let engine = engine("function ask(what) { const a = host(what, 'é'); return typeof a + ' ' + a; }\nfunction less() { return typeof host('read'); }");
        assert_eq!(engine.call("ask", "read").unwrap(), "string é, read");
        assert_eq!(engine.call("ask", "other").unwrap(), "undefined undefined");
        assert_eq!(engine.call("less", "").unwrap(), "undefined");
    }

    #[test]
    fn what_goes_wrong_is_said_and_the_engine_goes_on() {
        let engine = engine("let calls = 0;\nfunction fail(why) { calls++; throw new TypeError(why); }\nfunction count() { return calls; }");
        let said = |e: anyhow::Error| format!("{e:#}");
        assert_eq!(said(engine.call("fail", "no such thing").unwrap_err()), "TypeScript bridge fail failed: TypeError: no such thing");
        assert_eq!(said(engine.call("none", "").unwrap_err()), "missing TypeScript bridge function none");
        assert!(said(engine.eval("broken.js", "function (").unwrap_err()).starts_with("could not evaluate bundled broken.js: SyntaxError"));
        assert!(said(engine.eval("throws.js", "throw new Error('at once')").unwrap_err()).ends_with("Error: at once"));
        assert_eq!(engine.call("count", "").unwrap(), "1");
    }

    #[test]
    fn scripts_have_what_the_language_has_and_nothing_more() {
        let engine = engine("function type(name) { return typeof globalThis[name]; }");
        for (name, is) in [("Map", "function"), ("Intl", "object"), ("process", "undefined"), ("require", "undefined"), ("fetch", "undefined")] {
            assert_eq!(engine.call("type", name).unwrap(), is, "{name}");
        }
    }

    #[test]
    fn a_rest_ends_when_it_is_woken() {
        let engine = engine("let kept = [];\nfunction fill() { kept = Array.from({ length: 1e5 }, (_, i) => ({ i })); kept = []; return ''; }");
        engine.call("fill", "").unwrap();
        engine.tidy();
        let rest = rest();
        let (waker, begun) = (rest.waker(), Instant::now());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            waker.wake();
        });
        assert!(!rest.rest(Duration::from_secs(20)));
        assert!(begun.elapsed() < Duration::from_secs(10));
        // One that nobody ends does so itself.
        assert!(rest.rest(Duration::from_millis(20)));
        // Nor does one end the rest after the next.
        rest.waker().wake();
        rest.rest(Duration::from_millis(20));
        assert!(rest.rest(Duration::from_millis(20)));
        assert_eq!(engine.call("fill", "").unwrap(), "");
    }
}
