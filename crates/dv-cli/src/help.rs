//! `dv help`, and each command's: what it does, its flags, and examples to copy.

use crate::args::Name;
use crate::ink::Ink;

/// What a command's help says. Pairs are of what is typed and what that does. `dv` in them stands for
/// what the program is called ([`named`]).
struct Page {
    /// What comes after its name.
    takes: &'static str,
    about: &'static str,
    commands: &'static [(&'static str, &'static str)],
    flags: &'static [(&'static str, &'static str)],
    /// It takes [`COMPARED`] too.
    compares: bool,
    examples: &'static [(&'static str, &'static str)],
}

const JSON: (&str, &str) = ("--json", "JSON, for scripts");
const BRANCH: (&str, &str) = ("--branch=<B>", "Local branch B instead of the one checked out");
const AS: (&str, &str) = ("--as=<NAME>", "Who writes (Claude in Claude Code, else Agent)");

/// What to compare: the branch's default preset (see `dv info`) without any of these.
const COMPARED: &[(&str, &str)] = &[
    ("--preset=<P>", "uncommitted, local-base, remote-base, upstream or remote-pr"),
    ("--wip", "Uncommitted changes too"),
    ("--direct", "base..target instead of from their merge base"),
    ("--swap", "Base and target the other way round"),
    ("--base=<REF>", "REF...branch"),
    ("--target=<REF>", "With --base: REF instead of the branch"),
    ("--worktree", "With --base: the working tree instead of the branch"),
    BRANCH,
];

impl Name {
    const ALL: [Name; 12] = [Name::Open, Name::Info, Name::Files, Name::Diff, Name::Search, Name::Log, Name::Comments, Name::Comment, Name::Reply, Name::Resolve, Name::Agents, Name::Update];

    pub(crate) fn of(s: &str) -> Option<Name> {
        Name::ALL.into_iter().find(|n| n.name() == s)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Name::Open => "open",
            Name::Info => "info",
            Name::Files => "files",
            Name::Diff => "diff",
            Name::Search => "search",
            Name::Log => "log",
            Name::Comments => "comments",
            Name::Comment => "comment",
            Name::Reply => "reply",
            Name::Resolve => "resolve",
            Name::Agents => "agents",
            Name::Update => "update",
        }
    }

    fn page(self) -> Page {
        let none = Page { takes: "[...flags] [PATH]", about: "", commands: &[], flags: &[], compares: false, examples: &[] };
        match self {
            Name::Open => Page {
                about: "Open a repository, a directory or a file of one in the app. dv [PATH] does the same.",
                flags: &[
                    ("--file=<F>", "Go to file F, by its path in the repository"),
                    ("--line=<N>", "And to its line N, as it is now"),
                    ("--new-tab", "In a new tab"),
                    ("--foreground", "Run the app in this process"),
                ],
                compares: true,
                examples: &[
                    ("dv", "The repository you are in"),
                    ("dv open --file=src/a.ts --line=12", "A line of the diff"),
                    ("dv open --base=v1.2 --target=v1.3", "Any two revisions"),
                ],
                ..none
            },
            Name::Info => Page {
                about: "The repository: its base branch and remote, its presets, branches and worktrees.",
                flags: &[BRANCH, JSON],
                examples: &[("dv info", "What can be compared, and by default")],
                ..none
            },
            Name::Files => Page {
                about: "The files that changed, with the lines added and removed.",
                flags: &[JSON],
                compares: true,
                examples: &[("dv files", "What the branch changes"), ("dv files --preset=uncommitted", "What isn't committed")],
                ..none
            },
            Name::Diff => Page {
                about: "The patch.",
                flags: &[("--file=<F>", "Only file or directory F, by its path in the repository; repeatable"), JSON],
                compares: true,
                examples: &[("dv diff --file=src/a.ts --file=docs", "Of a file and a directory"), ("dv diff --base=main --worktree", "Main against the files on disk")],
                ..none
            },
            Name::Search => Page {
                takes: "[...flags] QUERY [PATH]",
                about: "Find in the lines of the diff.",
                flags: &[("--regex", "QUERY is a regular expression"), ("--case-sensitive", "Tell A from a"), JSON],
                compares: true,
                examples: &[("dv search TODO", "In what the branch changes"), ("dv search --regex 'fn \\w+_id'", "By a pattern")],
                ..none
            },
            Name::Log => Page {
                about: "The commits compared, newest first.",
                flags: &[JSON],
                compares: true,
                examples: &[("dv log", "The branch's commits")],
                ..none
            },
            Name::Comments => Page {
                takes: "[...flags] [N...] [PATH]",
                about: "The review comments left in the app on this branch, with their code: the open ones, or only N.",
                flags: &[
                    ("--all", "List the resolved ones too, each in a line"),
                    ("--agents", "Those too that agents began and the user hasn't answered"),
                    BRANCH,
                    JSON,
                ],
                examples: &[
                    ("dv comments", "What is still open"),
                    ("dv comments 7", "One in full, open or resolved"),
                    ("dv comments --all", "Which ones there are"),
                ],
                ..none
            },
            Name::Comment => Page {
                takes: "[...flags] WHERE TEXT",
                about: "Comment on lines yourself, as a review does. WHERE is PATH:LINE or PATH:FIRST-LAST, as the file is on disk.",
                flags: &[("--old", "Removed lines, by their numbers on the old side of dv diff with the same flags"), AS],
                compares: true,
                examples: &[
                    ("dv comment src/a.ts:12 'Is null when the list is empty.'", ""),
                    ("dv comment src/a.ts:12-15 'Same as `sum` in src/b.ts:4.'", ""),
                    ("dv comment --old src/a.ts:9 'Was this needed?'", "A removed line"),
                    ("dv comments --agents --all", "What was said before"),
                ],
                ..none
            },
            Name::Reply => Page {
                takes: "[...flags] N TEXT",
                about: "Answer comment N, leaving it open. A commit (6960e94) or a line (src/a.ts:12) in TEXT is a link in the app.",
                flags: &[AS],
                examples: &[("dv reply 7 'Why not a set here?'", "")],
                ..none
            },
            Name::Resolve => Page {
                takes: "[...flags] N REASON",
                about: "Resolve comment N, saying why. A commit (6960e94) or a line (src/a.ts:12) in REASON is a link in the app.",
                flags: &[AS],
                examples: &[("dv resolve 7 'Uses a set now, in 6960e94.'", "")],
                ..none
            },
            Name::Agents => Page {
                takes: "[...flags] [<command>]",
                about: "Who answers comments, with the name and the picture that the app shows.",
                commands: &[("list", "Those registered; the same as no command"), ("add NAME", "Register one, or change its picture"), ("remove NAME", "Forget one; its messages stay")],
                flags: &[("--avatar=<FILE>", "With add: its picture (PNG, JPEG, SVG…)"), JSON],
                examples: &[("dv agents add Claude --avatar=claude.svg", "")],
                ..none
            },
            Name::Update => Page {
                takes: "[...flags]",
                about: "Update the app to the latest version, from GitHub.",
                examples: &[("dv update", "")],
                ..none
            },
        }
    }

    /// `dv files [...flags] [PATH]`, without colours, if the program is called `dv`.
    pub(crate) fn usage(self, dv: &str) -> String {
        format!("{dv} {} {}", self.name(), self.page().takes)
    }
}

/// The commands, as `dv help` lists them: an example of what each takes, and what it does.
const COMMANDS: [(Name, &str, &str); 12] = [
    (Name::Open, "./src", "Open a repository, directory or file in the app"),
    (Name::Info, "", "The repository, its branches and worktrees"),
    (Name::Files, "", "Files that changed"),
    (Name::Diff, "--file=src/a.ts", "The patch"),
    (Name::Search, "TODO", "Find in the diff"),
    (Name::Log, "", "The commits compared"),
    (Name::Comments, "", "Review comments left in the app: the open ones"),
    (Name::Comment, "src/a.ts:12 'Why?'", "Comment on lines yourself"),
    (Name::Reply, "7 'Why not a set?'", "Answer one, leaving it open"),
    (Name::Resolve, "7 'Uses a set now.'", "Resolve one, saying why"),
    (Name::Agents, "", "Who answers, as the app shows them"),
    (Name::Update, "", "Update the app to the latest version"),
];

/// `text` with what the program is called in it.
fn named(text: &str, dv: &str) -> String {
    text.replace("dv", dv)
}

/// `dv help`, or that of one command, of a program called `dv`.
pub fn text(of: Option<Name>, dv: &str, ink: Ink) -> String {
    let mut out = String::new();
    let heading = |s: &str| ink.bold(s);
    let Some(name) = of else {
        out += &format!("{} is a read-only git diff viewer. {}\n\n", ink.command(dv), ink.dim(format!("({})", env!("CARGO_PKG_VERSION"))));
        out += &format!("{} {} {} {}\n\n{}\n", heading("Usage:"), ink.bold(format!("{dv} <command>")), ink.cyan("[...flags]"), ink.bold("[...args]"), heading("Commands:"));
        for (name, example, does) in COMMANDS {
            if matches!(name, Name::Comments | Name::Update) {
                out.push('\n');
            }
            let named = format!("{:<10}", name.name());
            let named = if matches!(name, Name::Comments | Name::Comment | Name::Reply | Name::Resolve | Name::Agents) { ink.other(named) } else { ink.command(named) };
            out += &line(&format!("  {named}{}  {does}", ink.dim(format!("{example:<21}"))));
        }
        out += &format!("\n  {:<31}  The flags of a command, with examples\n\n{}\n", "<command> --help", heading("Flags:"));
        flags(&mut out, &[("-h, --help", "This help"), ("-V, --version", "Which version this is")], dv, ink);
        out += &format!("\n{} {dv} {} {}\n", ink.dim("Without a command:"), ink.cyan("[...flags]"), "[PATH] opens it in the app, the repository you are in by default.");
        out += &format!("{}\n", ink.dim("Exits with 1 after an error, with 2 if it was called wrong."));
        return out;
    };
    let page = name.page();
    let (flags_taken, args) = page.takes.split_once(' ').unwrap_or((page.takes, ""));
    out += &line(&format!("{} {} {} {}", heading("Usage:"), ink.bold(format!("{dv} {}", name.name())), ink.cyan(flags_taken), ink.bold(args)));
    out += &format!("\n  {}\n", named(page.about, dv));
    if !page.commands.is_empty() {
        out += &format!("\n{}\n", heading("Commands:"));
        for (command, does) in page.commands {
            out += &line(&format!("  {}  {does}", ink.other(format!("{command:<20}"))));
        }
    }
    out += &format!("\n{}\n", heading("Flags:"));
    flags(&mut out, page.flags, dv, ink);
    flags(&mut out, &[("-h, --help", "This help")], dv, ink);
    if page.compares {
        out += &format!("\n{} {}\n", heading("What to compare:"), ink.dim(format!("({dv} info has the default)")));
        flags(&mut out, COMPARED, dv, ink);
    }
    out += &format!("\n{}\n", heading("Examples:"));
    let examples: Vec<_> = page.examples.iter().map(|(command, does)| (named(command, dv), does)).collect();
    let wide = examples.iter().map(|e| e.0.chars().count()).max().unwrap_or(0);
    for (command, does) in examples {
        out += &line(&format!("  {}  {}", ink.command(format!("{command:<wide$}")), if does.is_empty() { String::new() } else { ink.dim(does) }));
    }
    out
}

/// `text`, without the space of an empty last column.
fn line(text: &str) -> String {
    format!("{}\n", text.trim_end())
}

fn flags(out: &mut String, flags: &[(&str, &str)], dv: &str, ink: Ink) {
    for (flag, does) in flags {
        // A long one is under the long name of those that have a short one too.
        let flag = if flag.starts_with("--") { format!("    {flag}") } else { (*flag).to_owned() };
        *out += &line(&format!("  {}  {}", ink.cyan(format!("{flag:<20}")), named(does, dv)));
    }
}
