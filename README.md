# Diff Viewer

A native, read-only git diff viewer for macOS, with a command line for agents. It never
writes to a repository, except `git fetch` when you press Fetch (and, in a partial clone,
the file contents git downloads to show a diff, as `git diff` does).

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

## Comparing

Presets (⌘1–⌘5) cover the usual comparisons. Click BASE or TARGET (or Custom) to pick any
branch, tag or commit; a picked ref makes the comparison Custom. ⌘L has the mode
(merge-base or direct) and the working-tree option.

Coming back to the app reads the comparison again (other tabs when shown). A diff that
changed keeps your place: the same line on screen, the same files folded.

## Search and filter

⌘F finds in the current file. ⇧⌘F searches every file from the side panel; its leading
button switches the field to filtering the changed files by path. The filter applies to
the diff, the tree, search and the commits' file lists:

```
api          paths containing "api"
*.ts *.tsx   file names matching either glob
src/*/x.ts   a glob with "/" matches the whole path
!test        drop what matches
```

Panels: ⌘0 the workspace sidebar, ⌘B the Files/Commits panel; drag their edges to resize
(double-click resets). In the tree, the folders of the rows at the top stay pinned; click
one to scroll back to it.

## Reading the diff

Click a file's header to fold it. Deleted files start folded, and Expand all (⌥⌘]) leaves
them so. In split view, a file that only adds or only removes lines takes one column. Long
lines scroll sideways per file: shift + wheel or a sideways swipe over the file, or its
scrollbar.

Syntax highlighting uses GitHub's light and dark colours in every theme, and knows the
languages bat does (its Sublime syntaxes), by file name or shebang. It fills in from the file
in view while the diff is already shown.

Drag to select text (in split view, on one side), double-click for a word, triple-click
for a line; file paths in headers select too. ⌘C copies, ⌘A selects the current file,
Esc clears. ⌥⌘C copies the current file's path, ⌥⇧⌘C its path in the repository.
Right-click the diff, a file or folder in the tree, or a commit for the same and more
(Open in New Tab, Copy Hash, Copy Subject, Open in Editor).

## Whole files

⌘P goes to a file: the changed ones first, then the rest of the repository. A changed file is
shown in the diff; any other opens whole, in a tab of its own, as the compared version has it.
The page icon in a changed file's header opens that file the same way, where you were reading
it (a deleted one as it was). Closing the tab returns to the one it was opened from.

## Settings

⌘, opens them over the window, and ⌘W or esc closes them: the theme (GitHub, Graphite, Sand,
Dusk or Classic), appearance (the system's light or dark, or set), the background, diff and
interface font sizes, word wrap, scroll speed, smooth scrolling, and the editor ⌘E opens files
with: one of the installed ones, any other app, or a command. VS Code and its forks, Zed,
Sublime Text, Xcode and JetBrains IDEs open at the line; another app opens the file at its
start. They are kept in `~/Library/Application Support/Diff Viewer/settings.json`:

```json
{ "theme": "github", "appearance": "system", "editor": "zed {file}:{line}", "code_font_size": 12 }
```

In `editor`, `{file}` and `{line}` are filled in. An app picked instead is in `editor_app`, by
its bundle identifier (`dev.zed.Zed`), and goes first; without either, files open in their
default app. Repositories, tabs and the window frame are kept in `workspace.json` next to it.

The background is what shows through the glass. The light and the dark look have one each: a
pattern made for that look (13 for either, composed for what the diff leaves to see: the top bar
and the panels on the left), an image of yours, or the desktop. Add images with
"Add image…" or by dropping them on the settings: anything macOS can read, HEIC and SVG
included. The app keeps its own copies in `backgrounds` next to `settings.json`. Images up to
640 px are repeated as tiles, larger ones fill the window, and all are toned for the look so
that text stays readable. With macOS's "Reduce transparency" (Accessibility › Display) on, the
glass is solid.

## Tests

```sh
cargo test -p dv-core                      # git, parsing, the document model, search
cargo test -p dv-app --features dev-tools  # the app, end to end included
```

The end-to-end tests (`crates/dv-app/src/e2e.rs` and `e2e/`) run the real workspace headless, on
GPUI's test platform, over throwaway repositories: keystrokes go through the app's key
bindings, and no window opens.

## Layout

- `crates/dv-core`: git access, diff parsing, the document model, search.
- `crates/dv-app`: the GPUI app (`dv`).
- `crates/dv-cli`: `dv`'s command line and the socket the app listens on.
- `crates/dv-bench`: the performance harness (`bench-run`, over the vite clone in
  `bench/repos/`).
- `scripts/bundle.sh`: builds `Diff Viewer.app`.
- `docs/`: the UI framework evaluation and the v1 plan.
