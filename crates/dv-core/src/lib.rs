//! Core of the diff viewer: reads diffs through the git CLI (read-only) and prepares
//! them for display. Review comments are kept in the app's own folder ([`comments`]), never in
//! the repository. UI-independent so it can back every front end and the `dv` CLI.

pub mod agents;
pub mod behind;
pub mod carried;
pub mod comments;
pub mod commits;
pub mod compare;
pub mod doc;
pub mod drafts;
pub mod files;
pub mod filter;
pub mod follow;
pub mod git;
pub mod highlight;
pub mod marks;
pub mod model;
pub mod parse;
pub mod physical;
pub mod process;
pub mod repo;
pub mod search;
pub mod since;
pub mod since_viewed;
pub mod snapshot;
pub mod tree;
pub mod when;
pub mod worddiff;

pub use commits::{Commit, CommitFile};
pub use doc::{Card, DiffDocument, Layout, LoadTimings, ReadRow, Reading, Row, RowKind, Said};
pub use git::{DiffSpec, GitError, Repo, Target};
pub use repo::{Branch, Head, RepoInfo, RepositoryId, StatusEntry, Worktree};
pub use search::{Match, SearchOptions, SearchResult};
