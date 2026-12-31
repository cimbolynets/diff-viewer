# Development

## Building and running

Building requires [Rust](https://rustup.rs) 1.100 or later and:

- **macOS:** Xcode with the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`)
- **Linux:** a C compiler, pkg-config and the headers of these libraries, on Debian and Ubuntu:

  ```sh
  sudo apt install build-essential pkg-config libfontconfig-dev libfreetype-dev libwayland-dev \
    libx11-xcb-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev
  ```

```sh
git clone https://github.com/cimbolynets/diff-viewer.git
cd diff-viewer
scripts/bundle.sh --install
```

`scripts/bundle.sh` builds the app in `target/bundle`. With `--install`, `scripts/install.sh` puts it
where it installs releases, in place of the version there, and links the `dv` command.

To run a development build:

```sh
DV_STATE_DIR=/tmp/dv cargo run -p dv-app -- open PATH --foreground
```

`DV_STATE_DIR` keeps its settings, tabs and comments separate from those of the installed app.

Builds with `--features dev-tools` can be controlled by a script in `DV_SCRIPT`, for example to take
screenshots. The available steps are documented in `crates/dv-app/src/dev.rs`.
The step `gallery` shows every shared piece of the interface (`ui.rs`) in each of its states.

## Tests

```sh
cargo test -p dv-platform                  # what the app needs of the operating system
cargo test -p dv-core                      # git, parsing, document model, search, comments
cargo test -p dv-cli                       # command line and socket
cargo test -p dv-navigation                # definitions and references
cargo test -p dv-navigation --features v8  # the same on macOS, with the script engine of the others
cargo test -p dv-app --features dev-tools  # the app, including end-to-end tests
```

`.github/workflows/tests.yml` runs them on Linux (x64 and Arm) and on macOS for every push, with
Clippy.

On Linux, the build downloads V8 from its GitHub releases. This makes it use a copy whose checksum is
checked:

```sh
export $(scripts/v8.sh target/v8)
```

On macOS, this compares how the renderer of Linux draws the glass with how Metal does:

```sh
cargo test -p dv-app --features dev-tools,wgpu glass
```

The end-to-end tests in `crates/dv-app/src/e2e` run the whole app without opening a window, using
GPUI's test platform and temporary repositories. Those in `walks.rs` take random steps in a tab and
its repository and check what the tab knows after each. To take more of them:

```sh
DV_WALKS=200 cargo test -p dv-app --features dev-tools e2e::walks
```

## Building a release

```sh
cargo install --locked cargo-about --features cli
scripts/package.sh
```

This builds the files that are attached to releases, in `target/bundle`, for the system and processor it
runs on:

| System | Files |
|---|---|
| macOS | `Diff-Viewer-<version>-arm64.tar.gz` |
| Linux | `Diff-Viewer-<version>-linux-<x64 or arm64>.tar.gz` with its `.sha256`, and `diff-viewer_<version>_<amd64 or arm64>.deb` |

A program for Linux runs with the version of glibc it was built with or a newer one. Build it on
Ubuntu 24.04, the oldest system the README names.

The app includes the licenses of everything it contains, which `scripts/licenses.py` collects. Those of
V8 are kept in `scripts/licenses/v8.txt`: run `scripts/licenses/v8.py` when its version changes.

`.github/workflows/packages.yml` builds the files for Linux on GitHub, for both processors, and keeps them
with its run.

`scripts/install.sh`, which the README's install command and `dv update` run from the `main` branch,
installs the app from the latest release's files. It relies on the names of the release's tag
(`v<version>`) and files, so every release needs those for all systems. The app is not notarized by
Apple, so macOS blocks a copy downloaded with a browser. It doesn't block what the script downloads.

### Pre-releases

A version with a hyphen, such as `1.2.0-alpha.1`, is a pre-release. It builds an app of its own, **Diff
Viewer Alpha**, with a green icon, the command `dv-alpha`, and its own settings, tabs, comments and
language servers. It can be installed and open beside the normal one. Its names are in
`crates/dv-platform/src/names.rs`, `scripts/names.sh` and `scripts/install.sh`.

Its files on GitHub go into a release that is marked as a pre-release, with a tag such as
`v1.2.0-alpha.1`. This installs the newest pre-release, with the script of that tag, and
`dv-alpha update` updates to a newer one:

```sh
curl -fsSL https://raw.githubusercontent.com/cimbolynets/diff-viewer/v1.2.0-alpha.1/scripts/install.sh | sh -s -- --pre-release
```

It is removed [as the normal one is](guide.md#files-on-disk): its files are in the same folders, and have
`Diff Viewer Alpha`, `diff-viewer-alpha` or `dv-alpha` in place of the names there.

## Performance

To measure how long frames take with hundreds of branches and a thousand comments:

```sh
cargo test --release -p dv-app --features dev-tools e2e::frames::frames -- --ignored --nocapture
```

`e2e::frames::transitions` measures the time and the instructions it takes to open a commit, go back
to all changes and refresh in a diff of 200,000 lines. The instructions, counted on macOS only, are the
ones to compare: they hardly depend on what else the computer is doing.

`bench-run` opens the app with a large diff, scrolls and searches through it, and reports the time to
the first frame, the frame rate and the memory use. It accepts several `NAME=BINARY` pairs to compare
builds:

```sh
git clone https://github.com/vitejs/vite bench/repos/vite
cargo build --release -p dv-app --features bench
cargo run --release -p dv-bench --bin bench-run -- --out bench/results/latest app=target/release/dv
```

To use a different diff, set `DV_REPO`, `DV_BASE` and `DV_TARGET`.

## Project structure

| Path | Contents |
|---|---|
| `crates/dv-core` | Git access, diff parsing, document model, search and comments |
| `crates/dv-app` | The GPUI app |
| `crates/dv-navigation` | Code navigation: the TypeScript compiler and language servers |
| `crates/dv-cli` | The `dv` command line and the socket it uses to talk to the app |
| `crates/dv-platform` | What the other crates need of the operating system |
| `crates/dv-bench` | Benchmarks |
| `vendor` | Patched copies of syntect, of three of GPUI's crates and of wgpu-hal; the changes are described in their `Cargo.toml` |

GPUI and GPUI Kit are pinned to exact versions, because updates can change how the app renders.

### Operating systems

The code of the app doesn't call the operating system directly. It uses interfaces (Rust traits),
and each system has its own implementation of them. They are in three places:

- `crates/dv-platform`: files, processes, folders, the socket, programs and updates
- `crates/dv-app/src/system`: what involves GPUI, such as the window, editors and fonts
- `crates/dv-navigation/src/typescript`: the script engine that runs the TypeScript compiler

The tests in `crates/dv-platform/tests` describe what every implementation has to do. One of them,
`names.rs`, fails when other code names a system, has the path of one of its folders or programs, or
uses `libc` or `std::os`.

## Contributing

Contributions are licensed under the project's [MIT license](../LICENSE).
