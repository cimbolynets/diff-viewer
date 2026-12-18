# UI framework spikes

Throwaway prototypes that render the same diff view in different UI frameworks, so we
can compare how well each can build the approved mockup and how it performs on a large
diff, with and without CPU throttling. Everything that is not UI (git, parsing,
highlighting, search, the benchmark scenario and the theme) comes from `dv-core` and
`dv-bench` and is identical across spikes.

## Layout

`spikes/<framework>/` is its own Cargo workspace (an empty `[workspace]` table) so each
framework's dependency tree stays separate. It depends on the shared crates by path:

```toml
dv-core = { path = "../../crates/dv-core" }
dv-bench = { path = "../../crates/dv-bench" }
```

Binary name: `spike-<framework>`. Build with `cargo build --release`.

## What every spike renders

Window 1440 × 900 logical px (`dv_bench::WINDOW_SIZE`), background `theme::BG_WINDOW`.
All colors and sizes come from `dv_bench::theme`. UI font: system UI font at
`FONT_UI_SIZE`; code: a monospace font (SF Mono or Menlo) at `FONT_MONO_SIZE`.

1. **Top bar** (`TOP_BAR_HEIGHT`, `BG_BAR`): a search text field (shows the current query;
   typing into it is required in interactive mode) and a label `"<n> matches"` /
   `"<n> rows"`.
2. **Side panel** (`SIDE_PANEL_WIDTH`, `BG_PANEL`) on the left: the file tree from
   `dv_core::tree::FileTree::rows` (all folders open), virtualized, one row per
   `ROW_HEIGHT`. Folder rows: indent `depth * TREE_INDENT`, label, right-aligned
   `+additions` (`FG_ADD_COUNT`) and `−deletions` (`FG_DEL_COUNT`). File rows: status
   letter in `theme::status` color, file name, the same counts. Clicking a file row
   scrolls the diff to that file's header (`doc.file_rows[file]`).
3. **Diff pane**: every row of `doc.rows`, virtualized, uniform height `ROW_HEIGHT`
   (only visible rows may be built). Rows clip horizontally; no wrapping.
   - `FileHeader`: `BG_FILE_HEADER`, status letter, directory part in `FG_DIM`, file
     name in `FG_TEXT` (semibold if the framework supports it), `+a −d` counts.
   - `HunkHeader`: `BG_HUNK_HEADER`, `doc.hunk_label(row)` + section text in `FG_HUNK`, mono.
   - `Line`: old line number and new line number columns (`GUTTER_WIDTH` each,
     right-aligned, `FG_LINE_NO`, empty when 0), sign column (`SIGN_WIDTH`), then the code.
     Colors from `theme::line_colors(kind)` (row and gutter backgrounds). The code is
     `text = doc.display_text(i)` (capped at `MAX_DISPLAY_BYTES`: never lay out a full
     200k-char minified line), drawn as styled runs from `theme::runs(text, doc.highlights.line(i),
     doc.emphasis[i], theme::emphasis_bg(kind), search.for_row(row))`: each run has its
     own foreground and optional background. Tabs: replace with 4 spaces only if the
     framework cannot render them.
   - `Card`: `doc.card_label(file)` in `FG_DIM`, italic if supported.
   - **Sticky header**: the `FileHeader` of `doc.file_at_row(top_row)` stays pinned at
     the top of the diff pane while its file scrolls.
4. **Scrolling**: mouse wheel / trackpad scrolling must work in interactive mode.

## Search

When the query changes, run `dv_core::search::search(&doc, query, Default::default())`
once and keep the result; rendering uses `result.for_row(row)` for visible rows. Show
`result.matches.len()` in the top bar.

## Benchmark mode

```rust
let mut bench = dv_bench::Bench::from_env("<framework>"); // None = interactive
let (repo, spec) = dv_bench::fixture();
let (doc, timings) = dv_core::DiffDocument::load(&repo, &spec)?; // before the window opens
if let Some(b) = bench.as_mut() { b.loaded(timings, doc.rows.len()); }
```

Then, on **every frame** while benchmarking:

1. `let s = bench.frame();` (before laying out the diff view),
2. set the diff scroll offset to `s.top_row * ROW_HEIGHT` and the query to `s.query`
   (run the search when it changes),
3. if `s.done`, exit the process (`std::process::exit(0)`; the report is already written),
4. request the next frame immediately (continuous redraw, synced to the display).

Optionally call `bench.record_work(duration)` with the time spent building and painting
the frame, if the framework makes that measurable.

The window must come to the front and stay visible: macOS stops rendering hidden or
fully occluded windows. In benchmark mode keep it above all other windows (GPUI
`WindowKind::PopUp`, eframe `with_always_on_top`, Qt `WindowStaysOnTopHint`, AppKit
`.floating` level) and turn off framework frame caps for inactive windows and Low Power
Mode (GPUI `inactive_frame_interval` / `low_power_frame_interval = None`).

Check that text actually renders before trusting numbers: GPUI 0.3 needs `gpui_platform`
with the `font-kit` feature on macOS, otherwise it silently uses a no-op text system.

## Run

```sh
cargo build --release -p dv-bench
./target/release/bench-run --out bench/results/<date> --runs 3 \
  gpui=spikes/gpui/target/release/spike-gpui egui=spikes/egui/target/release/spike-egui
```

`throttled` runs use `taskpolicy -b` (efficiency cores only, ≈3.6× slower per thread on
the M5 Pro).
