<img src="crates/dv-app/assets/AppIcon.png" alt="Diff Viewer icon" width="96">

# Diff Viewer

A fast, native, read-only git diff viewer.

- Organize and review the work across multiple different projects and worktrees
- Rendered Markdown diffs
- Go to definition and find references
- Review comments that coding agents can read and answer from the command line

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="A commit side by side: the files it changed on the left, the changed words marked in the code">
</picture>

## Supported platforms

macOS 13 or later on Apple silicon.

## Install

Download the `.zip` from the [latest release](https://github.com/cimbolynets/diff-viewer/releases/latest)
and open the installer in it. It installs Diff Viewer in `/Applications` and adds the `dv` command.
Run `dv` in a repository to open it.

The installer is not notarized by Apple, so macOS blocks it at first. To allow it, open **System
Settings › Privacy & Security** and click **Open Anyway**.

You can also [build it from source](docs/development.md#building-and-running).

## Documentation

- [User guide](docs/guide.md)
- [Development](docs/development.md)

## License

[MIT](LICENSE). Third-party components are listed in [third-party licenses](docs/third-party.md).
