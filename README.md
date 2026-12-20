# Diff Viewer

A native, read-only git diff viewer for macOS, with a command line for agents. It never
writes to a repository, except `git fetch` when you press Fetch. (In a partial clone git also
downloads the files a diff needs that aren't there yet, when you open that diff.)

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
dv comments             # the review comments you left on this branch
```

`dv help` lists every option.

## Comparing

Presets (⌘1–⌘5) cover the usual comparisons. Click BASE or TARGET (or Custom) to pick any
branch, tag or commit; a picked ref makes the comparison Custom. ⌘L has the mode
(merge-base or direct) and the working-tree option.

Coming back to the app reads the comparison again (other tabs when shown). A diff that
changed keeps your place: the same line on screen, the same files folded.

## Search and filter

⌘F finds in the current file: the one in the middle of the view, marked in the tree. ⇧⌘F
searches every file from the side panel. Both start with the selected text, if it is within a line.

The funnel next to the file count leaves files out of the diff, the tree and search, in a
commit too. Untick a kind (tests, lock files, …) to hide it in every tab from now on. Tests are told by name (`.test.`, `.spec.`, `_test.go`, `test_*`, …) or folder (`tests/`,
`__tests__/`, `e2e/`, …), fixtures and snapshots included. Going to a hidden file, by its
comment or with ⌘P, shows that file only.

What is typed in the menu applies to its tab:

```
api          paths containing "api"
*.ts *.tsx   file names matching either glob
src/*/x.ts   a glob with "/" matches the whole path
!legacy      drop what matches
```

Panels: ⌘0 the workspace sidebar, ⌘B the Files/Commits/Comments panel (⌃1, ⌃2 and ⌃3 show its
tabs, also when it is hidden); drag their edges to resize (double-click resets). A commit clicked
in Commits opens there with its own files; ⌃2 again goes back to the list, ⌥↑ and ⌥↓ to the
commits beside it. In the tree, the folders of the rows at the top stay pinned; click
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

## Review comments

Point at a line and press its plus, or select lines and press C. ⌘↩ saves; esc closes and
keeps the text for the same lines. A comment is readable by your agent as soon as it is saved:

```sh
dv comments                        # the open ones on this branch, with their code (--all, --json)
dv reply 7 'Why not a set here?'   # answers, without resolving it
dv resolve 7 'Uses a set now.'     # resolves, saying why
```

The open window shows answers as they come. A comment shows what you and the agent said last; the
line over it opens the earlier messages, and the arrow in its corner folds it to a line. Resolved
comments are folded; a reply of yours opens one again. The Comments tab of the side
panel lists all of the branch's. Search them there (⌃3 again): by what they and their answers
say, by file or by number; ↩ and ⇧↩ go through what is found.

A comment belongs to its branch (under its new name too, if you rename it) and to the commit it
was written on, and is found again by its text: it moves with its lines, through renames, rebases
and amended commits. Where they changed it says so and shows them as they were; comments on files
that are gone are after the diff.

Agents answer under their name: Claude Code as Claude, others with `--as NAME`. Register them to
give them a picture (PNG, JPEG, SVG, HEIC…; run it again to change it):

```sh
dv agents add Claude --avatar ~/Pictures/claude.svg
dv agents                          # who is registered
dv agents remove Claude            # its messages stay
```

For "address my comments" to be enough, add this to your `CLAUDE.md` or `AGENTS.md`:

```md
## Review comments

I leave review comments in Diff Viewer. When I ask you to address them, run `dv comments` for
the open ones on this branch. Do what each one asks, then run `dv resolve N 'what you did'`.
If you disagree or need an answer, run `dv reply N '…'` instead and leave it open.
```

They are kept in `~/Library/Application Support/Diff Viewer/comments` (the agents in `agents`
next to it), never in the repository.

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
cargo test -p dv-core                      # git, parsing, the document model, search, comments
cargo test -p dv-cli                       # the command line and the socket
cargo test -p dv-app --features dev-tools  # the app, end to end included
```

The end-to-end tests (`crates/dv-app/src/e2e.rs` and `e2e/`) run the real workspace headless, on
GPUI's test platform, over throwaway repositories: keystrokes go through the app's key
bindings, and no window opens.

## Layout

- `crates/dv-core`: git access, diff parsing, the document model, search, review comments.
- `crates/dv-app`: the GPUI app (`dv`).
- `crates/dv-cli`: `dv`'s command line and the socket the app listens on.
- `crates/dv-bench`: the performance harness (`bench-run`, over the vite clone in
  `bench/repos/`).
- `scripts/bundle.sh`: builds `Diff Viewer.app`.
- `docs/`: the UI framework evaluation, the v1 plan, and what may come later (`later.md`).
