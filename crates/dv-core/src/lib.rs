//! Core of the diff viewer: reads diffs through the git CLI (read-only) and prepares
//! them for display. UI-independent so it can back every front end and the `dv` CLI.

pub mod commits;
pub mod compare;
pub mod doc;
pub mod filter;
pub mod git;
pub mod highlight;
pub mod model;
pub mod parse;
pub mod repo;
pub mod search;
pub mod tree;
pub mod worddiff;

pub use commits::{Commit, CommitFile};
pub use doc::{Card, DiffDocument, Layout, LoadTimings, Row, RowKind};
pub use git::{DiffSpec, GitError, Repo, Target};
pub use repo::{Branch, Head, RepoInfo, StatusEntry, Worktree};
pub use search::{Match, SearchOptions, SearchResult};
