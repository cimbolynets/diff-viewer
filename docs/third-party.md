# Third-party licenses

This repository includes the following third-party code and assets, which are distributed under their
own licenses:

| Component | License |
|---|---|
| Icons from [Lucide](https://lucide.dev) | [ISC, some MIT](../crates/dv-app/assets/LICENSE-LUCIDE) |
| File icons from [Seti UI](https://github.com/jesseweed/seti-ui) | [MIT](../crates/dv-app/assets/icons/files/LICENSE-SETI) |
| [Cascadia Code](https://github.com/microsoft/cascadia-code) | [OFL 1.1](../crates/dv-app/assets/fonts/LICENSE-CASCADIA-CODE) |
| [Fira Code](https://github.com/tonsky/FiraCode) | [OFL 1.1](../crates/dv-app/assets/fonts/LICENSE-FIRA-CODE) |
| [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) | [OFL 1.1](../crates/dv-app/assets/fonts/LICENSE-JETBRAINS-MONO) |
| Syntax highlighting colors from [Primer](https://github.com/primer/primitives) | [MIT](../crates/dv-app/assets/LICENSE-PRIMER) |
| [TypeScript](https://github.com/microsoft/TypeScript) compiler | [Apache 2.0](../crates/dv-navigation/vendor/typescript-LICENSE.txt), with [notices](../crates/dv-navigation/vendor/typescript-ThirdPartyNoticeText.txt) |
| [syntect](https://github.com/trishume/syntect) (patched) | [MIT](../vendor/syntect/LICENSE.txt) |
| [GPUI](https://github.com/zed-industries/gpui) (patched) | [Apache 2.0](../vendor/gpui/LICENSE-APACHE) |
| [wgpu-hal](https://github.com/gfx-rs/wgpu) (patched) | [MIT](../vendor/wgpu-hal/LICENSE.MIT) |

Rust dependencies are listed in `Cargo.lock` and are not part of this repository. One of them,
[two-face](https://github.com/CosmicHorrorDev/two-face), provides the syntaxes from
[bat](https://github.com/sharkdp/bat). `crates/dv-core/build.rs` leaves out those without a license
that allows them to be included.

On Linux, the app also contains [V8](https://v8.dev), whose licenses and those of its parts are in
[`scripts/licenses/v8.txt`](../scripts/licenses/v8.txt).

The app from a release contains the licenses of all its components: on macOS in
`Diff Viewer.app/Contents/Resources`, on Linux beside the program, or in
`/usr/share/doc/diff-viewer/copyright` if it was installed from a `.deb` file.
