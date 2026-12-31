//! The settings of code navigation: when a definition shows, the languages and the servers they are
//! asked of, and the repositories that those may run in.

use crate::language_servers::{self as servers, State, says_size};
use crate::navigation::title;
use crate::persist::{Definitions, Navigation, Repository, Run, Settings};
use crate::review::app_icon;
use crate::settings::{card, row, settings, update};
use crate::theme::*;
use crate::ui::{CONTROL_H, MenuButton, TipExt, arrow, busy, icon_button, picker_button, quiet_button, segment, segments, spinner, switch, text_button};
use crate::workspace::{Workspace, display_path};
use dv_navigation::servers::{Known, OFFERS, Offer};
use dv_navigation::{Running, Server};
use gpui::{
    Anchor, AnyElement, App, AppContext, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Task, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_component::{Icon, IconName};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

/// How often it is looked at what runs.
const WATCH: Duration = Duration::from_secs(1);
/// What a server takes is said in steps of this: it is never the same for long.
const MEMORY_STEP: u64 = 10_000_000;
/// The names of a server's details.
const DETAIL_W: f32 = 104.;

/// What the user can set of a server that the app knows, as it is typed.
struct Tuning {
    known: Known,
    args: Entity<InputState>,
    settings: Entity<InputState>,
    /// What is wrong with it, or with the program picked last.
    error: Option<SharedString>,
    _subs: Vec<Subscription>,
}

/// A server of the user's, as it is typed.
struct Form {
    /// Tells it from the others, however many there are.
    id: usize,
    language: Entity<InputState>,
    extensions: Entity<InputState>,
    command: Entity<InputState>,
    args: Entity<InputState>,
    settings: Entity<InputState>,
    /// Added just now, of a language that is asked for.
    new: bool,
    /// What is in effect, if it was ever complete.
    saved: Option<Server>,
    /// What the fields don't have.
    project_files: Vec<String>,
    /// What is wrong with it, once something was typed.
    error: Option<SharedString>,
    _subs: Vec<Subscription>,
}

pub struct Pane {
    workspace: WeakEntity<Workspace>,
    known: Vec<Tuning>,
    forms: Vec<Form>,
    made: usize,
    /// The languages whose details show, by the names of their rows.
    open: BTreeSet<String>,
    running: Vec<Running>,
    /// The bytes that each server's folder in the caches takes, by its program's name.
    built: HashMap<String, u64>,
    /// The programs whose output is being removed.
    clearing: HashSet<String>,
    /// The servers that are being ended, by language, and whether each is started again.
    ending: HashMap<Option<String>, bool>,
    _watch: Task<()>,
    _subs: Vec<Subscription>,
}

/// `a 'b c'` as two arguments.
fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut arg: Option<String> = None;
    let mut quote = None;
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some('"') if ch == '\\' && matches!(chars.peek(), Some('"' | '\\')) => arg.get_or_insert_default().push(chars.next().unwrap()),
            Some(_) => arg.get_or_insert_default().push(ch),
            None if ch.is_whitespace() => args.extend(arg.take()),
            None if matches!(ch, '"' | '\'') => {
                quote = Some(ch);
                arg.get_or_insert_default();
            }
            None => arg.get_or_insert_default().push(ch),
        }
    }
    args.extend(arg);
    args
}

fn join_args(args: &[String]) -> String {
    let quoted = |a: &String| match a {
        a if !a.is_empty() && !a.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'')) => a.clone(),
        a if a.contains('\'') => format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"")),
        a => format!("'{a}'"),
    };
    args.iter().map(quoted).collect::<Vec<_>>().join(" ")
}

/// What is typed as a server's settings: an object, or nothing.
fn read_settings(text: &str) -> Result<serde_json::Value, SharedString> {
    if text.trim().is_empty() {
        return Ok(serde_json::Value::Null);
    }
    match serde_json::from_str(text) {
        Ok(object @ serde_json::Value::Object(_)) => Ok(object),
        _ => Err("The settings aren't a JSON object".into()),
    }
}

fn write_settings(settings: &serde_json::Value) -> String {
    if settings.is_null() { String::new() } else { settings.to_string() }
}

/// A field that says when something is typed in it.
fn field(value: String, hint: &'static str, changed: fn(&mut Pane, &mut Context<Pane>), window: &mut Window, cx: &mut Context<Pane>) -> (Entity<InputState>, Subscription) {
    let input = cx.new(|cx| {
        let mut s = InputState::new(window, cx).placeholder(hint);
        s.set_value(value, window, cx);
        s
    });
    let sub = cx.subscribe(&input, move |this: &mut Pane, _, ev: &InputEvent, cx| {
        if matches!(ev, InputEvent::Change) {
            changed(this, cx);
        }
    });
    (input, sub)
}

fn text(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().trim().to_owned()
}

impl Tuning {
    fn new(known: Known, window: &mut Window, cx: &mut Context<Pane>) -> Tuning {
        let tuned = settings(cx).navigation.tuned(known.language());
        let hint = if known == Known::RustAnalyzer { r#"{"cargo": {"features": "all"}}"# } else { "JSON" };
        let (args, a) = field(join_args(&tuned.args), "none", Pane::tune, window, cx);
        let (settings, b) = field(write_settings(&tuned.settings), hint, Pane::tune, window, cx);
        Tuning { known, args, settings, error: None, _subs: vec![a, b] }
    }
}

impl Form {
    fn new(id: usize, server: Option<Server>, saved: bool, window: &mut Window, cx: &mut Context<Pane>) -> Form {
        let of = |f: fn(&Server) -> String| server.as_ref().map(f).unwrap_or_default();
        let (language, a) = field(of(|s| s.language.clone()), "zig", Pane::save, window, cx);
        let (extensions, b) = field(of(|s| s.extensions.join(", ")), "zig, zon", Pane::save, window, cx);
        let (command, c) = field(of(|s| s.command.clone()), "zls", Pane::save, window, cx);
        let (args, d) = field(of(|s| join_args(&s.args)), "none", Pane::save, window, cx);
        let (settings, e) = field(of(|s| write_settings(&s.settings)), "JSON", Pane::save, window, cx);
        let project_files = server.as_ref().map(|s| s.project_files.clone()).unwrap_or_default();
        Form { id, language, extensions, command, args, settings, new: server.is_none(), saved: server.filter(|_| saved), project_files, error: None, _subs: vec![a, b, c, d, e] }
    }

    /// What is typed, if it is complete, or what is wrong with it.
    fn read(&self, cx: &App) -> Result<Server, SharedString> {
        let extensions = text(&self.extensions, cx).split([',', ' ']).map(|e| e.trim().trim_start_matches('.').to_owned()).filter(|e| !e.is_empty()).collect();
        let server = Server {
            language: text(&self.language, cx).to_lowercase(),
            extensions,
            command: text(&self.command, cx),
            args: split_args(&text(&self.args, cx)),
            settings: read_settings(&text(&self.settings, cx))?,
            project_files: self.project_files.clone(),
        };
        server.validate().map_err(|e| SharedString::from(format!("{e:#}")))?;
        if dv_navigation::executable(&server.command).is_none() {
            return Err(format!("{} not found", server.command).into());
        }
        Ok(server)
    }

    fn row(&self) -> String {
        format!("own-{}", self.id)
    }

    /// The program's name, as it is typed.
    fn program(&self, cx: &App) -> String {
        text(&self.command, cx).rsplit('/').next().unwrap_or_default().to_owned()
    }
}

/// A row for a language: what is in its line, and in its details.
struct Row {
    /// Tells it from the others.
    id: String,
    /// In the names of its controls, in tests.
    name: String,
    title: SharedString,
    /// A file of the language, for its glyph.
    file: String,
    about: AnyElement,
    failed: bool,
    action: Option<AnyElement>,
    /// Whether it is on; none while there is nothing to turn on.
    on: Option<bool>,
    language: String,
    details: Vec<(&'static str, AnyElement)>,
}

impl Pane {
    pub fn new(workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Pane {
        let mut subs = vec![cx.observe_global::<Settings>(|_, cx| cx.notify()), cx.observe_global::<servers::Servers>(|_, cx| cx.notify())];
        subs.extend(workspace.upgrade().map(|w| cx.observe(&w, |_, _, cx| cx.notify())));
        let watch = cx.spawn(async move |this, cx| {
            loop {
                let running = cx.background_executor().spawn(async { dv_navigation::running() }).await;
                if this.update(cx, |this, cx| this.take_running(running, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(WATCH).await;
            }
        });
        let known = Known::ALL.into_iter().map(|k| Tuning::new(k, window, cx)).collect();
        let mut pane = Pane { workspace, known, forms: Vec::new(), made: 0, open: BTreeSet::new(), running: Vec::new(), built: HashMap::new(), clearing: HashSet::new(), ending: HashMap::new(), _watch: watch, _subs: subs };
        for server in settings(cx).navigation.servers {
            pane.push(Some(server), true, window, cx);
        }
        for form in &mut pane.forms {
            form.error = form.read(cx).err();
        }
        pane
    }

    pub fn take_running(&mut self, mut running: Vec<Running>, cx: &mut Context<Self>) {
        for r in &mut running {
            r.memory = (r.memory / MEMORY_STEP).max(1) * MEMORY_STEP;
        }
        if self.running != running {
            self.running = running;
            cx.notify();
        }
    }

    fn push(&mut self, server: Option<Server>, saved: bool, window: &mut Window, cx: &mut Context<Self>) -> usize {
        self.made += 1;
        self.forms.push(Form::new(self.made, server, saved, window, cx));
        self.forms.len() - 1
    }

    /// Keeps the servers that are complete; one that isn't any more stays as it was.
    fn save(&mut self, cx: &mut Context<Self>) {
        for form in &mut self.forms {
            match form.read(cx) {
                Ok(server) => (form.saved, form.error) = (Some(server), None),
                // Not while it is still being filled in.
                Err(e) => form.error = (form.saved.is_some() || !text(&form.command, cx).is_empty()).then_some(e),
            }
        }
        let all: Vec<Server> = self.forms.iter().filter_map(|f| f.saved.clone()).collect();
        update(cx, |s| s.navigation.servers = all);
        cx.notify();
    }

    /// The same of what is typed for the servers that the app knows.
    fn tune(&mut self, cx: &mut Context<Self>) {
        for t in &mut self.known {
            let args = split_args(&text(&t.args, cx));
            let typed = read_settings(&text(&t.settings, cx));
            t.error = typed.as_ref().err().cloned();
            update(cx, |s| {
                s.navigation.tune(t.known.language(), |tuned| {
                    tuned.args = args;
                    if let Ok(settings) = typed {
                        tuned.settings = settings;
                    }
                });
            });
        }
        cx.notify();
    }

    /// Adds a server, one of those offered or one that is asked for, with its details open.
    fn add(&mut self, offer: Option<Offer>, window: &mut Window, cx: &mut Context<Self>) {
        let ix = self.push(offer.map(|o| o.server(&servers::cache())), false, window, cx);
        self.open.insert(self.forms[ix].row());
        if offer.is_none() {
            self.forms[ix].language.update(cx, |s, cx| s.focus(window, cx));
        }
        self.save(cx);
    }

    fn remove(&mut self, ix: usize, cx: &mut Context<Self>) {
        let form = self.forms.remove(ix);
        if let Some(server) = &form.saved {
            self.clear(server.language.clone(), form.program(cx), cx);
        }
        self.save(cx);
    }

    fn toggle(&mut self, row: &str, program: Option<String>, cx: &mut Context<Self>) {
        if !self.open.remove(row) {
            self.open.insert(row.to_owned());
            self.measure(program, cx);
        }
        cx.notify();
    }

    /// Finds how much `program` has built.
    fn measure(&self, program: Option<String>, cx: &mut Context<Self>) {
        let Some((program, dir)) = program.and_then(|p| servers::cache_of(&p).map(|dir| (p, dir))) else { return };
        let size = cx.background_executor().spawn(async move { servers::size(&dir) });
        cx.spawn(async move |this, cx| {
            let size = size.await;
            crate::pause("size").await;
            this.update(cx, |this, cx| {
                this.built.insert(program, size);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Removes what the server of `language` has built, which ends it.
    fn clear(&mut self, language: String, program: String, cx: &mut Context<Self>) {
        let Some(dir) = servers::cache_of(&program) else { return };
        self.built.remove(&program);
        self.clearing.insert(program.clone());
        cx.notify();
        let stop = dv_navigation::cancel_one(Some(&language));
        let cleared = cx.background_executor().spawn(async move {
            stop();
            let _ = std::fs::remove_dir_all(dir);
        });
        cx.spawn(async move |this, cx| {
            cleared.await;
            crate::pause("clear").await;
            this.update(cx, |this, cx| {
                this.clearing.remove(&program);
                this.measure(Some(program), cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Ends the server of `language` (none is the compiler), or starts it again.
    fn stop(&mut self, language: Option<String>, again: bool, cx: &mut Context<Self>) {
        self.ending.insert(language.clone(), again);
        cx.notify();
        let ended = language.clone();
        let running = cx.background_executor().spawn(async move {
            if again {
                dv_navigation::restart(language.as_deref());
            } else {
                dv_navigation::cancel_one(language.as_deref())();
            }
            dv_navigation::running()
        });
        cx.spawn(async move |this, cx| {
            let running = running.await;
            crate::pause("stop").await;
            this.update(cx, |this, cx| {
                this.ending.remove(&ended);
                this.take_running(running, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks for a program, and gives it to `then`.
    fn pick_program(window: &mut Window, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static) {
        let options = gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("Choose".into()) };
        let asked = crate::ui::ask_for_paths(options, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = asked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            this.update_in(cx, |this, window, cx| then(this, path, window, cx)).ok();
        })
        .detach();
    }

    /// Runs `program` as a server that the app knows.
    fn choose(&mut self, known: Known, program: PathBuf, cx: &mut Context<Self>) {
        let chosen = servers::choose(known, program, cx);
        cx.spawn(async move |this, cx| {
            let error = chosen.await.err();
            this.update(cx, |this, cx| {
                if let Some(t) = this.known.iter_mut().find(|t| t.known == known) {
                    t.error = error;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn runs(&self, language: Option<&str>) -> Option<&Running> {
        self.running.iter().rfind(|r| r.language.as_deref() == language)
    }

    /// Where it runs, how much it takes and what it is busy with, and what can be done about it.
    fn status(&self, language: Option<&str>, name: &str, cx: &Context<Self>) -> AnyElement {
        let line = div().flex().items_center().gap(px(8.));
        if let Some(&again) = self.ending.get(&language.map(str::to_owned)) {
            return line.child(busy(format!("ending-{name}"), if again { "Restarting…" } else { "Stopping…" })).into_any_element();
        }
        let Some(r) = self.runs(language) else { return line.child(says("Not running")).into_any_element() };
        let busy = r.busy.as_ref().map(|b| format!(" · {b}")).unwrap_or_default();
        let (again, stop) = (language.map(str::to_owned), language.map(str::to_owned));
        let (restart_id, stop_id) = (format!("restart-{name}"), format!("stop-{name}"));
        line.child(says(format!("Running in {} · {}{busy}", folder(&r.root), says_size(r.memory))))
            .child(
                icon_button(SharedString::from(restart_id.clone()), app_icon("rotate-cw"))
                    .debug_selector(move || restart_id.clone())
                    .tip("Restart")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.stop(again.clone(), true, cx))),
            )
            .child(text_button(SharedString::from(stop_id.clone()), "Stop").debug_selector(move || stop_id.clone()).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.stop(stop.clone(), false, cx))))
            .into_any_element()
    }

    /// What a server has built.
    fn build_output(&self, language: &str, program: String, name: &str, cx: &Context<Self>) -> (&'static str, AnyElement) {
        let line = div().flex().items_center();
        let size = match self.built.get(&program) {
            _ if self.clearing.contains(&program) => return ("Build output", line.child(busy(format!("clearing-{name}"), "Clearing…")).into_any_element()),
            Some(0) => return ("Build output", line.child(says("None")).into_any_element()),
            None => return ("Build output", line.child(busy(format!("measuring-{name}"), "Loading…")).into_any_element()),
            Some(&size) => size,
        };
        let (id, language) = (format!("clear-{name}"), language.to_owned());
        let clear = text_button(SharedString::from(id.clone()), "Clear").debug_selector(move || id.clone());
        let clear = clear.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.clear(language.clone(), program.clone(), cx)));
        ("Build output", line.child(says(says_size(size))).child(clear).into_any_element())
    }

    /// The program that is run, and the others there are.
    fn program_picker(&self, known: Known, cx: &Context<Self>) -> AnyElement {
        let state = servers::state(known, cx);
        let now = if let State::Ready(f) = &state { Some(f.clone()) } else { None };
        let path = |f: &servers::Found| if f.ours.is_some() { format!("Installed by {}", dv_platform::app().title) } else { display_path(&f.program) };
        let label = match &now {
            _ if servers::asking(known, cx) => div().child(busy(format!("asking-{}", known.language()), "Checking…")),
            None if state == servers::State::Unknown => div(),
            Some(f) => div().min_w_0().flex().gap(px(6.)).child(div().min_w_0().overflow_hidden().text_ellipsis().child(path(f))).child(div().flex_none().text_color(c(FG_DIM)).child(f.version.clone())),
            None => div().child("None"),
        };
        let id = format!("program-{}", known.language());
        let button = picker_button(SharedString::from(id.clone()), false).debug_selector(move || id.clone()).w_full().child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(label)).child(arrow());
        let (pane, programs) = (cx.weak_entity(), servers::programs(known, cx));
        let newest = servers::newest(known, cx);
        let installing = servers::installing(known, cx);
        MenuButton::new(button, "Program")
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let item = |f: &servers::Found| {
                    let (first, f, on) = (programs.first() == Some(f), f.clone(), now.as_ref() == Some(f));
                    let pane = pane.clone();
                    PopupMenuItem::new(format!("{}  {}", path(&f), f.version)).checked(on).on_click(move |_, _, cx| {
                        let program = f.program.clone();
                        // The first is run without being chosen, as is one that comes to be the first.
                        if first {
                            update(cx, |s| s.navigation.tune(known.language(), |t| t.program = None));
                        } else {
                            pane.update(cx, |this, cx| this.choose(known, program, cx)).ok();
                        }
                    })
                };
                let menu = programs.iter().fold(menu, |menu, f| menu.item(item(f)));
                let version = newest.map(|v| format!(" {v}")).unwrap_or_default();
                let install = PopupMenuItem::new(format!("Install {}{version}{}", known.name(), download(known))).disabled(installing).on_click(move |_, _, cx| servers::install(known, cx));
                let menu = if programs.iter().any(|f| f.ours.is_some()) { menu } else { menu.item(install) };
                let pane = pane.clone();
                menu.separator().item(PopupMenuItem::new("Choose…").on_click(move |_, window, cx| {
                    pane.update(cx, |_, cx| Self::pick_program(window, cx, move |this, path, _, cx| this.choose(known, path, cx))).ok();
                }))
            })
            .into_any_element()
    }

    fn typescript(&self, s: &Navigation, cx: &Context<Self>) -> Row {
        Row {
            id: Navigation::TYPESCRIPT.into(),
            name: Navigation::TYPESCRIPT.into(),
            title: "TypeScript, JavaScript".into(),
            file: "a.ts".into(),
            about: line("Built in".into(), None, self.runs(None)),
            failed: false,
            action: None,
            on: Some(s.is_on(Navigation::TYPESCRIPT)),
            language: Navigation::TYPESCRIPT.into(),
            details: vec![("Status", self.status(None, Navigation::TYPESCRIPT, cx))],
        }
    }

    /// A language the app knows: its server, and what can be done about it.
    fn known(&self, tuning: &Tuning, s: &Navigation, window: &Window, cx: &Context<Self>) -> Row {
        let (known, language) = (tuning.known, tuning.known.language());
        let state = servers::state(known, cx);
        let newest = servers::newest(known, cx);
        let error = tuning.error.clone().or_else(|| servers::failure(known, cx));
        let about = match &state {
            _ if error.is_some() => error.clone().unwrap_or_default().into_any_element(),
            State::Ready(f) => line(known.name().into(), Some(&f.version), self.runs(Some(language))),
            State::Unknown => line(known.name().into(), None, None),
            _ => div().flex().child(line(known.name().into(), newest, None)).child(" · Not installed").into_any_element(),
        };
        let act = |id: &str, label: String| {
            let id = format!("{id}-{language}");
            text_button(SharedString::from(id.clone()), label).debug_selector(move || id.clone()).on_click(move |_: &ClickEvent, _, cx| {
                update(cx, |s| s.navigation.turn(language, true));
                servers::install(known, cx);
            })
        };
        let action = match &state {
            _ if servers::installing(known, cx) => Some(div().flex().items_center().gap(px(8.)).text_size(tx(TEXT)).whitespace_nowrap().child(spinner()).child("Installing…").into_any_element()),
            _ if servers::removing(known, cx) => Some(div().text_size(tx(TEXT)).child(busy(format!("uninstalling-{language}"), "Uninstalling…")).into_any_element()),
            State::Unknown => Some(div().text_size(tx(TEXT)).child(busy(format!("looking-{language}"), "Loading…")).into_any_element()),
            State::Missing | State::Installing => Some(act("install", format!("Install{}", download(known))).into_any_element()),
            State::Failed(_) => Some(act("install", "Try Again".into()).into_any_element()),
            State::Ready(_) => servers::update_for(known, cx).map(|v| act("update", "Update".into()).tip(format!("To {v}")).into_any_element()),
        };
        let typed = |input: &Entity<InputState>| crate::ui::text_field(input, window, cx).w_full().into_any_element();
        let mut details = vec![("Program", self.program_picker(known, cx)), ("Arguments", typed(&tuning.args)), ("Settings", typed(&tuning.settings)), ("Status", self.status(Some(language), language, cx))];
        details.push(self.build_output(language, known.name().into(), language, cx));
        if servers::programs(known, cx).iter().any(|f| f.ours.is_some()) && !servers::installing(known, cx) && !servers::removing(known, cx) {
            let uninstall = remove_button(format!("uninstall-{language}"), "Uninstall").on_click(move |_: &ClickEvent, _, cx| servers::uninstall(known, cx));
            details.push(("", div().flex().child(uninstall).into_any_element()));
        }
        Row {
            id: language.into(),
            name: language.into(),
            title: known.title().into(),
            file: known.file().into(),
            about,
            failed: error.is_some(),
            action,
            on: Some(s.is_on(language)),
            language: language.into(),
            details,
        }
    }

    /// One of the user's servers, with its fields.
    fn own(&self, ix: usize, s: &Navigation, window: &Window, cx: &Context<Self>) -> Row {
        let form = &self.forms[ix];
        let typed = text(&form.language, cx).to_lowercase();
        let language = form.saved.as_ref().map(|s| s.language.clone());
        let program = form.program(cx);
        let about = match &form.error {
            Some(e) => e.clone().into_any_element(),
            None if program.is_empty() => "No program yet".into_any_element(),
            None => line(program.clone().into(), None, language.as_deref().and_then(|l| self.runs(Some(l)))),
        };
        let field = |input: &Entity<InputState>| crate::ui::text_field(input, window, cx).flex_1().min_w_0();
        let whole = |input: &Entity<InputState>| div().flex().child(field(input)).into_any_element();
        let choose = format!("choose-{ix}");
        let pick = text_button(SharedString::from(choose.clone()), "Choose…").debug_selector(move || choose.clone()).on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
            Self::pick_program(window, cx, move |this, path, window, cx| {
                let Some(form) = this.forms.get(ix) else { return };
                form.command.update(cx, |i, cx| i.set_value(path.display().to_string(), window, cx));
                this.save(cx);
            });
        }));
        let mut details = Vec::new();
        if form.new {
            details.push(("Language", whole(&form.language)));
        }
        details.extend([
            ("Extensions", whole(&form.extensions)),
            ("Program", div().flex().items_center().gap(px(8.)).child(field(&form.command)).child(pick).into_any_element()),
            ("Arguments", whole(&form.args)),
            ("Settings", whole(&form.settings)),
        ]);
        if let Some(language) = &language {
            details.push(("Status", self.status(Some(language), &format!("own-{ix}"), cx)));
            details.push(self.build_output(language, program, &format!("own-{ix}"), cx));
        }
        let remove = remove_button(format!("remove-server-{ix}"), "Remove").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.remove(ix, cx)));
        details.push(("", div().flex().child(remove).into_any_element()));
        let extension = text(&form.extensions, cx).split([',', ' ']).next().unwrap_or_default().trim_start_matches('.').to_owned();
        Row {
            id: form.row(),
            name: format!("own-{ix}"),
            title: if typed.is_empty() { "New language".into() } else { title(&typed) },
            file: format!("a.{extension}"),
            about,
            failed: form.error.is_some(),
            action: None,
            on: language.as_ref().map(|l| s.is_on(l)),
            language: language.unwrap_or_default(),
            details,
        }
    }

    /// A language: its name over a few words, what can be done, and its details if they are open.
    fn render_row(&self, row: Row, program: Option<String>, cx: &Context<Self>) -> AnyElement {
        let open = self.open.contains(&row.id);
        let toggle = |id: &str| (SharedString::from(format!("{id}-{}", row.name)), row.id.clone(), program.clone());
        let color = crate::file_mark::language(&row.file).map_or_else(|| GLYPH.hex(), crate::file_mark::Language::color);
        let faded = row.on == Some(false);
        let (id, of, program_of) = toggle("open");
        let name = div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .when(faded, |d| d.opacity(0.55))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(&of, program_of.clone(), cx)))
            .child(app_icon(crate::file_mark::mark(&row.file)).size(px(20.)).flex_none().text_color(c(color)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .whitespace_nowrap()
                    .child(div().text_size(tx(TEXT)).overflow_hidden().text_ellipsis().child(row.title))
                    .child(
                        div()
                            .h(px(ux(18.)))
                            .line_height(px(ux(18.)))
                            .text_size(tx(SECONDARY))
                            .text_color(c(if row.failed { FG_DEL } else { FG_DIM }))
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(row.about),
                    ),
            );
        let on = row.on.map(|on| {
            let language = row.language;
            switch(format!("language-{}", row.name), on, true, move |cx| update(cx, |s| s.navigation.turn(&language, !on)))
        });
        let (id, of, program_of) = toggle("details");
        let selector = id.to_string();
        let arrow = icon_button(id, Icon::new(if open { IconName::ChevronDown } else { IconName::ChevronRight }))
            .debug_selector(move || selector.clone())
            .ml(px(-4.))
            .mr(px(-7.))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(&of, program_of.clone(), cx)));
        let head = div().h(px(ux(56.))).flex().items_center().gap(px(10.)).child(name).children(row.action).children(on).child(arrow);
        let detail = |(label, value): (&'static str, AnyElement)| {
            div()
                .min_h(px(CONTROL_H))
                .flex()
                .items_center()
                .text_size(tx(TEXT))
                .child(div().w(px(ux(DETAIL_W))).flex_none().text_color(c(FG_DIM)).child(label))
                .child(div().flex_1().min_w_0().child(value))
        };
        let details = open.then(|| div().pt(px(2.)).pb(px(14.)).pl(px(32.)).flex().flex_col().gap(px(8.)).children(row.details.into_iter().map(detail)));
        div().child(head).children(details).into_any_element()
    }

    /// The languages to add: servers that are known to answer well, then any other.
    fn add_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let pane = cx.weak_entity();
        let there: Vec<String> = self.forms.iter().map(|f| text(&f.language, cx).to_lowercase()).collect();
        let button = quiet_button("add-language", Icon::new(IconName::Plus).size(px(14.))).debug_selector(|| "add-language".into()).child("Add language…");
        MenuButton::new(button, "").dropdown_menu_with_anchor(Anchor::TopLeft, move |menu: PopupMenu, _, _| {
            let add = |offer: Option<Offer>| {
                let pane = pane.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    pane.update(cx, |this, cx| this.add(offer, window, cx)).ok();
                }
            };
            let offers: Vec<Offer> = OFFERS.into_iter().filter(|o| !there.contains(&o.server(&PathBuf::new()).language)).collect();
            let any = !offers.is_empty();
            let menu = offers.into_iter().fold(menu, |menu, o| {
                let found = dv_navigation::executable(o.name).map_or_else(|| "Not found".to_owned(), |p| display_path(&p));
                menu.item(PopupMenuItem::element(move |_, _| offered(&o, &found)).on_click(add(Some(o))))
            });
            menu.when(any, |m| m.separator()).item(PopupMenuItem::new("Other…").on_click(add(None)))
        })
    }

    /// Those the app knows, by their names, and those that something was said of.
    fn repositories(&self, s: &Navigation, cx: &App) -> Vec<(SharedString, Repository)> {
        let mut all: Vec<(SharedString, Repository)> = Vec::new();
        if let Some(workspace) = self.workspace.upgrade() {
            let known = workspace.read(cx).repos.iter().filter_map(|r| {
                let info = r.info.as_ref()?;
                Some((r.name.clone(), Repository { path: info.main_root.clone(), identity: info.identity.clone()? }))
            });
            all.extend(known);
        }
        for p in &s.repositories {
            if all.iter().all(|(_, r)| r.path != p.repository.path) {
                all.push((folder(&p.repository.path).into(), p.repository.clone()));
            }
        }
        all
    }

    fn render_repositories(&self, s: &Navigation, cx: &Context<Self>) -> gpui::Div {
        let all = self.repositories(s, cx);
        let refuse = s.refuse_new;
        let new = |label: &'static str, never: bool| {
            let known: Vec<Repository> = all.iter().map(|(_, r)| r.clone()).collect();
            let id = format!("new-{}", label.to_lowercase());
            segment(SharedString::from(id.clone()), label, refuse == never, true).debug_selector(move || id.clone()).on_click(move |_: &ClickEvent, _, cx| {
                update(cx, |s| {
                    // Those that are there already stay as they are.
                    for r in &known {
                        let run = s.navigation.run_in(r);
                        s.navigation.set_run(r, run);
                    }
                    s.navigation.refuse_new = never;
                });
            })
        };
        let mut rows = vec![row("New repositories", segments().child(new("Ask", false)).child(new("Never", true))).into_any_element()];
        rows.extend(all.iter().enumerate().map(|(i, (name, repository))| {
            let now = s.run_in(repository);
            let choice = |label: &'static str, run: Run| {
                let (id, repository) = (format!("{}-{i}", label.to_lowercase()), repository.clone());
                segment(SharedString::from(id.clone()), label, now == run, true)
                    .debug_selector(move || id.clone())
                    .on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.navigation.set_run(&repository, run)))
            };
            div()
                .min_h(px(ux(44.)))
                .flex()
                .items_center()
                .gap(px(14.))
                .whitespace_nowrap()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .child(div().flex_none().text_size(tx(TEXT)).child(name.clone()))
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(display_path(&repository.path))),
                )
                .child(segments().flex_none().child(choice("Ask", Run::Ask)).child(choice("Allow", Run::Allow)).child(choice("Never", Run::Never)))
                .into_any_element()
        }));
        let add = quiet_button("settings-add-repository", Icon::new(IconName::Plus).size(px(14.))).child("Add repository…").on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.workspace.update(cx, |w, cx| w.prompt_add_repo(window, cx)).ok();
        }));
        div()
            .child(part("Repositories").child(div().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child("Servers run their build scripts and macros.")))
            .child(card(rows))
            .child(under(add))
    }
}

/// The name of a folder.
fn folder(path: &std::path::Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// What installing a server takes: ` · 15 MB`.
fn download(known: Known) -> String {
    known.download_size().map(|mb| format!(" · {mb} MB")).unwrap_or_default()
}

/// A server and its version, and where it runs.
fn line(name: SharedString, version: Option<&str>, runs: Option<&Running>) -> AnyElement {
    let version = version.map(|v| format!(" {}", v.trim_start_matches('v'))).unwrap_or_default();
    let mono = name != "Built in";
    let runs = runs.map(|r| format!(" · Running in {}", folder(&r.root)));
    let part = || div().min_w_0().overflow_hidden().text_ellipsis();
    div().flex().child(part().when(mono, |d| d.font_family(mono_font())).child(format!("{name}{version}"))).children(runs.map(|r| part().child(r))).into_any_element()
}

/// What a detail says, before what can be done about it.
fn says(text: impl Into<SharedString>) -> gpui::Div {
    div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(text.into())
}

fn remove_button(id: String, label: &'static str) -> gpui::Stateful<gpui::Div> {
    // Its icon under the text over it.
    quiet_button(SharedString::from(id.clone()), app_icon("trash").size(px(14.))).debug_selector(move || id.clone()).ml(px(-13.)).child(label)
}

/// Over a card within the section.
fn part(title: &'static str) -> gpui::Div {
    div().pt(px(22.)).pb(px(8.)).px(px(4.)).flex().flex_col().gap(px(2.)).child(div().text_size(tx(TEXT)).font_weight(FontWeight::SEMIBOLD).child(title))
}

/// Under a card: what adds to it.
fn under(button: impl IntoElement) -> gpui::Div {
    div().pt(px(8.)).pl(px(2.)).flex().child(button)
}

/// A language in the menu: its glyph and name, and where its server is.
fn offered(offer: &Offer, found: &str) -> gpui::Div {
    let file = format!("a.{}", offer.server(&PathBuf::new()).extensions[0]);
    div()
        .w(px(ux(360.)))
        .flex()
        .items_center()
        .gap(px(9.))
        .whitespace_nowrap()
        .child(crate::file_mark::glyph(&file))
        .child(div().flex_1().child(offer.title))
        .child(div().min_w_0().overflow_hidden().text_ellipsis().text_size(tx(SECONDARY)).text_color(c(FG_DIM)).child(found.to_owned()))
}

impl Render for Pane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = settings(cx).navigation;
        let when = |id: &'static str, label: SharedString, d: Definitions| {
            segment(id, label, s.definitions == d, true).debug_selector(move || id.into()).on_click(move |_: &ClickEvent, _, cx| update(cx, |s| s.navigation.definitions = d))
        };
        let command = format!("With {}", crate::system::keys().written("⌘")).into();
        let definitions = segments().child(when("definitions-hover", "On hover".into(), Definitions::Hover)).child(when("definitions-command", command, Definitions::Command)).child(when("definitions-never", "Off".into(), Definitions::Never));
        let mut languages = vec![self.render_row(self.typescript(&s, cx), None, cx)];
        languages.extend(self.known.iter().map(|t| self.render_row(self.known(t, &s, window, cx), Some(t.known.name().into()), cx)));
        languages.extend((0..self.forms.len()).map(|i| self.render_row(self.own(i, &s, window, cx), Some(self.forms[i].program(cx)), cx)));
        div()
            .flex()
            .flex_col()
            .child(card([row("Definition card", definitions).into_any_element()]))
            .child(part("Languages"))
            .child(card(languages))
            .child(under(self.add_menu(cx)))
            .child(self.render_repositories(&s, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_an_object_or_nothing() {
        assert_eq!(read_settings("  "), Ok(serde_json::Value::Null));
        let object = read_settings(r#"{"a": {"b": 1}}"#).unwrap();
        assert_eq!(read_settings(&write_settings(&object)), Ok(object));
        for bad in ["[1]", "true", "{", "null"] {
            assert!(read_settings(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn arguments_keep_quotes_and_backslashes() {
        let args = ["--config", r#"{"name":"O'Reilly"}"#, r#"a'\"b\\"#, "", "two words", "a\\b"].map(str::to_owned);
        assert_eq!(split_args(&join_args(&args)), args);
        assert_eq!(split_args(r#""a\"b" "c\\d" "e\f""#), ["a\"b", "c\\d", "e\\f"]);
    }

    #[test]
    fn arguments_are_split_at_spaces_outside_quotes() {
        let split = |s: &str| split_args(s);
        assert_eq!(split("  --stdio  -v "), ["--stdio", "-v"]);
        assert_eq!(split("--log 'a b' \"c's\" x''"), ["--log", "a b", "c's", "x"]);
        assert_eq!(split("''"), [""]);
        assert!(split("  ").is_empty());
        for args in [vec!["--stdio".to_owned()], vec!["a b".into(), "c's".into(), String::new()]] {
            assert_eq!(split(&join_args(&args)), args);
        }
    }
}
