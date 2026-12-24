# Development

## Build and run

`scripts/bundle.sh` builds `Diff Viewer.app` into `target/bundle`; with `--install` it also copies it
to `/Applications` and links `dv`. While working on it, run it in the terminal, with a state of its
own so that the installed app's settings, tabs and comments are left alone:

```sh
DV_STATE_DIR=/tmp/dv cargo run -p dv-app -- open PATH --foreground
```

With `--features dev-tools`, `DV_SCRIPT` drives the app and saves screenshots, for checking the
interface without touching it. Its steps are listed in `crates/dv-app/src/dev.rs`.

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

## Performance

What a frame costs with a lot to show (hundreds of branches, a thousand comments), to compare
before and after a change to what is drawn:

```sh
cargo test --release -p dv-app --features dev-tools e2e::frames::frames -- --ignored --nocapture
```

`bench-run` opens the app on a large diff, scrolls, jumps and searches in it, and reports the first
frame, the frame rate and the memory used. Given several builds, it takes turns between them:

```sh
git clone https://github.com/vitejs/vite bench/repos/vite
cargo build --release -p dv-app --features bench
cargo run --release -p dv-bench --bin bench-run -- --out bench/results/latest app=target/release/dv
```

`DV_REPO`, `DV_BASE` and `DV_TARGET` choose another diff.

## Layout

- `crates/dv-core`: git access, diff parsing, the document model, search, review comments.
- `crates/dv-app`: the GPUI app (`dv`).
- `crates/dv-navigation`: definitions and references: the TypeScript compiler (in JavaScriptCore, in
  a process of its own) and language servers.
- `crates/dv-cli`: `dv`'s command line and the socket the app listens on.
- `crates/dv-bench`: the performance harness (`bench-run`, over the vite clone in
  `bench/repos/`).
- `scripts/bundle.sh`: builds `Diff Viewer.app`.
- `vendor/syntect`: the highlighter, with changes that its `Cargo.toml` tells of.
- `crates/dv-navigation/vendor`: the TypeScript compiler, and how to get another version of it.

GPUI and GPUI Kit are pinned to exact releases: a newer one can change what the app draws.
