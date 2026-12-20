# Bundled TypeScript 6.0.3

The artifacts here come from Microsoft's `typescript@6.0.3` npm package.
`typescript.js.gz` is the unmodified compiler and language service.
`typescript-libs.json.gz` contains the package's standard `lib*.d.ts` sources
keyed by file name. Both are gzip-compressed with fixed headers and embedded in
the application. The original license and third-party notices are included.

To reproduce the artifacts from the repository root, run:

```sh
python3 crates/dv-navigation/vendor/refresh-typescript.py
```

The refresh requires network access and verifies the archive against the pinned
SHA-512 integrity from the npm registry before reading the artifacts. Building
and running the provider require no npm install, Node.js, or download.
