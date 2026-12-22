//! Colours for a terminal, in its own palette, as they read on a dark and on a light one.

use std::fmt::Display;

/// Colours what it is given, or leaves it as it is: where nobody sees them (a pipe, an agent).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ink(pub bool);

impl Ink {
    /// For output that goes to a terminal or doesn't, unless told otherwise (<https://no-color.org>).
    pub fn of(terminal: bool) -> Ink {
        let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        Ink(terminal && !set("NO_COLOR") && std::env::var_os("TERM").is_none_or(|t| t != "dumb"))
    }

    fn paint(self, code: &str, s: impl Display) -> String {
        let s = s.to_string();
        // Not the spaces it is padded with, so that they can be cut off at the end of a line.
        let text = s.trim_end();
        if self.0 && !text.is_empty() { format!("\x1b[{code}m{text}\x1b[0m{}", &s[text.len()..]) } else { s }
    }

    pub fn bold(self, s: impl Display) -> String {
        self.paint("1", s)
    }

    pub fn dim(self, s: impl Display) -> String {
        self.paint("2", s)
    }

    pub fn red(self, s: impl Display) -> String {
        self.paint("31", s)
    }

    pub fn green(self, s: impl Display) -> String {
        self.paint("32", s)
    }

    pub fn yellow(self, s: impl Display) -> String {
        self.paint("33", s)
    }

    pub fn cyan(self, s: impl Display) -> String {
        self.paint("36", s)
    }

    /// What was searched for.
    pub fn found(self, s: impl Display) -> String {
        self.paint("1;33", s)
    }

    /// A command's name.
    pub fn command(self, s: impl Display) -> String {
        self.paint("1;35", s)
    }

    /// The name of a command about comments, or of who wrote one.
    pub fn other(self, s: impl Display) -> String {
        self.paint("1;34", s)
    }
}
