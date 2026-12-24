<img src="crates/dv-app/assets/AppIcon.png" alt="Diff Viewer icon" width="96">

# Diff Viewer

A fast, native, read-only git diff viewer for macOS.

- Smooth scrolling, even in diffs with 200,000 changed lines
- Rendered Markdown diffs
- Go to definition and find references
- Review comments that coding agents can read and answer from the command line

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="A commit side by side: the files it changed on the left, the changed words marked in the code">
</picture>

## Install

Requires macOS 13 or later, [Rust](https://rustup.rs) 1.100 or later, and Xcode with the Metal toolchain
(`xcodebuild -downloadComponent MetalToolchain`).

```sh
git clone https://github.com/cimbolynets/diff-viewer.git
cd diff-viewer
scripts/bundle.sh --install
```

This installs Diff Viewer in `/Applications` and adds the `dv` command. Run `dv` in a repository to open
it.

## Documentation

- [User guide](docs/guide.md)
- [Development](docs/development.md)

## License

[MIT](LICENSE). Third-party components are listed in [third-party licenses](docs/third-party.md).
