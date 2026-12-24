# Diff Viewer

A native, read-only git diff viewer for macOS, with a command line for agents.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="A commit side by side: the files it changed on the left, the changed words marked in the code">
</picture>

- Opens diffs of 200,000 changed lines and scrolls through them smoothly.
- Compares branches, commits and the working tree, and follows the files as they change.
- Shows Markdown as it reads, with what changed in it.
- Review comments that your coding agent reads and answers from the command line.
- Finds definitions and references, and searches the diff or the whole repository.

It never writes to a repository, except `git fetch` when you press Fetch. (In a partial clone git also
downloads the files a diff needs that aren't there yet, when you open that diff. With a split
index, git updates the time of the shared index file whenever it reads it; and once a branch you
commented on is on another base, that of some of its objects.)

## Install

It is built from source, on macOS 13 or later. That needs [Rust](https://rustup.rs) 1.100+ and Xcode
with its Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`).

```sh
git clone https://github.com/cimbolynets/diff-viewer.git
cd diff-viewer
scripts/bundle.sh --install   # builds Diff Viewer.app, copies it to /Applications,
                              # links `dv` into /opt/homebrew/bin or /usr/local/bin
```

Started from the Dock, the Finder or `dv`, the app writes its errors to
`~/Library/Application Support/Diff Viewer/dv.log`.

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

`dv help` lists the commands, `dv files --help` the flags of one, with examples.

## Keys

? lists them all. The ones to start with:

| | |
|---|---|
| ⌘P, ⇧⌘P | go to a file, run a command |
| ⇧⌘E | all the files, in a tab of their own |
| J K, ⇧J ⇧K, M ⇧M | next and previous hunk, file, comment |
| F, ⇧F | fold the file, all files |
| V, ⇧V, ⌥V | mark the file viewed, go to the next one not viewed, show only what is new since then |
| U, ⇧U | next and previous new message |
| C, ⇧C | comment on the lines selected, or answer the comment gone to; resolve or reopen it |
| S, ⌥Z, ⌘+ ⌘− ⌘0 | split or unified, word wrap, text size |
| P | show a Markdown file as it reads, or its lines |
| ⌘1–⌘9, ⇧⌘T | go to a tab (⌘9: the last one), open the closed one again |
| ⌃G | go to a line |
| ⌘R | fetch, or the references of a name ⌘ is held over |

They work on the Slovak and Ukrainian layouts too, the digits without shift.

## Comparing

Presets (⌥1–⌥5) cover the usual comparisons. Click Base or Target (or Custom) to pick any
branch, tag or commit; a picked ref makes the comparison Custom. ⌘L has the mode
(merge-base or direct) and the working-tree option.

↓4 beside a local base says that it is behind its upstream, and that the branch has 4 of the commits it
lacks: their changes are in the diff as if they were the branch's. LOCAL switches to the remote one.

The comparison follows the files, ignored ones aside: it is read again a second after they stop
changing, or every five seconds while they go on, and when you come back to the app (other tabs
when shown). A diff that changed keeps your place: the same line on screen, the same files folded,
the same text selected.

## Viewed files

Tick Viewed in a file's header, or press V, and the file folds; ⇧V goes to the next one not
viewed, and the tree ticks it instead of its icon. A mark is of the file's change in the comparison
shown: new commits or a rebase that leave the change as it was keep it. A commit shown alone,
uncommitted changes, and each round of what changed since your comments, have marks of their own.
Right-click a folder in the tree to mark all it lists; it fades and closes once all of them are
viewed. ⇧⌘P has Clear viewed marks.

A file viewed that changed has New since viewed in its header (or press ⌥V): it then shows only what
is new, in an amber frame, until you press it again or mark the file viewed. New is all that came after
you last marked it, with updates added as they come; what only the base changed isn't. Where that can't
be told (an image, a file's mode), the header only says that it changed.

## Search and filter

⌘F finds in the current file: the one in the middle of the view, marked in the tree. ⇧⌘F
searches every file from the side panel, or the whole repository (see Code navigation). Both start with the selected text, if it is within a line.

The funnel beside the search field leaves files out of the diff, the tree and search, in a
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

Panels: ⌥⌘B the workspace sidebar, ⌘B the Files/Commits/Comments panel (⌃1, ⌃2 and ⌃3 show its
tabs, also when it is hidden); drag their edges to resize (double-click resets). The folders closed
in a tab's tree are closed when the app is started again. Commits lists all
changes, what changed since your comments, the uncommitted changes, then the commits newest first. A commit clicked there opens
with its own files; ⌃2 again goes back to the list, ⌥↑ and ⌥↓ to the commits above and below it.
Comments lists the latest written or answered first, or the oldest if chosen beside its search. In
the tree, the folders of the rows at the top stay pinned; click one to scroll back to it.

## Reading the diff

Click a file's header to fold it, or press F. Deleted files start folded, and Expand all (⌥⌘]) leaves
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
(Open Whole File, Browse Files, Copy Hash, Copy Subject, Open in Editor).

### Markdown

P, or the book in a file's header, shows a Markdown file as it reads, with what changed in it: words
taken out are struck through, new ones marked, and a paragraph that was mostly rewritten is there
twice, the old one over the new one. Side by side, each version is on its side. A paragraph that is
only wrapped elsewhere, or a list only numbered anew, is the same. Lines that changed though nothing
that is read did (`*` for `-`) are told of in a line of their own, which opens to them. With "Preview by
default" in the settings, every Markdown file opens like this, and P shows one by its lines.

Two blocks around each change are shown. The button beside what is left out shows 20 more lines of it,
⌥-click all. Selecting, search, comments and J K work as on the lines: a comment is on the lines of
what it was made on. What is copied has no struck-out words, unless nothing else is selected.

Pictures are read from the repository, in each version as it was then, once they are near the view;
a picture that changed is a change of the document. Nothing is loaded from the network: a picture
from elsewhere is a box with its address, which opens it in the browser. A link to a file of the
repository opens it whole in a tab, as it reads, and one to a title goes there. HTML is drawn if it
is only layout (`<p align>`, `<details>`, `<img>`, `<br>`, `<kbd>`); a block with anything else in
it, such as a table or a component, is shown as it is written.

## Review comments

Point at a line and press its plus, or select lines and press C. ⌘↩ saves; esc closes and
keeps the text for the same lines. Text not saved yet outlives its tab and the app: it is back
when its branch is shown again, saying why if it couldn't be saved. A comment is readable by your
agent as soon as it is saved:

```sh
dv comments                        # the open ones on this branch, with their code (--json)
dv comments 7                      # one in full, open or resolved
dv comments --all                  # the resolved ones too, each in a line
dv reply 7 'Why not a set here?'   # answers, without resolving it
dv resolve 7 'Uses a set now.'     # resolves, saying why
```

An agent can begin comments too, when you ask it for a review:

```sh
dv comment src/a.ts:12-15 'Same as `sum` in src/b.ts:4.'   # lines as they are on disk
dv comment --old src/a.ts:9 'Was this needed?'             # removed ones, as the old side numbers them
dv comments --agents                                       # those it or others began, with yours
```

They have the agent's picture in the list, and count as open like yours; delete those you don't want.
They are what an agent thinks, not what you asked for: `dv comments` only counts them, until you
answer one ("Fix it").

What an agent said that you haven't seen is tagged New on its card and in the list. The Comments tab,
the file's row in the tree and the header of a folded file count the comments with new messages, and
the scroll ruler pins them; a tab that isn't shown counts its own. A message is seen once it has been
on screen for a moment, in the active window; a reply of yours sees what came before it. U and ⇧U go
through them in the order of the list, and Mark all messages seen (⇧⌘P) clears them.

The open window shows messages as they come. A comment shows what you and the agent said last; the
line over it opens the earlier messages, and the arrow in its corner folds it to a line. Resolved
comments are folded; a reply of yours opens one again. The Comments tab of the side
panel lists all of the branch's: a click goes to what was said last, and the arrow on a card lists
its messages, to go to any of them. Search them there (⌃3 again): by what they and their answers
say, by file or by number; ↩ and ⇧↩ go through what is found. Right-click a comment there to resolve,
reopen or delete it, mark it seen, or copy the message pointed at, all without leaving
where you are in the diff; or to answer it, or open its line in the editor. A path with a line
in a comment (`src/queue.ts:104`) is a link to it. So is a commit (`6960e94`), to its diff, and what is
between two (`6960e94..a1b2c3d`); ⌘-click opens a tab of its own, ⌘[ comes back.

Since your comments, in Commits and one ⌥↓ from all changes, is what was changed after you last
commented, in one diff: committed, amended, or rebased. What you write while reading it leaves it as
it is; the next commit begins another round. After a rebase, or with the base merged in, what the base
changed is left out. How a conflict was settled is a change.

A comment belongs to its branch (under its new name too, if you rename it) and to the commit it
was written on, and is found again by its text: it moves with its lines, through renames, rebases
and amended commits. Where they changed it says so and shows them as they were. Comments on files
that aren't in the diff shown are faded in the list: a click opens one there, to read and answer, and
the arrow at its end goes to the diff that has it, or to the commit it was written on (⌘[ comes back).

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

They are kept in `~/Library/Application Support/Diff Viewer/comments`, with the files viewed and
the answers seen (the agents in `agents` next to it), never in the repository. What git makes for
these rounds after a rebase goes to `objects`, for a month.

## Code navigation

Rest the pointer on a name to preview its definition; with ⌘ held it is a link, and a click goes
there. The preview holds the whole definition: move onto it to scroll it, or to select and copy
from it. The keys are about the name under the pointer, else the selected one, else the one gone to
last:

| | |
|---|---|
| D, F12, ⌘ click | its definition (on the definition itself: its references) |
| R, ⇧F12 | its references, listed beside the code |
| ⇧R | its text in the whole repository |
| ⌘[ and ⌘], ⌃- and ⌃⇧-, or a mouse's side buttons | back and forward |

Names are looked up in the version they are read in: one on a removed line in the base, under the
file's old name, also in deleted files. Files gone to open whole, in the temporary tab (see
[Tabs](#tabs)), and leave the diff where it was. References, or several definitions, are a list
beside the code: it stays while its tab goes through the files.

Answers are exact or missing, never guessed from text. TypeScript and JavaScript (TSX and JSX too)
are built in and work in any commit. The projects of the diff's
files are read in the background as soon as it opens. Other languages are asked of a language server, which reads
the files on disk: it answers for the working tree, and for a commit that is checked out without
changes. The app uses the rust-analyzer, ty (Python) and gopls it finds, or installs them when you
first ask, into `~/Library/Application Support/Diff Viewer/servers`. What they build goes to
`~/Library/Caches/Diff Viewer`, not into the repository.

A language server can run a project's build scripts and macros, so each repository (with its
worktrees) has to be allowed once: resting on a name, or ⌘-clicking it, asks. Settings › Code Navigation lists those, turns languages off and
adds other servers: a language, its file extensions, and the program with its arguments. They are
under `navigation` in `settings.json`, where a server can also have `settings` (what it is told when
it asks for its own) and `project_files` (the files that mark a project's folder).

## Tabs

A file opens in one temporary tab, *slanted* and with a dashed edge: the next file takes its place.
Double-click the tab (or drag it) to keep it. A file that has a tab already is shown there. ⌘[
brings back what the tab showed before, with the list it was in. ⇧⌘T opens a closed tab again, where
it was and on the same line.

## Whole files

⌘P goes to a file: the changed ones first, then the rest of the repository. A changed file is
shown in the diff; any other opens whole, as the compared version has it. ⌘↵ opens either whole in a
tab that stays, ⌥↵ in the editor; a `:` before a number goes to that line of the current file, and
after a path to that line of it (`queue.ts:104`).
The page icon in a changed file's header opens that file the same way, where you were reading
it (a deleted one as it was). Closing the tab returns to the one it was opened from.

Beside a file are the files of the project as that version has them, the changed ones marked. The
field over them searches that version. ⌃1 shows them, ⌃2 and ⌃3 go to the diff's commits and
comments.

Over them is the version: the comparison's target or base, or one of its commits. ⌥↑ and ⌥↓, or
the arrows beside it, go to the file's newer and older version in the comparison, through the
commits that changed it (renames followed) to the base and back. ⌘L lists the target, the commits
newest first (● where the file changed) and the base, and finds any branch, tag or commit by its
name or hash. The file stays where you were reading it, the tree as it was. With the side panel
closed the version is in the head of the file's card, beside its path.

⇧⌘E shows all the files of what is shown in a tab of their own, none of them open yet. The
tree button on a row in Commits, or in the head of an open commit, does it for that one, as does a
right-click on a commit or on a branch in the sidebar. There ⌥↑ and ⌥↓ go
from commit to commit.

## Settings

⌘, opens them over the window, and ⌘W or esc closes them: the theme (GitHub, Graphite, Sand,
Dusk or Classic), appearance (the system's light or dark, or set), the background, the code's
font (Menlo, Monaco or PT Mono of macOS's, or Cascadia Code, Fira Code or JetBrains Mono, which
come with the app and have ligatures, on unless turned off), the code's and the interface's
font sizes, word wrap, whether Markdown opens as a preview, scroll speed, smooth scrolling, and
the editor ⌘E opens files with: one of the installed ones, any other app, or a command. VS Code
and its forks, Zed, Sublime Text, Xcode and JetBrains IDEs open at the line; another app opens
the file at its start. They are kept in
`~/Library/Application Support/Diff Viewer/settings.json`:

```json
{ "theme": "github", "appearance": "system", "editor": "zed {file}:{line}", "code_font": "Fira Code", "code_font_size": 12 }
```

In `editor`, `{file}` and `{line}` are filled in. An app picked instead is in `editor_app`, by
its bundle identifier (`dev.zed.Zed`), and goes first; without either, files open in their
default app. Repositories, tabs and the window frame are kept in `workspace.json` next to it.

The background shows through the glass. For each look you can choose a built-in pattern,
an image of yours, or the desktop. The 13 patterns for each look are drawn for the top bar
and the panels on the left. Add images with
"Add image…" or by dropping them on the settings: anything macOS can read, HEIC and SVG
included. The app keeps its own copies in `backgrounds` next to `settings.json`. Images up to
640 px are repeated as tiles, larger ones fill the window, and all are toned for the look so
that text stays readable. With macOS's "Reduce transparency" (Accessibility › Display) on, the
glass is solid.

## Tests

```sh
cargo test -p dv-core                      # git, parsing, the document model, search, comments
cargo test -p dv-cli                       # the command line and the socket
cargo test -p dv-navigation                # definitions and references
cargo test -p dv-app --features dev-tools  # the app, end to end included
```

The end-to-end tests (`crates/dv-app/src/e2e.rs` and `e2e/`) run the real workspace headless, on
GPUI's test platform, over throwaway repositories: keystrokes go through the app's key
bindings, and no window opens.

What a frame costs with a lot to show (hundreds of branches, a thousand comments), to compare
before and after a change to what is drawn:

```sh
cargo test --release -p dv-app --features dev-tools e2e::frames::frames -- --ignored --nocapture
```

## Layout

- `crates/dv-core`: git access, diff parsing, the document model, search, review comments.
- `crates/dv-app`: the GPUI app (`dv`).
- `crates/dv-navigation`: definitions and references: the TypeScript compiler (in JavaScriptCore, in
  a process of its own) and language servers.
- `crates/dv-cli`: `dv`'s command line and the socket the app listens on.
- `crates/dv-bench`: the performance harness (`bench-run`, over the vite clone in
  `bench/repos/`).
- `scripts/bundle.sh`: builds `Diff Viewer.app`.
- `docs/`: the UI framework evaluation, and what may come later (`later.md`).

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), whichever you prefer. A contribution you submit is
under both, unless you say otherwise.

What others made keeps its own license, which is beside it:

| | License |
|---|---|
| Icons from [Lucide](https://lucide.dev) | [ISC, some MIT](crates/dv-app/assets/LICENSE-LUCIDE) |
| File icons from [Seti UI](https://github.com/jesseweed/seti-ui) | [MIT](crates/dv-app/assets/icons/files/LICENSE-SETI) |
| [Cascadia Code](https://github.com/microsoft/cascadia-code) | [OFL 1.1](crates/dv-app/assets/fonts/LICENSE-CASCADIA-CODE) |
| [Fira Code](https://github.com/tonsky/FiraCode) | [OFL 1.1](crates/dv-app/assets/fonts/LICENSE-FIRA-CODE) |
| [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) | [OFL 1.1](crates/dv-app/assets/fonts/LICENSE-JETBRAINS-MONO) |
| Code colours from [Primer](https://github.com/primer/primitives) | [MIT](crates/dv-app/assets/LICENSE-PRIMER) |
| [TypeScript](https://github.com/microsoft/TypeScript)'s compiler | [Apache 2.0](crates/dv-navigation/vendor/typescript-LICENSE.txt), with [notices](crates/dv-navigation/vendor/typescript-ThirdPartyNoticeText.txt) |
| [syntect](https://github.com/trishume/syntect), with changes | [MIT](vendor/syntect/LICENSE.txt) |
