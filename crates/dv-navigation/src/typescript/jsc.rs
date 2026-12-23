//! The JavaScriptCore C API needed by the bundled, synchronous bridge.

use anyhow::{Context as _, Result, bail, ensure};
use std::{
    cell::Cell,
    ffi::{CString, c_char, c_int, c_void},
    ptr::{NonNull, null, null_mut},
    time::Duration,
};

enum JsContext {}
enum JsValue {}
enum JsString {}

type Value = *const JsValue;
type Object = *mut JsValue;
type StringRef = *mut JsString;
type Callback = unsafe extern "C" fn(*const JsContext, Object, Object, usize, *const Value, *mut Value) -> Value;

/// What the scripts call as `host(what, argument)`; `None` is `undefined` there.
pub(super) type Host = fn(&str, &str) -> Option<String>;

thread_local! {
    static HOST: Cell<Option<Host>> = const { Cell::new(None) };
}

#[link(name = "JavaScriptCore", kind = "framework")]
unsafe extern "C" {
    fn JSGlobalContextCreate(class: *mut c_void) -> *mut JsContext;
    fn JSGlobalContextRelease(ctx: *mut JsContext);
    fn JSContextGetGlobalObject(ctx: *const JsContext) -> Object;
    fn JSStringCreateWithUTF8CString(text: *const c_char) -> StringRef;
    fn JSStringRelease(text: StringRef);
    fn JSStringGetMaximumUTF8CStringSize(text: StringRef) -> usize;
    fn JSStringGetUTF8CString(text: StringRef, buffer: *mut c_char, capacity: usize) -> usize;
    fn JSEvaluateScript(
        ctx: *const JsContext,
        script: StringRef,
        receiver: Object,
        url: StringRef,
        line: c_int,
        exception: *mut Value,
    ) -> Value;
    fn JSObjectGetProperty(ctx: *const JsContext, object: Object, name: StringRef, exception: *mut Value) -> Value;
    fn JSObjectSetProperty(
        ctx: *const JsContext,
        object: Object,
        name: StringRef,
        value: Value,
        attributes: u32,
        exception: *mut Value,
    );
    fn JSObjectMakeFunctionWithCallback(ctx: *const JsContext, name: StringRef, callback: Callback) -> Object;
    fn JSValueMakeUndefined(ctx: *const JsContext) -> Value;
    fn JSValueIsObject(ctx: *const JsContext, value: Value) -> bool;
    fn JSValueMakeString(ctx: *const JsContext, text: StringRef) -> Value;
    fn JSValueToStringCopy(ctx: *const JsContext, value: Value, exception: *mut Value) -> StringRef;
    fn JSObjectCallAsFunction(
        ctx: *const JsContext,
        func: Object,
        receiver: Object,
        length: usize,
        arguments: *const Value,
        exception: *mut Value,
    ) -> Value;
    fn JSGarbageCollect(ctx: *const JsContext);
}

enum Loop {}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    fn CFRunLoopGetCurrent() -> *mut Loop;
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, after_one: u8) -> i32;
    fn CFRunLoopStop(run_loop: *mut Loop);
}

/// This thread's run loop: the engine cleans up on its timers.
#[derive(Clone, Copy)]
pub(crate) struct RunLoop(*mut Loop);

// SAFETY: a thread's run loop can be stopped from any other; that of the worker's first thread
// lives as long as its process.
unsafe impl Send for RunLoop {}

impl RunLoop {
    pub(crate) fn current() -> RunLoop {
        // SAFETY: Takes nothing; the loop is the thread's.
        RunLoop(unsafe { CFRunLoopGetCurrent() })
    }

    /// Runs the timers of this thread for `time`, or until [`RunLoop::stop`].
    pub(crate) fn run(time: Duration) {
        // SAFETY: The mode is a constant of the framework's.
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, time.as_secs_f64(), 0) };
    }

    pub(crate) fn stop(self) {
        // SAFETY: See `Send`.
        unsafe { CFRunLoopStop(self.0) };
    }
}

// NonNull keeps the owning context !Send and !Sync; all values are used within
// a synchronous call and never escape their owning context.
pub(super) struct Context(NonNull<JsContext>);

/// `host` in the scripts.
unsafe extern "C" fn call_host(
    ctx: *const JsContext,
    _function: Object,
    _receiver: Object,
    count: usize,
    arguments: *const Value,
    _exception: *mut Value,
) -> Value {
    let argument = |i: usize| {
        // SAFETY: The engine passes `count` live values of ctx.
        let text = unsafe { JSValueToStringCopy(ctx, *arguments.add(i), null_mut()) };
        Text::from_raw(text).and_then(|text| text.to_rust()).ok()
    };
    let answer = (count == 2).then(|| HOST.get()?(&argument(0)?, &argument(1)?)).flatten();
    let text = answer.and_then(|answer| Text::new(&answer).ok());
    // SAFETY: ctx is live, and the engine copies the string.
    unsafe { text.map_or_else(|| JSValueMakeUndefined(ctx), |text| JSValueMakeString(ctx, text.as_ptr())) }
}

impl Context {
    /// Much of what was made isn't used any more: it goes when timers run next ([`RunLoop::run`]).
    pub(super) fn tidy(&self) {
        // SAFETY: The context is live.
        unsafe { JSGarbageCollect(self.0.as_ptr()) };
    }

    /// A context whose scripts can call `host`, on this thread.
    pub(super) fn new(host: Host) -> Result<Self> {
        HOST.set(Some(host));
        // SAFETY: Null selects JavaScriptCore's default global object class.
        let context = unsafe { JSGlobalContextCreate(null_mut()) };
        let context = Self(NonNull::new(context).context("could not create JavaScriptCore context")?);
        let (name, ctx) = (Text::new("host")?, context.0.as_ptr());
        let mut exception = null();
        // SAFETY: The function and the global object it is put on belong to the live ctx.
        unsafe {
            let function = JSObjectMakeFunctionWithCallback(ctx, name.as_ptr(), call_host);
            JSObjectSetProperty(ctx, JSContextGetGlobalObject(ctx), name.as_ptr(), function, 0, &mut exception);
            context.check(function, exception)?;
        }
        Ok(context)
    }

    pub(super) fn eval(&self, name: &str, bundled_source: &str) -> Result<()> {
        let source = Text::new(bundled_source)?;
        let url = Text::new(name)?;
        let mut exception = null();
        // SAFETY: The strings and context are alive; exception points to writable storage.
        let value = unsafe {
            JSEvaluateScript(self.0.as_ptr(), source.as_ptr(), null_mut(), url.as_ptr(), 1, &mut exception)
        };
        self.check(value, exception).with_context(|| format!("could not evaluate bundled {name}"))
    }

    pub(super) fn call(&self, name: &str, json: &str) -> Result<String> {
        let property = Text::new(name)?;
        let argument = Text::new(json)?;
        let mut exception = null();
        let ctx = self.0.as_ptr();
        // SAFETY: All JS values originate in ctx. The function is kept alive by
        // its global property; the fresh argument and result are used immediately.
        unsafe {
            let global = JSContextGetGlobalObject(ctx);
            let function = JSObjectGetProperty(ctx, global, property.as_ptr(), &mut exception);
            self.check(function, exception)?;
            ensure!(JSValueIsObject(ctx, function), "missing TypeScript bridge function {name}");
            let argument = JSValueMakeString(ctx, argument.as_ptr());
            let value = JSObjectCallAsFunction(ctx, function.cast_mut(), global, 1, &argument, &mut exception);
            self.check(value, exception).with_context(|| format!("TypeScript bridge {name} failed"))?;
            let string = JSValueToStringCopy(ctx, value, &mut exception);
            self.check(value, exception)?;
            Text::from_raw(string)?.to_rust()
        }
    }

    fn check(&self, value: Value, exception: Value) -> Result<()> {
        if !exception.is_null() {
            // SAFETY: This is a live exception from a call using this context.
            let message = unsafe { JSValueToStringCopy(self.0.as_ptr(), exception, null_mut()) };
            let message = Text::from_raw(message).and_then(|text| text.to_rust());
            bail!("{}", message.unwrap_or_else(|_| "JavaScriptCore exception".into()));
        }
        ensure!(!value.is_null(), "JavaScriptCore returned no value");
        Ok(())
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: The sole owner releases the context created in new.
        unsafe { JSGlobalContextRelease(self.0.as_ptr()) };
    }
}

struct Text(NonNull<JsString>);

impl Text {
    fn new(value: &str) -> Result<Self> {
        let bytes = CString::new(value)?;
        // SAFETY: JavaScriptCore copies this valid, nul-terminated UTF-8 string.
        Self::from_raw(unsafe { JSStringCreateWithUTF8CString(bytes.as_ptr()) })
    }

    /// Takes ownership of a +1 reference returned by a JavaScriptCore API.
    fn from_raw(text: StringRef) -> Result<Self> {
        Ok(Self(NonNull::new(text).context("could not create JavaScriptCore string")?))
    }

    fn as_ptr(&self) -> StringRef {
        self.0.as_ptr()
    }

    fn to_rust(&self) -> Result<String> {
        // SAFETY: The reference is live and the buffer capacity is passed to the C API.
        unsafe {
            let capacity = JSStringGetMaximumUTF8CStringSize(self.as_ptr());
            let mut buffer = vec![0_u8; capacity];
            let written = JSStringGetUTF8CString(self.as_ptr(), buffer.as_mut_ptr().cast(), capacity);
            ensure!(written > 0 && written <= capacity, "JavaScriptCore string conversion failed");
            buffer.truncate(written - 1); // The function's count includes a terminating nul.
            Ok(String::from_utf8(buffer)?)
        }
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        // SAFETY: The sole owner releases its reference.
        unsafe { JSStringRelease(self.as_ptr()) };
    }
}
