# Development

## Building and running

Building requires [Rust](https://rustup.rs) 1.100 or later and Xcode with the Metal toolchain
(`xcodebuild -downloadComponent MetalToolchain`).

```sh
git clone https://github.com/cimbolynets/diff-viewer.git
cd diff-viewer
scripts/bundle.sh --install
```

`scripts/bundle.sh` builds `target/bundle/Diff Viewer.app`. With `--install`, it puts the app into
`/Applications` instead and links the `dv` command.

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

This builds `target/bundle/Diff-Viewer-<version>-arm64.tar.gz`, the file that is attached to releases,
with the app in it. The app includes the licenses of everything it contains, which
`scripts/licenses.py` collects.

`scripts/install.sh`, which the README's install command and `dv update` run from the `main` branch,
installs the app from the latest release's file. It relies on the names of the release's tag
(`v<version>`) and file. The app is not notarized by Apple, so macOS blocks a copy downloaded with a
browser. It doesn't block what the script downloads.

## Performance

To measure how long frames take with hundreds of branches and a thousand comments:

```sh
cargo test --release -p dv-app --features dev-tools e2e::frames::frames -- --ignored --nocapture
```

`e2e::frames::transitions` measures the time and the instructions it takes to open a commit, go back
to all changes and refresh in a diff of 200,000 lines. The instructions are the ones to compare: they
hardly depend on what else the computer is doing.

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
