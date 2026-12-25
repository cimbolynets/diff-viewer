//! `dv`'s command line, parsed without side effects.

use crate::request::{Compare, OpenRequest, parse_preset, preset_list};
use crate::{Env, GUI_REQUEST_ENV};
use dv_core::compare::{Preset, Subject};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

/// A parsed command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Become the app with this request (`DV_GUI_REQUEST`, or a Finder/launchd launch).
    Gui(OpenRequest),
    /// `dv [PATH]`, `dv open`.
    Open(OpenArgs),
    Info(InfoArgs),
    Files(FilesArgs),
    Diff(DiffArgs),
    Search(SearchArgs),
    Log(LogArgs),
    Comments(CommentsArgs),
    Comment(CommentArgs),
    Reply(AnswerArgs),
    Resolve(AnswerArgs),
    Agents(AgentsArgs),
    Update,
    /// `dv help`, or a command's.
    Help(Option<Name>),
    Version,
}

/// Compare options as given; [`CompareOpts::compare`] turns them into a [`Compare`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompareOpts {
    pub preset: Option<Preset>,
    pub base: Option<String>,
    pub target: Option<String>,
    /// `--worktree`: the working tree is the target.
    pub worktree: bool,
    pub direct: bool,
    pub wip: bool,
    pub swap: bool,
    pub branch: Option<String>,
}

impl CompareOpts {
    /// The comparison these options ask for on `subject`: Default without options, a
    /// range with `--base`, else a preset (the subject's default one unless `--preset`).
    pub fn compare(&self, subject: &Subject) -> Compare {
        if let Some(base) = &self.base {
            let target = match (&self.target, self.worktree) {
                (_, true) => None,
                (Some(t), false) => Some(t.clone()),
                (None, false) => Some(subject.revs.branch.clone()),
            };
            return Compare::Range { base: base.clone(), target, direct: self.direct };
        }
        if self.preset.is_none() && !self.direct && !self.wip && !self.swap {
            return Compare::Default;
        }
        Compare::Preset {
            preset: self.preset.or_else(|| subject.default_preset()).unwrap_or(Preset::Uncommitted),
            direct: self.direct,
            wip: self.wip,
            swapped: self.swap,
        }
    }

    /// Rejects combinations that can't mean anything.
    fn check(&self) -> Result<(), String> {
        let range = self.base.is_some();
        let conflict = if self.preset.is_some() && (range || self.target.is_some() || self.worktree) {
            "--preset conflicts with --base/--target/--worktree"
        } else if !range && self.target.is_some() {
            "--target needs --base"
        } else if !range && self.worktree {
            "--worktree needs --base"
        } else if self.target.is_some() && self.worktree {
            "--target conflicts with --worktree"
        } else if range && self.wip {
            "--wip applies to presets; with --base use --worktree"
        } else if range && self.swap {
            "--swap applies to presets; with --base give the refs the other way round"
        } else if self.wip && self.swap {
            "--wip conflicts with --swap"
        } else {
            return Ok(());
        };
        Err(conflict.to_owned())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenArgs {
    pub path: Option<PathBuf>,
    pub compare: CompareOpts,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub new_tab: bool,
    /// Run the app in this process instead of handing the request over.
    pub foreground: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InfoArgs {
    pub path: Option<PathBuf>,
    pub branch: Option<String>,
    pub json: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilesArgs {
    pub path: Option<PathBuf>,
    pub compare: CompareOpts,
    pub json: bool,
}

/// `dv log`: the comparison's commits.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogArgs {
    pub path: Option<PathBuf>,
    pub compare: CompareOpts,
    pub json: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffArgs {
    pub path: Option<PathBuf>,
    pub compare: CompareOpts,
    /// Only these files (repository-relative paths or directories).
    pub files: Vec<String>,
    pub json: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchArgs {
    pub query: String,
    pub path: Option<PathBuf>,
    pub compare: CompareOpts,
    pub regex: bool,
    pub case_sensitive: bool,
    pub json: bool,
}

/// `dv comments`: the branch's review comments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommentsArgs {
    /// Only these, by their numbers.
    pub ids: Vec<u32>,
    pub path: Option<PathBuf>,
    pub branch: Option<String>,
    /// Resolved ones too.
    pub all: bool,
    /// Those too that agents began, and the user hasn't answered.
    pub agents: bool,
    pub json: bool,
}

/// `dv comment`: one an agent begins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommentArgs {
    pub file: String,
    /// Its first and last line.
    pub lines: (u32, u32),
    pub text: String,
    /// The name to write as.
    pub name: Option<String>,
    /// Lines of the old side: removed ones.
    pub old: bool,
    /// Which branch, and with `old` the comparison whose old side is meant.
    pub compare: CompareOpts,
}

/// `dv reply` and `dv resolve`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnswerArgs {
    /// The comment's number.
    pub id: u32,
    pub text: String,
    /// The name to write as.
    pub name: Option<String>,
}

/// `dv agents`: those who answer comments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentsArgs {
    List { json: bool },
    /// Registers one, or changes it.
    Add { name: String, avatar: Option<PathBuf> },
    Remove { name: String },
}

/// A command line `dv` can't run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    /// The command, for a usage error (exit 2); None for other errors (exit 1).
    pub usage: Option<Name>,
}

/// Parses `args` (without `argv[0]`). A leading `-psn_*` (old Finder launches) is ignored.
/// With no arguments: `DV_GUI_REQUEST` → Gui(that request); stdin not a terminal and
/// started by launchd (Finder, Dock, `open`) → Gui(default); else open the current directory.
pub fn parse(args: Vec<OsString>, env: &Env) -> Result<Command, ParseError> {
    let skip = usize::from(args.first().is_some_and(|a| is_psn(a)));
    let mut args: Vec<OsString> = args.into_iter().skip(skip).collect();
    if args.is_empty() {
        if let Some(req) = &env.gui_request {
            return serde_json::from_slice(req.as_bytes())
                .map(Command::Gui)
                .map_err(|e| ParseError { message: format!("invalid {GUI_REQUEST_ENV}: {e}"), usage: None });
        }
        if !env.stdin_is_terminal && env.parent_is_launchd {
            return Ok(Command::Gui(OpenRequest::default()));
        }
        return Ok(Command::Open(OpenArgs::default()));
    }
    let mut foreground = false;
    let mut globals = 0;
    for a in &args {
        match a.to_str() {
            Some("--foreground") => foreground = true,
            Some("-h" | "--help") => return Ok(Command::Help(None)),
            Some("-V" | "--version") => return Ok(Command::Version),
            _ => break,
        }
        globals += 1;
    }
    let mut rest = args.split_off(globals);
    let first = rest.first().and_then(|a| a.to_str());
    if first == Some("help") {
        let of = rest.get(1).map(|a| a.to_string_lossy());
        return match of.as_deref().map(|of| Name::of(of).ok_or(of)).transpose() {
            Ok(of) => Ok(Command::Help(of)),
            Err(of) => Err(ParseError { message: format!("no command {of} (see dv help)"), usage: None }),
        };
    }
    // `dv [PATH] [options]` without one.
    let name = match first.and_then(Name::of) {
        Some(name) => {
            rest.remove(0);
            name
        }
        None => Name::Open,
    };
    let usage = Some(name);
    if foreground && name != Name::Open {
        return Err(ParseError { message: "--foreground only applies to open".into(), usage });
    }
    parse_command(name, rest, foreground).map_err(|message| ParseError { message, usage })
}

/// `-psn_0_1234567`: the process serial number old macOS passes to apps it launches.
fn is_psn(arg: &OsStr) -> bool {
    let Some(rest) = arg.as_bytes().strip_prefix(b"-psn_") else { return false };
    let mut parts = rest.split(|&b| b == b'_');
    parts.clone().count() == 2 && parts.all(|p| !p.is_empty() && p.iter().all(u8::is_ascii_digit))
}

/// A command, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Name {
    Open,
    Info,
    Files,
    Diff,
    Search,
    Log,
    Comments,
    Comment,
    Reply,
    Resolve,
    Agents,
    Update,
}

fn parse_command(name: Name, args: Vec<OsString>, mut foreground: bool) -> Result<Command, String> {
    let mut lx = Lexer { args: args.into_iter(), inline: None, last: String::new(), only_values: false };
    let mut positionals: Vec<OsString> = Vec::new();
    let mut cmp = CompareOpts::default();
    let (mut file, mut line, mut new_tab) = (None, None, false);
    let mut files = Vec::new();
    let (mut json, mut regex, mut case_sensitive) = (false, false, false);
    let (mut all, mut agents, mut old, mut author, mut avatar) = (false, false, false, None, None);
    while let Some(arg) = lx.next()? {
        let opt = match arg {
            Arg::Value(v) => {
                positionals.push(v);
                continue;
            }
            Arg::Short('h') => return Ok(Command::Help(Some(name))),
            Arg::Short('V') => return Ok(Command::Version),
            Arg::Short(c) => return Err(format!("unknown option -{c}")),
            Arg::Long(o) => o,
        };
        match (name, opt.as_str()) {
            (_, "help") => return Ok(Command::Help(Some(name))),
            (_, "version") => return Ok(Command::Version),
            (Name::Info | Name::Files | Name::Diff | Name::Search | Name::Log | Name::Comments | Name::Agents, "json") => json = true,
            (Name::Info | Name::Comments | Name::Comment, "branch") => set_once(&mut cmp.branch, lx.string()?, "--branch")?,
            (Name::Comments, "all") => all = true,
            (Name::Comments, "agents") => agents = true,
            (Name::Comment, "old") => old = true,
            (Name::Comment | Name::Reply | Name::Resolve, "as") => set_once(&mut author, lx.string()?, "--as")?,
            (Name::Agents, "avatar") => set_once(&mut avatar, PathBuf::from(lx.value()?), "--avatar")?,
            (Name::Info | Name::Comments | Name::Reply | Name::Resolve | Name::Agents | Name::Update, _) => return Err(format!("unknown option --{opt}")),
            (Name::Open, "foreground") => foreground = true,
            (Name::Open, "new-tab") => new_tab = true,
            (Name::Open, "file") => set_once(&mut file, lx.string()?, "--file")?,
            (Name::Open, "line") => set_once(&mut line, parse_line(&lx.string()?)?, "--line")?,
            (Name::Diff, "file") => files.push(lx.string()?),
            (Name::Search, "regex") => regex = true,
            (Name::Search, "case-sensitive") => case_sensitive = true,
            (_, o) => {
                if !compare_option(o, &mut lx, &mut cmp)? {
                    return Err(format!("unknown option --{opt}"));
                }
            }
        }
    }
    cmp.check()?;

    let mut positionals = positionals.into_iter();
    if matches!(name, Name::Reply | Name::Resolve) {
        let a = parse_answer(positionals, author, if name == Name::Reply { "TEXT" } else { "REASON" })?;
        return Ok(if name == Name::Reply { Command::Reply(a) } else { Command::Resolve(a) });
    }
    if name == Name::Comment {
        let (file, lines) = parse_where(positionals.next())?;
        let text = parse_text(positionals, "TEXT")?;
        if !old && cmp != (CompareOpts { branch: cmp.branch.clone(), ..Default::default() }) {
            return Err("what is compared only matters with --old".into());
        }
        return Ok(Command::Comment(CommentArgs { file, lines, text, name: author, old, compare: cmp }));
    }
    if name == Name::Agents {
        return parse_agents(positionals, avatar, json).map(Command::Agents);
    }
    let query = match name {
        Name::Search => match positionals.next().map(OsString::into_string) {
            Some(Ok(q)) if !q.is_empty() => q,
            Some(Err(_)) => return Err("QUERY is not valid UTF-8".into()),
            _ => return Err("missing QUERY".into()),
        },
        _ => String::new(),
    };
    let mut ids = Vec::new();
    if name == Name::Comments {
        // Numbers are comments': a directory called 7 is `./7`.
        let (numbers, others): (Vec<_>, Vec<_>) = positionals.map(|a| comment_number(&a.to_string_lossy()).ok_or(a)).partition(Result::is_ok);
        ids = numbers.into_iter().flatten().collect();
        positionals = others.into_iter().filter_map(Result::err).collect::<Vec<_>>().into_iter();
        for (given, flag) in [(all, "--all"), (agents, "--agents")] {
            if given && !ids.is_empty() {
                return Err(format!("{flag} says which to list: leave it out with N"));
            }
        }
    }
    let path = if name == Name::Update { None } else { positionals.next().map(PathBuf::from) };
    if let Some(extra) = positionals.next() {
        return Err(format!("unexpected argument {}", extra.to_string_lossy()));
    }
    Ok(match name {
        Name::Open => {
            // Without --file, PATH may name the file.
            if line.is_some() && file.is_none() && path.is_none() {
                return Err("--line needs --file".into());
            }
            Command::Open(OpenArgs { path, compare: cmp, file, line, new_tab, foreground })
        }
        Name::Info => Command::Info(InfoArgs { path, branch: cmp.branch, json }),
        Name::Files => Command::Files(FilesArgs { path, compare: cmp, json }),
        Name::Diff => Command::Diff(DiffArgs { path, compare: cmp, files, json }),
        Name::Search => Command::Search(SearchArgs { query, path, compare: cmp, regex, case_sensitive, json }),
        Name::Log => Command::Log(LogArgs { path, compare: cmp, json }),
        Name::Comments => Command::Comments(CommentsArgs { ids, path, branch: cmp.branch, all, agents, json }),
        Name::Update => Command::Update,
        Name::Comment | Name::Reply | Name::Resolve | Name::Agents => unreachable!("parsed above"),
    })
}

/// A comment's number, as `7` or `#7`.
fn comment_number(arg: &str) -> Option<u32> {
    let n = arg.strip_prefix('#').unwrap_or(arg);
    n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse().ok()).flatten()
}

/// `N TEXT`: a comment's number and one argument of text, called `what`.
fn parse_answer(mut args: impl Iterator<Item = OsString>, name: Option<String>, what: &str) -> Result<AnswerArgs, String> {
    let id = args.next().ok_or("missing N, the comment's number")?;
    let id = id.to_string_lossy();
    let n = comment_number(&id).ok_or_else(|| format!("N is a comment's number, not {id}"))?;
    Ok(AnswerArgs { id: n, text: parse_text(args, what)?, name })
}

/// `PATH:LINE` or `PATH:FIRST-LAST`: the lines a comment is on.
fn parse_where(arg: Option<OsString>) -> Result<(String, (u32, u32)), String> {
    let arg = arg.ok_or("missing WHERE, as src/a.ts:12 or src/a.ts:12-15")?;
    let arg = arg.into_string().map_err(|_| "WHERE is not valid UTF-8")?;
    let line = |n: &str| n.parse::<u32>().ok().filter(|&n| n > 0);
    let found = arg.rsplit_once(':').filter(|(file, _)| !file.is_empty()).and_then(|(file, lines)| {
        let (first, last) = lines.split_once('-').unwrap_or((lines, lines));
        Some((file.to_owned(), (line(first)?, line(last)?)))
    });
    let (file, (first, last)) = found.ok_or_else(|| format!("WHERE is a file and its lines, as src/a.ts:12 or src/a.ts:12-15, not {arg}"))?;
    if first > last {
        return Err(format!("WHERE goes from the first line to the last: {file}:{last}-{first}"));
    }
    Ok((file, (first, last)))
}

/// One argument of text, called `what`, and nothing after it.
fn parse_text(mut args: impl Iterator<Item = OsString>, what: &str) -> Result<String, String> {
    let text = args.next().ok_or_else(|| format!("missing {what}"))?;
    let text = text.into_string().map_err(|_| format!("{what} is not valid UTF-8"))?;
    if text.trim().is_empty() {
        return Err(format!("{what} is empty"));
    }
    if let Some(extra) = args.next() {
        return Err(format!("unexpected argument {}: quote {what}", extra.to_string_lossy()));
    }
    Ok(text)
}

/// Nothing (list them), `add NAME` or `remove NAME`.
fn parse_agents(mut args: impl Iterator<Item = OsString>, avatar: Option<PathBuf>, json: bool) -> Result<AgentsArgs, String> {
    let what = args.next().map(|a| a.to_string_lossy().into_owned());
    let name = args.next().map(|n| n.into_string().map_err(|_| "NAME is not valid UTF-8")).transpose()?;
    if let Some(extra) = args.next() {
        return Err(format!("unexpected argument {}: quote NAME", extra.to_string_lossy()));
    }
    if avatar.is_some() && what.as_deref() != Some("add") {
        return Err("--avatar only applies to add".into());
    }
    if json && !matches!(what.as_deref(), None | Some("list")) {
        return Err("--json only applies to the list".into());
    }
    match (what.as_deref(), name) {
        (None | Some("list"), None) => Ok(AgentsArgs::List { json }),
        (Some("list"), Some(extra)) => Err(format!("unexpected argument {extra}")),
        (Some("add" | "remove"), None) => Err("missing NAME".into()),
        (Some("add"), Some(name)) => Ok(AgentsArgs::Add { name, avatar }),
        (Some("remove"), Some(name)) => Ok(AgentsArgs::Remove { name }),
        (Some(other), _) => Err(format!("unknown command {other}")),
        (None, Some(_)) => unreachable!("a name comes after the command"),
    }
}

/// Handles compare option `--o`; false if it isn't one.
fn compare_option(o: &str, lx: &mut Lexer, c: &mut CompareOpts) -> Result<bool, String> {
    match o {
        "preset" => {
            let v = lx.string()?;
            let p = parse_preset(&v).ok_or_else(|| format!("unknown preset {v} ({})", preset_list(&Preset::ALL)))?;
            set_once(&mut c.preset, p, "--preset")?;
        }
        "base" => set_once(&mut c.base, lx.string()?, "--base")?,
        "target" => set_once(&mut c.target, lx.string()?, "--target")?,
        "branch" => set_once(&mut c.branch, lx.string()?, "--branch")?,
        "worktree" => c.worktree = true,
        "direct" => c.direct = true,
        "wip" => c.wip = true,
        "swap" => c.swap = true,
        _ => return Ok(false),
    }
    Ok(true)
}

fn set_once<T>(slot: &mut Option<T>, value: T, opt: &str) -> Result<(), String> {
    if slot.replace(value).is_some() {
        return Err(format!("{opt} given twice"));
    }
    Ok(())
}

fn parse_line(v: &str) -> Result<u32, String> {
    match v.parse::<u32>() {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(format!("--line takes a line number from 1, not {v}")),
    }
}

enum Arg {
    /// `--name` or `--name=value` (the value is taken with [`Lexer::value`]).
    Long(String),
    /// `-x`.
    Short(char),
    /// A positional argument, or anything after `--`.
    Value(OsString),
}

/// Splits arguments into options and values. An option's value is `--name=value` or the
/// next argument, whatever it looks like.
struct Lexer {
    args: std::vec::IntoIter<OsString>,
    /// Inline value of the last long option.
    inline: Option<OsString>,
    /// The last option, for messages.
    last: String,
    only_values: bool,
}

impl Lexer {
    fn next(&mut self) -> Result<Option<Arg>, String> {
        if self.inline.take().is_some() {
            return Err(format!("{} takes no value", self.last));
        }
        let Some(a) = self.args.next() else { return Ok(None) };
        if self.only_values {
            return Ok(Some(Arg::Value(a)));
        }
        let bytes = a.as_bytes();
        if bytes == b"--" {
            self.only_values = true;
            return self.next();
        }
        if let Some(rest) = bytes.strip_prefix(b"--") {
            let (name, value) = match rest.iter().position(|&b| b == b'=') {
                Some(i) => (&rest[..i], Some(&rest[i + 1..])),
                None => (rest, None),
            };
            let name = std::str::from_utf8(name).map_err(|_| format!("unknown option {}", a.to_string_lossy()))?;
            self.last = format!("--{name}");
            self.inline = value.map(|v| OsStr::from_bytes(v).to_owned());
            return Ok(Some(Arg::Long(name.to_owned())));
        }
        match bytes {
            [b'-', c] if c.is_ascii() => {
                self.last = format!("-{}", *c as char);
                Ok(Some(Arg::Short(*c as char)))
            }
            [b'-', _, ..] => Err(format!("unknown option {}", a.to_string_lossy())),
            _ => Ok(Some(Arg::Value(a))),
        }
    }

    fn value(&mut self) -> Result<OsString, String> {
        match self.inline.take() {
            Some(v) => Ok(v),
            None => self.args.next().ok_or_else(|| format!("{} needs a value", self.last)),
        }
    }

    /// A non-empty UTF-8 value.
    fn string(&mut self) -> Result<String, String> {
        let v = self.value()?.into_string().map_err(|_| format!("{}: not valid UTF-8", self.last))?;
        if v.is_empty() {
            return Err(format!("{}: empty value", self.last));
        }
        Ok(v)
    }
}
