<img src="crates/dv-app/assets/AppIcon.png" alt="Diff Viewer icon" width="96">

# Diff Viewer

A fast, native, lean git diff viewer.

- Organize and review the work across multiple different projects and worktrees
- Filter out the noise, review what matters
- Review markdown changes in a readable form
- Go to definition and find references
- Powerful CLI for coding agents to interact with the application

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="A commit side by side: the files it changed on the left, the changed words marked in the code">
</picture>

## Why another diff viewer?

 There are a couple of other projects which are very close in terms of functionality and look, but they still didn't feel right for me. I wanted to make a tool that looks good, feels good and doesn't feel bloated, so no advanced features for AI agents are planned at the moment. The only way for AI agents to interact with the application is CLI - agents can figure out how to properly use it for themselves and you can create your own skills based on how you work.

## Supported platforms

- macOS 13 or later on Apple silicon
- Linux on x64 and Arm with glibc 2.39 and Git 2.43 or later, such as Ubuntu 24.04, Debian 13 and
  Fedora 40

Windows support coming soon.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/cimbolynets/diff-viewer/main/scripts/install.sh | sh
```

This [script](scripts/install.sh) installs the latest release, in `/Applications` on macOS and in your
home folder on Linux, and adds the `dv` command. Run `dv` in a repository to open it, and `dv update`
to update it.

On Debian and Ubuntu, you can install the `.deb` file of the
[latest release](https://github.com/cimbolynets/diff-viewer/releases/latest) instead, and update with
a newer one.

You can also [build it from source](docs/development.md#building-and-running).

## Documentation

- [User guide](docs/guide.md)
- [Development](docs/development.md)

## License

[MIT](LICENSE). Third-party components are listed in [third-party licenses](docs/third-party.md).
