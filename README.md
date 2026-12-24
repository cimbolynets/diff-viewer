# Diff Viewer

A native, read-only git diff viewer for macOS. It scrolls smoothly through diffs of 200,000 lines,
shows Markdown as it reads, and takes review comments that coding agents read and answer from the
command line.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dark.png">
  <img src="docs/images/light.png" alt="A commit side by side: the files it changed on the left, the changed words marked in the code">
</picture>

## Install

Needs macOS 13+, [Rust](https://rustup.rs) 1.100+, and Xcode with its Metal toolchain
(`xcodebuild -downloadComponent MetalToolchain`).

```sh
git clone https://github.com/cimbolynets/diff-viewer.git
cd diff-viewer
scripts/bundle.sh --install
```

Then run `dv` in a repository, or open Diff Viewer from `/Applications`.

## More

[Guide](docs/guide.md) · [Development](docs/development.md) · [Third-party parts](docs/third-party.md)

Licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), whichever you prefer.
