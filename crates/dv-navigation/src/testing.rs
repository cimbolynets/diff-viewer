//! What the providers' tests share: throwaway repositories, and lookups by what a line says.

#[path = "../../dv-core/tests/common/mod.rs"]
mod common;

pub use common::{Sandbox, commit_all, git, write};

use crate::{Action, Hit, Request};
use std::path::Path;

/// Where the cursor is in a line given to [`ask`].
const CURSOR: char = '‸';

/// A lookup of the name under the `‸` in `line`, which must be in `text` once.
pub fn ask(root: &Path, rev: Option<&str>, path: &str, text: &str, line: &str, action: Action) -> Request {
    let at = line.find(CURSOR).expect("a cursor");
    let wanted = line.replace(CURSOR, "");
    let mut found = text.lines().enumerate().filter_map(|(i, l)| Some((i, l, l.find(&wanted)?)));
    let (index, full, start) = found.next().unwrap_or_else(|| panic!("no {wanted:?} in {path}"));
    assert!(found.next().is_none(), "{wanted:?} is in {path} more than once");
    let column = start + at;
    let word = |c: &char| c.is_alphanumeric() || matches!(c, '_' | '$');
    let before: usize = full[..column].chars().rev().take_while(word).map(char::len_utf8).sum();
    let after: usize = full[column..].chars().take_while(word).map(char::len_utf8).sum();
    Request {
        root: root.to_owned(),
        rev: rev.map(str::to_owned),
        path: path.to_owned(),
        line: index as u32 + 1,
        column,
        text: full.to_owned(),
        symbol: full[column - before..column + after].to_owned(),
        action,
    }
}

/// `path:line name`, in order.
pub fn places(hits: &[Hit]) -> Vec<String> {
    let mut out: Vec<_> = hits.iter().map(|h| (h.path.clone(), h.line, h.text[h.start..h.end].to_owned())).collect();
    out.sort();
    out.into_iter().map(|(path, line, name)| format!("{path}:{line} {name}")).collect()
}
