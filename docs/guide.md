# User guide

- [Keyboard shortcuts](#keyboard-shortcuts)
- [Command line](#command-line)
- [Comparing branches and commits](#comparing-branches-and-commits)
- [Reading a diff](#reading-a-diff)
- [Markdown preview](#markdown-preview)
- [Images](#images)
- [Search and filters](#search-and-filters)
- [Viewed files](#viewed-files)
- [Review comments](#review-comments)
- [Code navigation](#code-navigation)
- [Files and tabs](#files-and-tabs)
- [Settings](#settings)
- [Files on disk](#files-on-disk)

## Keyboard shortcuts

Press `?` in the app for the full list. The most common ones:

| Shortcut | Action |
|---|---|
| ⌘P | Go to a file |
| ⇧⌘P | Open the command palette |
| ⇧⌘E | Browse all files |
| J / K | Next / previous hunk |
| ⇧J / ⇧K | Next / previous file |
| M / ⇧M | Next / previous comment |
| U / ⇧U | Next / previous unread message |
| F / ⇧F | Fold the current file / all files |
| V / ⇧V | Mark the file as viewed / go to the next unviewed file |
| ⌥V | Show only what changed since the file was marked as viewed |
| C / ⇧C | Comment on the selection or reply / resolve or reopen a comment |
| S | Switch between split and unified view |
| P | Switch between the preview and the source of a Markdown or SVG file |
| ⌥Z | Toggle word wrap |
| ⌘+ / ⌘− / ⌘0 | Increase / decrease / reset the text size |
| ⌘1–⌘9 | Switch to a tab (⌘9 is the last one) |
| ⇧⌘T | Reopen the last closed tab |
| ⌃G | Go to a line |
| ⌘R | Fetch |

The shortcuts also work with Slovak and Ukrainian keyboard layouts.

On Linux, press Ctrl for ⌘, Alt for ⌥ and Shift for ⇧. These shortcuts are different there:

| macOS | Linux | Action |
|---|---|---|
| ⌘[ / ⌘] | Alt+← / Alt+→ | Go back / forward |
| ⇧⌘[ / ⇧⌘] | Ctrl+PgUp / Ctrl+PgDn | Switch to the previous / next tab |
| ⌘G / ⇧⌘G | F3 / Shift+F3 | Go to the next / previous match |
| ⌃1–⌃3 | Ctrl+Shift+1–3 | Open the files, commits or comments |
| ⌥⌘B | Ctrl+Shift+B | Show or hide the workspace sidebar |
| ⌥⌘[ / ⌥⌘] | Ctrl+Shift+[ / Ctrl+Shift+] | Collapse / expand all files |
| ⌥⌘C / ⌥⇧⌘C | Shift+Alt+C / Ctrl+Shift+C | Copy the file's full path / its path in the repository |
| ⌘↑ / ⌘↓ | Ctrl+Home / Ctrl+End | Scroll to the top / bottom |

## Command line

```sh
dv                      # open the current repository in the app
dv open --preset remote-pr --file src/a.rs --line 40
dv files --json         # list the changed files
dv diff --file src/     # print the patch
dv search 'TODO' --regex
dv log                  # list the commits in the comparison
dv info                 # list branches, worktrees and presets
dv comments             # list the review comments on the current branch
dv update               # update the app to the latest release
```

Run `dv help` for all commands, or `dv <command> --help` for the options of one.

## Comparing branches and commits

The bar above the diff has presets for common comparisons (⌥1–⌥5): uncommitted changes, the local
base branch, the remote base branch, the upstream branch and the remote pull request.

To compare something else, click **Base** or **Target** and pick a branch, tag or commit. ⌘L opens
the Compare window. It shows what each preset compares and, next to **Custom**, what you picked
yourself. It also sets whether to compare from the merge base or directly, and whether to include
uncommitted files. Each tab remembers the latter as you switch presets, and applies it wherever the
target is the branch you have checked out. On the base branch, the presets that would compare it with
itself are off.

A number next to a local base branch, such as ↓4, means that it is behind its upstream and that 4 of
the missing commits are already in the compared branch. Their changes show up in the diff as if they
belonged to that branch. Click **LOCAL** to compare with the remote base branch instead.

The diff refreshes automatically when files change. On a network drive, changes made on other computers
can take a few seconds longer. The scroll position, folded files and selected text are kept.

## Reading a diff

- **Folding:** click a file's header or press F. Deleted files are folded by default.
- **Long lines:** scroll sideways with a trackpad, with shift + mouse wheel or with the scrollbar, or
  turn on word wrap with ⌥Z.
- **Selecting:** drag to select text, double-click for a word and triple-click for a line. ⌘A selects
  the current file.
- **Copying:** ⌘C copies the selection, ⌥⌘C the file's full path and ⌥⇧⌘C its path in the repository.
- **More actions:** right-click the diff, a file, a folder or a commit.

The **Files**, **Commits** and **Comments** tabs are in the side panel (⌘B, or ⌃1–⌃3 to open one of
them). Click a commit to see only its changes, and use ⌥↑ and ⌥↓ to move between commits. ⌥⌘B shows or
hides the sidebar with repositories, branches and worktrees. Drag the edge of a panel to resize it, or
double-click the edge to reset its width.

## Markdown preview

Markdown files are shown rendered, with their changes marked. Press P, or click the book icon in the
header of a file, to switch between the preview and the source. To open Markdown files as source, turn
off **Settings › Reading › Markdown as preview**.

- In unified view, removed words are struck through and added words are highlighted. A paragraph that
  was mostly rewritten is shown twice, with the old version above the new one.
- In split view, the old version is on the left and the new one on the right. Unchanged and reworded
  paragraphs are aligned with each other. Everything else flows independently on each side.
- Changes that don't affect the rendered text, such as `*` replaced by `-` in a list, are collapsed
  into a single line. Click it to see them.
- Unchanged parts of the document are hidden. Click the button in a gap to show 20 more lines, or
  ⌥-click it to show them all.

Selecting, searching, commenting and moving between changes work as they do in the source. A comment
applies to the source lines of the selected text, or to the whole block if no text is selected. Copying
from unified view leaves out removed text, unless only removed text is selected.

Images are read from the repository, in the version being compared. Nothing is loaded from the
network: a remote image is replaced by a link. Basic HTML such as `<details>`, `<img>` and `<kbd>` is
rendered, and more complex HTML is shown as source.

## Images

Changed PNG, JPEG, GIF, WebP, BMP, ICO and TIFF files are shown as images, with the dimensions and the
file size of each version. The two versions are side by side at the same scale. **Swipe** in the header
of the file puts them on top of each other: drag the line between them to see more of one or the other.

An SVG file is shown as source. Press P, or click the book icon in its header, to see the image.

An image opened in its own tab is scaled down to fit. **100%** shows it at its full size: drag it, or
scroll, to move around. The checkerboard marks the transparent parts of an image.

Images larger than 24 MB, and other binary files, are only listed.

## Search and filters

⌘F searches the current file. ⇧⌘F searches the whole diff or the whole repository.

The filter menu next to the search field hides files from the diff, the file tree and the search
results. Clear the checkbox of a kind of file, such as tests or lock files, to hide it in every tab.
A filter typed in the menu applies to the current tab only:

| Filter | Shows |
|---|---|
| `api` | Paths that contain "api" |
| `*.ts *.tsx` | File names that match either pattern |
| `src/*/x.ts` | Paths that match the whole pattern (when it contains a `/`) |
| `!legacy` | Everything except paths that contain "legacy" |

## Viewed files

Press V, or tick **Viewed** in a file's header, to mark the file as viewed and fold it. To mark a whole
folder, right-click it in the file tree. A file stays marked after new commits and rebases, as long as
its own changes stay the same.

If the changes in a viewed file do change, its header shows **New since viewed**. Click it or press ⌥V
to see only the new changes. Changes that come only from the base branch are left out.

To remove all marks, run **Clear viewed marks** from the command palette (⇧⌘P).

## Review comments

To add a comment, click the plus next to a line, or select some lines and press C. ⌘↩ saves it. Esc
closes the editor and keeps the draft.

Comments belong to a branch and stay attached to their code when it moves, also after renames, rebases
and amended commits. If the code itself changes, the comment shows the original lines.

The **Comments** tab lists all comments on the branch, including those on files outside the current
diff, which are dimmed. Links in comments work for lines (`src/queue.ts:104`), commits (`6960e94`) and
ranges of commits (`6960e94..a1b2c3d`).

**Since your comments**, in the **Commits** tab, shows everything that changed after your last comment
as a single diff. It also works after a rebase.

### Working with coding agents

Agents read and answer comments from the command line:

```sh
dv comments                        # open comments on this branch, with their code (--json)
dv comments 7                      # a single comment, with all its replies
dv comments --all                  # include resolved comments
dv reply 7 'Why not a set here?'   # reply without resolving
dv resolve 7 'Uses a set now.'     # resolve with an explanation
```

To have an agent use them when asked to "address my comments", add this to `CLAUDE.md` or `AGENTS.md`:

```md
## Review comments

I leave review comments in Diff Viewer. When I ask you to address them, run `dv comments` for
the open ones on this branch. Do what each one asks, then run `dv resolve N 'what you did'`.
If you disagree or need an answer, run `dv reply N '…'` instead and leave it open.
```

Agents can also review code and add comments of their own:

```sh
dv comment src/a.ts:12-15 'Same as `sum` in src/b.ts:4.'   # on current lines
dv comment --old src/a.ts:9 'Was this needed?'             # on removed lines
dv comments --agents                                       # include comments written by agents
```

By default, `dv comments` doesn't list comments written by agents, only how many there are. Once you
reply to one, it is listed like your own.

Unread messages from agents are marked **New**. Press U to go through them.

Claude Code signs its messages as Claude, and other agents set their name with `--as NAME`. Register an
agent to give it an avatar:

```sh
dv agents add Claude --avatar ~/Pictures/claude.svg
dv agents                          # list the registered agents
dv agents remove Claude            # remove the agent and keep its messages
```

## Code navigation

Hover over a name to see its definition. In the settings, the definition can also be shown only while ⌘
is held, or not at all. While a language server is still reading the project, you see its progress
instead, and if it can't answer, the reason.

| Shortcut | Action |
|---|---|
| D, F12 or ⌘-click | Go to the definition |
| R or ⇧F12 | List the references |
| ⇧R | Search for the name in the whole repository |
| ⌘[ / ⌘] | Go back / forward |

TypeScript and JavaScript are supported out of the box, in any commit. Other languages use a language
server and work in the working tree, and in a commit that is checked out without local changes.
rust-analyzer (Rust), ty (Python) and gopls (Go) are used if they are installed, and downloaded on
first use if not. rust-analyzer also needs Rust itself (`cargo`) to read a project.

> [!NOTE]
> Language servers can run a project's build scripts and macros. They start when you first look up a
> name in their language. You can turn them off for a repository in **Settings › Code navigation ›
> Repositories**.

### Language servers

**Settings › Code navigation** lists the languages. Click one to see its server:

- **Program** chooses between the version installed by the app and your own. The app's version can be
  updated or uninstalled here.
- **Arguments** are added to the ones the app uses.
- **Settings** is a JSON object in the server's own format. It is merged into the settings the app
  uses. For example, rust-analyzer reads a project with all its features, and with
  `{"cargo": {"features": ["server"]}}` only with that one.
- **Status** shows which project the server is running in and how much memory it uses. A stopped server
  starts again when you next look something up.
- **Build output** is what the server has built in the app's [cache folder](#files-on-disk). Clearing it
  is safe, but the next start takes longer.

**Add language…** adds other language servers. Swift and Lua come with everything filled in and only
need their server to be installed (`sourcekit-lsp`, which is part of Xcode, and `lua-language-server`).
For any other language, choose **Other…** and enter the file extensions and the program. In the
arguments, `{project}` is replaced by a name that is unique to the project's folder.

Some servers, such as clangd, write their index into the repository, or leave out uses in files they
haven't read yet.

## Files and tabs

⌘P opens any file in the repository. ↩ shows a changed file in the diff and any other file in a tab,
⌘↩ opens the whole file in a permanent tab, and ⌥↩ opens it in the external editor. Add a line number
to jump to it: `queue.ts:104`, or `:104` for the current file.

Files open in a temporary tab with a slanted title, which the next file replaces. Double-click the tab
to keep it.

In a narrow window, all tabs but the current one shrink to two letters. Point at one to see its full
name.

Tabs are kept when you quit the app. The next time, each one opens at the same place in the code and in
the file tree.

When a whole file is open, ⌥↑ and ⌥↓ switch between its versions in the comparison. ⌘L opens it at any
other branch, tag or commit.

## Settings

Press ⌘, to open the settings. They cover the theme, light and dark appearance, background, fonts, word
wrap, Markdown preview, scrolling, the external editor (⌘E) and code navigation. **Reset** next to a
section's title restores its defaults. The version of the app is at the top.

There are three themes, each with a light and a dark look, and any background goes with each of them:

- **Default** shows code on a plain page, and the background around it, faint in the side panels.
- **Mural** shows the background behind the code and in the side panels too, fainter the busier it is, for
  text to stay readable.
- **Spotlight** is gray, the background included, except for what changed.

Code can be shown in any monospaced font that is installed, or in Cascadia Code, Fira Code or JetBrains
Mono, which come with the app. **Add font file…** at the end of the list adds a `.ttf`, `.otf` or `.ttc`
file without installing it: the app keeps a copy in its data folder.

The settings are stored in `settings.json` in the app's [data folder](#files-on-disk):

```json
{
  "theme": "default",
  "appearance": "system",
  "editor": "zed {file}:{line}",
  "code_font": "Fira Code",
  "code_font_size": 12
}
```

`editor` is the command that opens a file, where `{file}` and `{line}` are replaced by the file's path
and the line number. An app chosen in the settings is stored in `editor_app` and takes precedence.

## Files on disk

Diff Viewer never changes the files, branches or commits of a repository. The only command it runs
that updates one is `git fetch`, when you press **Fetch**. Git itself may also write to the `.git`
folder while the app reads from it: in a partial clone it downloads missing files, and it can update
the timestamps of a shared index or of existing objects.

| Folder | macOS | Linux | Contents |
|---|---|---|---|
| Data | `~/Library/Application Support/Diff Viewer` | `~/.local/share/diff-viewer` | Settings, added fonts and backgrounds, open tabs, comments, viewed marks, downloaded language servers and the error log, `dv.log` |
| Cache | `~/Library/Caches/Diff Viewer` | `~/.cache/diff-viewer` | Build output of language servers |

On Linux, `XDG_DATA_HOME` and `XDG_CACHE_HOME` are respected.

To uninstall the app, delete these folders and the app itself:

- **macOS:** `/Applications/Diff Viewer.app`, and `dv` in `/opt/homebrew/bin` or `/usr/local/bin`
- **Linux:** `~/.local/lib/diff-viewer`, `dv` in `/usr/local/bin` or `~/.local/bin`, and
  `~/.local/share/applications/diff-viewer.desktop`, or `sudo apt remove diff-viewer` if you installed
  the `.deb` file
