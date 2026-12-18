# Diff Viewer

A native, read-only git diff viewer for macOS, with a command line for agents. It never
writes to a repository, except `git fetch` when you press Fetch.

## Install

```sh
scripts/bundle.sh --install   # builds Diff Viewer.app, copies it to /Applications,
                              # links `dv` into /opt/homebrew/bin or /usr/local/bin
```

Needs Rust 1.100+ and Xcode's Metal toolchain.

## Command line

```sh
dv                      # open this worktree in the app (or a tab in the running one)
dv open --preset remote-pr --file src/a.rs --line 40
dv files --json         # changed files of the default comparison
dv diff --file src/     # the patch
dv search 'TODO' --regex
dv log                  # the comparison's commits
dv info                 # branches, worktrees, presets
```

`dv help` lists every option.

## Settings

`~/Library/Application Support/Diff Viewer/settings.json`:

```json
{ "editor": "zed {file}:{line}" }
```

`editor` is the command ⌘E runs; `{file}` and `{line}` are filled in. Without it, files open
in their default app. Repositories, tabs and the window frame are kept in
`workspace.json` next to it.

## Layout

- `crates/dv-core`: git access, diff parsing, the document model, search.
- `crates/dv-app`: the GPUI app (`dv`).
- `crates/dv-cli`: `dv`'s command line and the socket the app listens on.
- `crates/dv-bench`, `bench/`: the performance harness and its results.
- `docs/`: the UI framework evaluation and the v1 plan.
