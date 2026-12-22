//! Which changed files to show, by path.
//!
//! A filter is a list of terms separated by spaces or commas, matched case-insensitively:
//! `api` keeps paths containing `api`; `*.ts` (a glob without `/`) keeps file names
//! matching it; `src/*/index.ts` (a glob with `/`) keeps whole paths matching it; `!term`
//! drops what `term` matches. A file is kept when it matches any term without `!` (or
//! there are none) and no `!` term. Renamed files match by either path.

use crate::model::FileDiff;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathFilter {
    keep: Vec<Term>,
    drop: Vec<Term>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Term {
    Contains(String),
    /// Matched against the file name.
    NameGlob(String),
    /// Matched against the whole path.
    PathGlob(String),
}

impl PathFilter {
    pub fn parse(text: &str) -> PathFilter {
        let mut f = PathFilter::default();
        for word in text.split([' ', ',', '\t']).filter(|w| !w.is_empty()) {
            let (negated, word) = match word.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, word),
            };
            if word.is_empty() {
                continue;
            }
            let word = word.to_lowercase();
            let term = if !word.contains(['*', '?']) {
                Term::Contains(word)
            } else if word.contains('/') {
                Term::PathGlob(word)
            } else {
                Term::NameGlob(word)
            };
            if negated { f.drop.push(term) } else { f.keep.push(term) }
        }
        f
    }

    /// Whether it keeps every file.
    pub fn is_empty(&self) -> bool {
        self.keep.is_empty() && self.drop.is_empty()
    }

    /// Whether it asks for some paths, not only for others to go.
    pub fn looks_for(&self) -> bool {
        !self.keep.is_empty()
    }

    pub fn matches_path(&self, path: &str) -> bool {
        self.matches_any(&[path.to_lowercase()])
    }

    pub fn matches(&self, file: &FileDiff) -> bool {
        if self.is_empty() {
            return true;
        }
        let paths: Vec<String> = [file.new_path.as_deref(), file.old_path.as_deref()].into_iter().flatten().map(str::to_lowercase).collect();
        self.matches_any(&paths)
    }

    /// A term without `!` matches one of `paths` (or there are none), and no `!` term does.
    fn matches_any(&self, paths: &[String]) -> bool {
        let any = |t: &Term| paths.iter().any(|p| t.matches(p));
        (self.keep.is_empty() || self.keep.iter().any(any)) && !self.drop.iter().any(any)
    }
}

impl Term {
    fn matches(&self, path: &str) -> bool {
        match self {
            Term::Contains(s) => path.contains(s.as_str()),
            Term::NameGlob(g) => glob(g, path.rsplit('/').next().unwrap_or(path)),
            Term::PathGlob(g) => glob(g, path),
        }
    }
}

/// `*` matches any run of characters (including `/`), `?` any one character.
fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    // Where the last `*` was and the text position it was tried at.
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keeps(filter: &str, path: &str) -> bool {
        PathFilter::parse(filter).matches_path(path)
    }

    #[test]
    fn substrings_and_globs() {
        assert!(keeps("", "src/a.ts"));
        assert!(keeps("PAY", "src/payments/a.ts"), "case-insensitive");
        assert!(!keeps("pay", "src/orders/a.ts"));
        assert!(keeps("*.ts", "src/payments/a.ts"), "name glob");
        assert!(!keeps("*.ts", "src/payments/a.tsx"));
        assert!(!keeps("src*", "src/payments/a.ts"), "a name glob doesn't see folders");
        assert!(keeps("src/*.ts", "src/payments/a.ts"), "path glob: * crosses folders");
        assert!(keeps("src/*/a.t?", "src/x/a.ts"));
        assert!(!keeps("src/*/a.t?", "lib/x/a.ts"));
    }

    #[test]
    fn any_term_keeps_and_negated_terms_drop() {
        assert!(keeps("*.ts, *.md", "README.md"));
        assert!(keeps("*.ts *.md", "a.ts"));
        assert!(!keeps("*.ts *.md", "a.rs"));
        assert!(!keeps("*.ts !test", "src/a.test.ts"));
        assert!(keeps("!test", "src/a.ts"), "only drops: everything else stays");
        assert!(!keeps("!*.lock", "Cargo.lock"));
        assert!(keeps("! ", "a.ts"), "a bare ! is no term");
        assert!(PathFilter::parse(" , !").is_empty());
    }

    #[test]
    fn renamed_files_match_either_path() {
        let d = crate::parse::parse(b"diff --git a/old/name.rs b/new/name.rs\nsimilarity index 100%\nrename from old/name.rs\nrename to new/name.rs\n").unwrap();
        let f = &d.files[0];
        assert_eq!((f.old_path.as_deref(), f.new_path.as_deref()), (Some("old/name.rs"), Some("new/name.rs")));
        assert!(PathFilter::parse("old/").matches(f));
        assert!(PathFilter::parse("new/").matches(f));
        assert!(!PathFilter::parse("other").matches(f));
    }

    #[test]
    fn a_renamed_file_is_dropped_when_either_path_is() {
        let d = crate::parse::parse(b"diff --git a/src/test.ts b/src/main.ts\nsimilarity index 100%\nrename from src/test.ts\nrename to src/main.ts\n").unwrap();
        let f = &d.files[0];
        assert!(!PathFilter::parse("!test").matches(f));
        assert!(!PathFilter::parse("src !test").matches(f));
        assert!(PathFilter::parse("main").matches(f));
    }

    #[test]
    fn a_star_matches_a_literal_star_too() {
        assert!(glob("*.rs", "*foo.rs"));
        assert!(glob("a*b", "a*xb"));
        assert!(glob("*", "*"));
        assert!(!glob("*.rs", "*foo.ts"));
    }
}
