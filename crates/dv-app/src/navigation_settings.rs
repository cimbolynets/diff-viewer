//! The settings of code navigation: the languages, the servers they are asked of, and the
//! repositories that those may run in.

use crate::beside::spinner;
use crate::language_servers::{self as servers, State};
use crate::navigation::title;
use crate::persist::{Navigation, Settings};
use crate::review::app_icon;
use crate::settings::{section, settings, toggle, update};
use crate::theme::*;
use crate::ui::{TipExt, text_button};
use crate::workspace::display_path;
use dv_navigation::Server;
use dv_navigation::servers::Known;
use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Icon, IconName};

/// A server of the user's, as it is typed.
struct Form {
    language: Entity<InputState>,
    extensions: Entity<InputState>,
    command: Entity<InputState>,
    args: Entity<InputState>,
    /// Added just now: its language is asked for.
    new: bool,
    /// What is in effect, if it was ever complete.
    saved: Option<Server>,
    /// What is wrong with it, once something was typed.
    error: Option<SharedString>,
    _subs: Vec<Subscription>,
}

pub struct Pane {
    forms: Vec<Form>,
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

impl Form {
    fn new(server: Option<Server>, window: &mut Window, cx: &mut Context<Pane>) -> Form {
        let of = |f: fn(&Server) -> String| server.as_ref().map(f).unwrap_or_default();
        let values = [of(|s| s.language.clone()), of(|s| s.extensions.join(", ")), of(|s| s.command.clone()), of(|s| join_args(&s.args))];
        let hints = ["zig", "zig, zon", "/opt/homebrew/bin/zls", "none"];
        let mut subs = Vec::new();
        let mut inputs = values.into_iter().zip(hints).map(|(value, hint)| {
            let input = cx.new(|cx| {
                let mut s = InputState::new(window, cx).placeholder(hint);
                s.set_value(value, window, cx);
                s
            });
            subs.push(cx.subscribe(&input, |this: &mut Pane, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.save(cx);
                }
            }));
            input
        });
        let mut next = || inputs.next().expect("one for each value");
        let (language, extensions, command, args) = (next(), next(), next(), next());
        drop(inputs);
        Form { language, extensions, command, args, new: server.is_none(), saved: server, error: None, _subs: subs }
    }

    /// What is typed, if it is complete, or what is wrong with it.
    fn read(&self, cx: &gpui::App) -> Result<Server, SharedString> {
        let text = |i: &Entity<InputState>| i.read(cx).value().trim().to_owned();
        let extensions = text(&self.extensions).split([',', ' ']).map(|e| e.trim().trim_start_matches('.').to_owned()).filter(|e| !e.is_empty()).collect();
        let server = Server {
            language: text(&self.language).to_lowercase(),
            extensions,
            command: text(&self.command),
            args: split_args(&text(&self.args)),
            // Those can be in the settings' file.
            settings: self.saved.as_ref().map(|s| s.settings.clone()).unwrap_or_default(),
            project_files: self.saved.as_ref().map(|s| s.project_files.clone()).unwrap_or_default(),
        };
        server.validate().map_err(|e| SharedString::from(format!("{e:#}")))?;
        if dv_navigation::executable(&server.command).is_none() {
            return Err(format!("{} not found", server.command).into());
        }
        Ok(server)
    }
}

impl Pane {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Pane {
        // One may have been installed since they were looked for.
        servers::look_again(cx);
        let mut pane = Pane { forms: Vec::new() };
        for server in settings(cx).navigation.servers {
            pane.forms.push(Form::new(Some(server), window, cx));
        }
        for form in &mut pane.forms {
            form.error = form.read(cx).err();
        }
        cx.observe_global::<Settings>(|_, cx| cx.notify()).detach();
        cx.observe_global::<servers::Servers>(|_, cx| cx.notify()).detach();
        pane
    }

    /// Keeps the servers that are complete; one that isn't any more stays as it was.
    fn save(&mut self, cx: &mut Context<Self>) {
        for form in &mut self.forms {
            match form.read(cx) {
                Ok(server) => (form.saved, form.error) = (Some(server), None),
                // Not while it is still being filled in.
                Err(e) => form.error = (form.saved.is_some() || !form.command.read(cx).value().trim().is_empty()).then_some(e),
            }
        }
        let all: Vec<Server> = self.forms.iter().filter_map(|f| f.saved.clone()).collect();
        update(cx, |s| s.navigation.servers = all);
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = Form::new(None, window, cx);
        form.language.update(cx, |s, cx| s.focus(window, cx));
        self.forms.push(form);
        cx.notify();
    }

    fn remove(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.forms.remove(ix);
        self.save(cx);
    }

    /// A language the app knows: its server, and what can be done about it.
    fn render_known(&self, known: Known, s: &Navigation, cx: &mut Context<Self>) -> gpui::Div {
        let state = servers::state(known, cx);
        let mono = |text: String| div().flex_none().font_family(MONO_FONT).text_size(tx(11.5)).child(text);
        let note = match &state {
            State::Ready(f) => {
                let place = match f.ours {
                    Some(bytes) => format!("{} MB", (bytes as f64 / 1e6).round().max(1.)),
                    None => f.program.parent().map(display_path).unwrap_or_default(),
                };
                div().flex().items_center().child(mono(format!("{} {}", known.name(), f.version))).child(format!(" · {place}"))
            }
            State::Failed(e) => div().text_color(c(FG_DEL)).child(e.clone()),
            State::Missing | State::Installing => {
                let version = known.offers().map(|v| format!(" {v}")).unwrap_or_default();
                div().flex().items_center().child(mono(format!("{}{version}", known.name()))).child(" · Not installed")
            }
            State::Unknown => div().child(mono(known.name().to_owned())),
        };
        let language = known.language();
        let on = s.is_on(language);
        let control = match &state {
            State::Unknown => div(),
            State::Installing => div().flex().items_center().gap(px(8.)).text_size(tx(12.5)).child(spinner()).child("Installing…"),
            State::Missing | State::Failed(_) => {
                let size = known.download_size().map(|mb| format!(" · {mb} MB")).unwrap_or_default();
                let label = if matches!(state, State::Missing) { format!("Install{size}") } else { "Try Again".to_owned() };
                let id = format!("install-{language}");
                div().child(text_button(SharedString::from(id.clone()), label).debug_selector(move || id.clone()).on_click(move |_: &ClickEvent, _, cx| {
                    update(cx, |s| s.navigation.turn(language, true));
                    servers::install(known, cx);
                }))
            }
            State::Ready(f) => div()
                .flex()
                .items_center()
                .gap(px(12.))
                .when(f.ours.is_some(), |d| d.child(remove_button(format!("uninstall-{language}"), "Uninstall").on_click(move |_: &ClickEvent, _, cx| servers::uninstall(known, cx))))
                .child(toggle(format!("language-{language}"), on, move |cx| update(cx, |s| s.navigation.turn(language, !on)))),
        };
        entry(known.title().into(), Some(note.into_any_element()), control)
    }

    /// One of the user's servers, with its fields.
    fn render_form(&self, ix: usize, s: &Navigation, cx: &mut Context<Self>) -> impl IntoElement {
        let form = &self.forms[ix];
        let typed = form.language.read(cx).value().trim().to_lowercase();
        let name = if typed.is_empty() { "New language server".into() } else { title(&typed) };
        let language = form.saved.as_ref().map(|s| s.language.clone());
        let control = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .children(form.error.clone().map(|e| div().text_size(tx(12.)).text_color(c(FG_DEL)).child(e)))
            .child(remove_button(format!("remove-server-{ix}"), "Remove").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.remove(ix, cx))))
            .when_some(language, |d, language| {
                let on = s.is_on(&language);
                d.child(toggle(format!("server-{ix}"), on, move |cx| update(cx, |s| s.navigation.turn(&language, !on))))
            });
        let field = |label: &'static str, input: &Entity<InputState>| {
            div()
                .pb(px(8.))
                .flex()
                .items_center()
                .child(div().w(px(ux(118.))).flex_none().text_size(tx(12.5)).text_color(c(FG_DIM)).child(label))
                .child(div().flex_1().min_w_0().font_family(MONO_FONT).child(Input::new(input)))
        };
        div()
            .border_b_1()
            .border_color(ca(HAIRLINE))
            .pb(px(8.))
            .child(entry(name, None, control).border_0())
            .when(form.new, |d| d.child(field("Language", &form.language)))
            .child(field("Extensions", &form.extensions))
            .child(field("Command", &form.command))
            .child(field("Arguments", &form.args))
    }
}

/// A language: its name over a few words, and the control at the right.
fn entry(name: SharedString, note: Option<AnyElement>, control: impl IntoElement) -> gpui::Div {
    div()
        .h(px(ux(54.)))
        .flex()
        .items_center()
        .gap(px(16.))
        .border_b_1()
        .border_color(ca(HAIRLINE))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .whitespace_nowrap()
                .overflow_hidden()
                .child(div().text_size(tx(13.)).child(name))
                .children(note.map(|n| div().h(px(ux(18.))).line_height(px(ux(18.))).text_size(tx(12.)).text_color(c(FG_DIM)).overflow_hidden().text_ellipsis().child(n))),
        )
        .child(control)
}

fn small_button(id: String, icon: Icon, tip: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id.clone())
        .size(px(26.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_color(c(FG_MUTED))
        .cursor_pointer()
        .hover(|s| s.bg(ca(HOVER_STRONG)))
        .child(icon)
        .tip(tip)
}

fn remove_button(id: String, tip: &'static str) -> gpui::Stateful<gpui::Div> {
    small_button(id, app_icon("trash").size(px(15.)), tip)
}

impl Render for Pane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = settings(cx).navigation;
        let typescript = s.is_on(Navigation::TYPESCRIPT);
        let known: Vec<_> = Known::ALL.into_iter().map(|k| self.render_known(k, &s, cx)).collect();
        let forms: Vec<_> = (0..self.forms.len()).map(|i| self.render_form(i, &s, cx).into_any_element()).collect();
        let allowed: Vec<_> = s.allowed.iter().enumerate().map(|(i, r)| {
            let name = r.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let gone = r.clone();
            div()
                .h(px(ux(40.)))
                .flex()
                .items_center()
                .gap(px(10.))
                .border_b_1()
                .border_color(ca(HAIRLINE))
                .whitespace_nowrap()
                .child(div().flex_none().text_size(tx(13.)).child(name))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().text_size(tx(12.)).text_color(c(FG_DIM)).child(display_path(&r.path)))
                .child(small_button(format!("disallow-{i}"), Icon::new(IconName::Close).size(px(13.)), "Remove").on_click(move |_: &ClickEvent, _, cx| {
                    update(cx, |s| s.navigation.allowed.retain(|r| *r != gone))
                }))
        }).collect();
        div()
            .flex()
            .flex_col()
            .child(section("LANGUAGES"))
            .child(entry(
                "TypeScript, JavaScript".into(),
                Some("Built in".into_any_element()),
                toggle("language-typescript", typescript, move |cx| update(cx, |s| s.navigation.turn(Navigation::TYPESCRIPT, !typescript))),
            ))
            .children(known)
            .children(forms)
            .child(
                div()
                    .id("add-server")
                    .debug_selector(|| "add-server".into())
                    .mt(px(8.))
                    .ml(px(-8.))
                    .px(px(8.))
                    .h(px(ux(32.)))
                    .self_start()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .hover(|s| s.bg(ca(HOVER)))
                    .text_size(tx(13.))
                    .cursor_pointer()
                    .child(Icon::new(IconName::Plus).size(px(14.)))
                    .child("Add language server…")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add(window, cx))),
            )
            .when(!allowed.is_empty(), |d| {
                d.child(section("ALLOWED REPOSITORIES").pb(px(2.)))
                    .child(div().pb(px(4.)).text_size(tx(12.)).text_color(c(FG_DIM)).child("Servers run their build scripts and macros."))
                    .children(allowed)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
