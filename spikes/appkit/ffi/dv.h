// C ABI of the Rust core for the AppKit spike (implemented in src/lib.rs).
//
// Pull-based: the UI asks for the rows it is about to draw. Call everything from the
// thread that called dv_open (the main thread). Pointers handed out are owned by Rust:
// "document" pointers stay valid until dv_close, "scratch" pointers until the next call
// of the same function. Strings are UTF-8 and not NUL-terminated. Colors are 0xRRGGBB.

#ifndef DV_H
#define DV_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct DvApp DvApp;

typedef struct {
    float row_height, window_width, window_height;
    float font_ui_size, font_mono_size, gutter_width, sign_width, side_panel_width, top_bar_height, tree_indent;
    uint32_t bg_window, bg_panel, bg_bar, bg_file_header, bg_hunk_header, bg_input, border;
    uint32_t fg_text, fg_dim, fg_line_no, fg_hunk, fg_add_count, fg_del_count;
} DvTheme;

typedef enum __attribute__((enum_extensibility(closed))) DvRowKind : uint8_t {
    DvRowKindFileHeader = 0,
    DvRowKindHunkHeader = 1,
    DvRowKindLine = 2,
    DvRowKindCard = 3,
} DvRowKind;

// A styled run of a line's text (dv_bench::theme::runs).
typedef struct {
    uint32_t start, end;     // byte range into the text
    uint32_t start16, end16; // the same range in UTF-16 code units
    uint32_t fg, bg;
    bool has_bg;
} DvRun;

typedef struct {
    DvRowKind kind;
    uint32_t file;
    // Line rows: line numbers (0 = empty), backgrounds and sign (document).
    uint32_t old_no, new_no;
    uint32_t row_bg, gutter_bg;
    bool has_row_bg, has_gutter_bg;
    const uint8_t *sign;
    size_t sign_len;
    // Line: display text (document). HunkHeader: label + section, Card: label (scratch).
    const uint8_t *text;
    size_t text_len;
    // Line rows: styled runs covering the text (scratch).
    const DvRun *runs;
    size_t run_count;
} DvRow;

typedef struct {
    const uint8_t *path; // document
    size_t path_len;
    size_t dir_len;      // bytes of the directory part, including the trailing '/'
    uint8_t status;      // 'A', 'D', 'M', 'R' or 'C'
    uint32_t status_color;
    uint32_t additions, deletions;
} DvFile;

typedef struct {
    uint32_t depth;
    bool is_dir;
    uint32_t file;       // file rows only
    const uint8_t *label; // document
    size_t label_len;
    uint64_t additions, deletions;
    uint8_t status;      // file rows only
    uint32_t status_color;
} DvTreeRow;

typedef struct {
    double top_row;       // fractional row index at the top of the diff viewport
    const uint8_t *query; // static
    size_t query_len;
    bool done;            // the report is written: exit now
} DvFrame;

// Starts the benchmark clock (DV_BENCH_OUT), loads the diff (DV_REPO, DV_BASE, DV_TARGET)
// and builds the file tree. NULL if loading failed (the error is printed).
DvApp *dv_open(void);
void dv_close(DvApp *app);
DvTheme dv_theme(void);
bool dv_is_bench(const DvApp *app);

uint32_t dv_row_count(const DvApp *app);
bool dv_row(DvApp *app, uint32_t row, DvRow *out);
bool dv_file(const DvApp *app, uint32_t file, DvFile *out);
uint32_t dv_file_row(const DvApp *app, uint32_t file);
uint32_t dv_file_at_row(const DvApp *app, uint32_t row);

uint32_t dv_tree_count(const DvApp *app);
bool dv_tree_row(const DvApp *app, uint32_t index, DvTreeRow *out);

// Runs the search when the query changed; returns whether it changed.
bool dv_set_query(DvApp *app, const uint8_t *query, size_t len);
uint64_t dv_match_count(const DvApp *app);

// Benchmark: call once per display frame before updating the view (false when not
// benchmarking), then dv_bench_frame_end once the frame is painted (records work time).
bool dv_bench_frame(DvApp *app, DvFrame *out);
void dv_bench_frame_end(DvApp *app);

#endif
