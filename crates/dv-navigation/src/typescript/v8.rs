//! V8, for systems without an engine of their own: what the bundled, synchronous bridge needs of it.

use super::{Host, Rest, ScriptEngine, Waker};
use anyhow::{Context as _, Result, anyhow, ensure};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Condvar, Mutex, Once};
use std::time::Duration;

/// The most memory that scripts can have: with more, the engine ends the process.
const MOST_MEMORY: usize = 4 << 30;

thread_local! {
    static HOST: Cell<Option<Host>> = const { Cell::new(None) };
}

/// V8 starts once in a process.
fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // The usual one works on this thread and those it starts. Tests have each engine on a thread
        // of its own.
        let platform = if cfg!(any(test, feature = "test-support")) { v8::new_unprotected_default_platform(0, false) } else { v8::new_default_platform(0, false) };
        v8::V8::initialize_platform(platform.make_shared());
        v8::V8::initialize();
    });
}

pub(super) struct Context {
    // Let go of before what it is in.
    context: v8::Global<v8::Context>,
    isolate: RefCell<v8::OwnedIsolate>,
}

/// `host` in the scripts.
fn call_host(scope: &mut v8::PinScope, args: v8::FunctionCallbackArguments, mut answer: v8::ReturnValue) {
    if args.length() != 2 {
        return;
    }
    let argument = |i| args.get(i).to_rust_string_lossy(scope);
    let text = HOST.get().and_then(|host| host(&argument(0), &argument(1)));
    if let Some(text) = text.and_then(|text| v8::String::new(scope, &text)) {
        answer.set(text.into());
    }
}

impl Context {
    /// A context whose scripts can call `host`, on this thread.
    pub(super) fn new(host: Host) -> Result<Self> {
        start();
        HOST.set(Some(host));
        let mut isolate = v8::Isolate::new(v8::CreateParams::default().heap_limits(0, MOST_MEMORY));
        let context = {
            v8::scope!(let scope, &mut isolate);
            let context = v8::Context::new(scope, Default::default());
            let scope = &mut v8::ContextScope::new(scope, context);
            let name = v8::String::new(scope, "host").context("could not name the host")?;
            let function = v8::Function::new(scope, call_host).context("could not make the host")?;
            context.global(scope).set(scope, name.into(), function.into());
            v8::Global::new(scope, context)
        };
        Ok(Self { context, isolate: RefCell::new(isolate) })
    }
}

/// What a script threw, as text.
fn thrown(scope: &v8::PinScope, exception: Option<v8::Local<v8::Value>>) -> anyhow::Error {
    anyhow!("{}", exception.map_or_else(|| "V8 stopped the script".into(), |e| e.to_rust_string_lossy(scope)))
}

impl ScriptEngine for Context {
    fn eval(&self, name: &str, source: &str) -> Result<()> {
        let mut isolate = self.isolate.borrow_mut();
        v8::scope_with_context!(let scope, &mut *isolate, &self.context);
        v8::tc_scope!(let scope, scope);
        let text = |text: &str| v8::String::new(scope, text).with_context(|| format!("{name} is too long"));
        let (source, name) = (text(source)?, text(name)?);
        let origin = v8::ScriptOrigin::new(scope, name.into(), 0, 0, false, 0, None, false, false, false, None);
        let ran = v8::Script::compile(scope, source, Some(&origin)).and_then(|script| script.run(scope));
        if ran.is_none() {
            let name = name.to_rust_string_lossy(scope);
            return Err(thrown(scope, scope.exception())).with_context(|| format!("could not evaluate bundled {name}"));
        }
        Ok(())
    }

    fn call(&self, name: &str, argument: &str) -> Result<String> {
        let mut isolate = self.isolate.borrow_mut();
        v8::scope_with_context!(let scope, &mut *isolate, &self.context);
        v8::tc_scope!(let scope, scope);
        let text = |text: &str| v8::String::new(scope, text).with_context(|| format!("what {name} is given is too long"));
        let (property, argument) = (text(name)?, text(argument)?);
        let global = scope.get_current_context().global(scope);
        let function = global.get(scope, property.into()).filter(|f| f.is_function());
        ensure!(function.is_some(), "missing TypeScript bridge function {name}");
        let function: v8::Local<v8::Function> = function.expect("checked").try_into()?;
        let Some(value) = function.call(scope, global.into(), &[argument.into()]) else {
            return Err(thrown(scope, scope.exception())).with_context(|| format!("TypeScript bridge {name} failed"));
        };
        Ok(value.to_rust_string_lossy(scope))
    }

    /// It goes at once.
    fn tidy(&self) {
        self.isolate.borrow_mut().low_memory_notification();
    }
}

/// V8 cleans up on threads of its own: this one only waits.
pub(super) struct RunLoop(Arc<(Mutex<bool>, Condvar)>);

impl RunLoop {
    pub(super) fn current() -> RunLoop {
        RunLoop(Arc::default())
    }
}

impl Rest for RunLoop {
    fn rest(&self, time: Duration) -> bool {
        let (woken, changed) = &*self.0;
        let (mut woken, _) = changed.wait_timeout_while(woken.lock().unwrap(), time, |woken| !*woken).unwrap();
        !std::mem::take(&mut *woken)
    }

    fn waker(&self) -> Box<dyn Waker> {
        Box::new(RunLoop(self.0.clone()))
    }
}

impl Waker for RunLoop {
    fn wake(&self) {
        let (woken, changed) = &*self.0;
        *woken.lock().unwrap() = true;
        changed.notify_one();
    }
}
