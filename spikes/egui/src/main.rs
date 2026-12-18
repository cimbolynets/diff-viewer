//! egui spike: the shared diff view (see spikes/README.md).

use dv_bench::theme;
use dv_bench::{Bench, ROW_HEIGHT};
use dv_core::search::{SearchResult, search};
use dv_core::tree::{FileTree, TreeRow, TreeRowKind};
use dv_core::{DiffDocument, RowKind};
use eframe::egui::epaint::text::VariationCoords;
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Frame, Galley, Key, Margin, Painter, Rect, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2, pos2, vec2,
};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

const ACCENT: u32 = 0x0a84ff;
const MONO_BOLD: &str = "mono-bold";

fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

struct Fonts {
    ui: FontId,
    mono: FontId,
    counts: FontId,
    status: FontId,
    tree_status: FontId,
    semibold: VariationCoords,
}

impl Fonts {
    fn new() -> Fonts {
        let bold = FontFamily::Name(MONO_BOLD.into());
        Fonts {
            ui: FontId::proportional(theme::FONT_UI_SIZE),
            mono: FontId::monospace(theme::FONT_MONO_SIZE),
            counts: FontId::monospace(11.0),
            status: FontId::new(11.0, bold.clone()),
            tree_status: FontId::new(10.5, bold),
            semibold: VariationCoords::new([(b"wght", 600.0)]),
        }
    }
}

/// A read-only system font file, memory-mapped rather than copied.
fn system_font(path: &str, index: u32) -> Option<Arc<FontData>> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: a system font file that nothing modifies while we run.
    let map = unsafe { memmap2::Mmap::map(&file) }.ok()?;
    Some(Arc::new(FontData::from_blob(Arc::new(map), index)))
}

/// SF Pro for the UI, Menlo (regular and bold) for code; egui's bundled fonts stay as fallbacks.
fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::default();
    let mut bold = defs.families[&FontFamily::Monospace].clone();
    for (name, path, index, family) in [
        ("sf", "/System/Library/Fonts/SFNS.ttf", 0, FontFamily::Proportional),
        ("menlo", "/System/Library/Fonts/Menlo.ttc", 0, FontFamily::Monospace),
        ("menlo-bold", "/System/Library/Fonts/Menlo.ttc", 1, FontFamily::Name(MONO_BOLD.into())),
    ] {
        let Some(data) = system_font(path, index) else { continue };
        defs.font_data.insert(name.to_owned(), data);
        match family {
            FontFamily::Name(_) => bold.insert(0, name.to_owned()),
            f => defs.families.get_mut(&f).expect("default family").insert(0, name.to_owned()),
        }
    }
    defs.families.insert(FontFamily::Name(MONO_BOLD.into()), bold);
    ctx.set_fonts(defs);
}

fn install_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        let v = &mut s.visuals;
        v.panel_fill = c(theme::BG_WINDOW);
        v.extreme_bg_color = c(theme::BG_INPUT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c(theme::BORDER));
        v.widgets.noninteractive.fg_stroke.color = c(theme::FG_TEXT);
        v.selection.bg_fill = c(ACCENT).gamma_multiply(0.5);
        v.text_cursor.stroke.color = c(theme::FG_TEXT);
    });
}

/// Single-row layout that is cut at `width` (rows clip; nothing wraps).
fn clipped(width: f32) -> LayoutJob {
    LayoutJob {
        wrap: TextWrapping { max_width: width.max(0.0), max_rows: 1, break_anywhere: true, overflow_character: None },
        break_on_newline: false,
        ..Default::default()
    }
}

fn text_format(font_id: &FontId, color: u32) -> TextFormat {
    TextFormat::simple(font_id.clone(), c(color))
}

/// Paints `galley` at `x`, vertically centered in `row`.
fn paint_at(p: &Painter, x: f32, row: Rect, galley: Arc<Galley>) {
    let y = row.center().y - galley.size().y / 2.0;
    p.galley(pos2(x, y), galley, c(theme::FG_TEXT));
}

/// `+a −d` in the add/delete colors.
fn counts(p: &Painter, f: &Fonts, add: u64, del: u64) -> Arc<Galley> {
    let mut job = LayoutJob { break_on_newline: false, ..Default::default() };
    job.append(&format!("+{add}"), 0.0, text_format(&f.counts, theme::FG_ADD_COUNT));
    job.append(&format!("−{del}"), 6.0, text_format(&f.counts, theme::FG_DEL_COUNT));
    p.layout_job(job)
}

fn file_header(p: &Painter, f: &Fonts, doc: &DiffDocument, file: usize, row: Rect) {
    p.rect_filled(row, 0.0, c(theme::BG_FILE_HEADER));
    let fd = &doc.diff.files[file];
    let path = fd.path();
    let (dir, name) = match path.rfind('/') {
        Some(i) => (&path[..=i], &path[i + 1..]),
        None => ("", path),
    };
    let x = row.left() + 12.0;
    let letter = p.layout_no_wrap(fd.status.letter().to_string(), f.status.clone(), c(theme::status(fd.status)));
    paint_at(p, x, row, letter);
    let n = counts(p, f, fd.additions as u64, fd.deletions as u64);
    let counts_x = row.right() - 12.0 - n.size().x;
    paint_at(p, counts_x, row, n);
    let x = x + 12.0 + 8.0;
    let mut job = clipped(counts_x - 8.0 - x);
    job.append(dir, 0.0, text_format(&f.ui, theme::FG_DIM));
    job.append(name, 0.0, TextFormat { coords: f.semibold.clone(), ..text_format(&f.ui, theme::FG_TEXT) });
    paint_at(p, x, row, p.layout_job(job));
}

fn diff_row(p: &Painter, f: &Fonts, doc: &DiffDocument, search: &SearchResult, ix: usize, row: Rect) {
    let r = doc.rows[ix];
    let text_x = row.left() + theme::GUTTER_WIDTH * 2.0 + 8.0;
    match r.kind {
        RowKind::FileHeader => file_header(p, f, doc, r.file as usize, row),
        RowKind::HunkHeader => {
            p.rect_filled(row, 0.0, c(theme::BG_HUNK_HEADER));
            let mut job = clipped(row.right() - text_x);
            job.append(&format!("{} {}", doc.hunk_label(&r), doc.row_text(&r)), 0.0, text_format(&f.mono, theme::FG_HUNK));
            paint_at(p, text_x, row, p.layout_job(job));
        }
        RowKind::Card => {
            let mut job = clipped(row.right() - text_x);
            job.append(&doc.card_label(r.file as usize), 0.0, TextFormat { italics: true, ..text_format(&f.ui, theme::FG_DIM) });
            paint_at(p, text_x, row, p.layout_job(job));
        }
        RowKind::Line => {
            let li = r.index as usize;
            let line = &doc.diff.lines[li];
            let (row_bg, gutter_bg, sign) = theme::line_colors(line.kind);
            if let Some(bg) = row_bg {
                p.rect_filled(row, 0.0, c(bg));
            }
            let mut x = row.left();
            for n in [line.old_no, line.new_no] {
                let gutter = Rect::from_min_size(pos2(x, row.top()), vec2(theme::GUTTER_WIDTH, ROW_HEIGHT));
                if let Some(bg) = gutter_bg {
                    p.rect_filled(gutter, 0.0, c(bg));
                }
                if n > 0 {
                    let g = p.layout_no_wrap(n.to_string(), f.mono.clone(), c(theme::FG_LINE_NO));
                    paint_at(p, gutter.right() - 8.0 - g.size().x, row, g);
                }
                x = gutter.right();
            }
            let g = p.layout_no_wrap(sign.to_owned(), f.mono.clone(), c(theme::FG_LINE_NO));
            paint_at(p, x + (theme::SIGN_WIDTH - g.size().x) / 2.0, row, g);
            x += theme::SIGN_WIDTH;

            let text = doc.display_text(li);
            if text.is_empty() {
                return;
            }
            let runs = theme::runs(
                text,
                doc.highlights.line(li),
                doc.emphasis[li],
                theme::emphasis_bg(line.kind),
                search.for_line(li as u32),
            );
            let mut job = clipped(row.right() - x);
            for run in &runs {
                let fmt = TextFormat {
                    background: run.bg.map_or(Color32::TRANSPARENT, c),
                    ..text_format(&f.mono, run.fg)
                };
                job.append(&text[run.start as usize..run.end as usize], 0.0, fmt);
            }
            paint_at(p, x, row, p.layout_job(job));
        }
    }
}

fn tree_row(p: &Painter, f: &Fonts, doc: &DiffDocument, r: &TreeRow, row: Rect) {
    let n = counts(p, f, r.additions, r.deletions);
    let counts_x = row.right() - 10.0 - n.size().x;
    paint_at(p, counts_x, row, n);
    let mut x = row.left() + 8.0 + r.depth as f32 * theme::TREE_INDENT;
    let label_color = match &r.kind {
        TreeRowKind::Dir { .. } => theme::FG_DIM,
        TreeRowKind::File { file } => {
            let status = doc.diff.files[*file].status;
            let g = p.layout_no_wrap(status.letter().to_string(), f.tree_status.clone(), c(theme::status(status)));
            paint_at(p, x, row, g);
            x += 10.0 + 6.0;
            theme::FG_TEXT
        }
    };
    let mut job = clipped(counts_x - 6.0 - x);
    job.append(&r.label, 0.0, text_format(&f.ui, label_color));
    paint_at(p, x, row, p.layout_job(job));
}

struct Spike {
    doc: DiffDocument,
    tree: Vec<TreeRow>,
    bench: Option<Bench>,
    fonts: Fonts,
    /// Bound to the search field.
    query: String,
    /// The query `search` was computed for.
    searched: String,
    search: SearchResult,
    /// Diff scroll offset to apply on this frame (tree click).
    scroll_to: Option<f32>,
    first_frame: bool,
}

impl Spike {
    fn run_search_if_changed(&mut self) {
        if self.query != self.searched {
            self.searched.clone_from(&self.query);
            self.search = search(&self.doc, &self.query, Default::default()).unwrap_or_default();
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        egui::Panel::top("top")
            .exact_size(theme::TOP_BAR_HEIGHT)
            .frame(Frame::NONE.fill(c(theme::BG_BAR)).inner_margin(Margin::symmetric(12, 0)))
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let edit = TextEdit::singleline(&mut self.query)
                        .id_salt("search")
                        .hint_text("Search diff")
                        .font(FontId::monospace(12.0))
                        .text_color(c(theme::FG_TEXT))
                        .min_size(vec2(280.0, 26.0))
                        .desired_width(280.0)
                        .frame(
                            Frame::new()
                                .fill(c(theme::BG_INPUT))
                                .stroke(Stroke::new(1.0, c(ACCENT)))
                                .corner_radius(6)
                                .inner_margin(Margin::symmetric(8, 5)),
                        )
                        .show(ui);
                    if self.first_frame {
                        edit.response.request_focus();
                    }
                    if edit.response.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.query.clear();
                    }
                    self.run_search_if_changed();
                    let status = if self.query.is_empty() {
                        format!("{} rows", self.doc.rows.len())
                    } else {
                        format!("{} matches", self.search.matches.len())
                    };
                    ui.label(RichText::new(status).size(12.0).color(c(theme::FG_DIM)));
                });
            });
    }

    fn side_panel(&mut self, ui: &mut Ui) {
        let mut clicked = None;
        egui::Panel::left("tree")
            .exact_size(theme::SIDE_PANEL_WIDTH)
            .resizable(false)
            .frame(Frame::NONE.fill(c(theme::BG_PANEL)))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ScrollArea::vertical()
                    .id_salt("tree")
                    .auto_shrink(false)
                    .content_margin(Margin::ZERO)
                    .show_rows(ui, ROW_HEIGHT, self.tree.len(), |ui, range| {
                        let p = ui.painter().clone();
                        for ix in range {
                            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
                            let r = &self.tree[ix];
                            tree_row(&p, &self.fonts, &self.doc, r, rect);
                            if let (true, TreeRowKind::File { file }) = (resp.clicked(), &r.kind) {
                                clicked = Some(*file);
                            }
                        }
                    });
            });
        if let Some(file) = clicked {
            self.scroll_to = Some(self.doc.file_rows[file] as f32 * ROW_HEIGHT);
        }
    }

    fn diff_pane(&mut self, ui: &mut Ui, offset: Option<f32>) {
        let (doc, search, fonts) = (&self.doc, &self.search, &self.fonts);
        egui::CentralPanel::default().frame(Frame::NONE.fill(c(theme::BG_WINDOW))).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut area = ScrollArea::vertical().id_salt("diff").auto_shrink(false).content_margin(Margin::ZERO);
            if let Some(y) = offset {
                area = area.vertical_scroll_offset(y);
            }
            area.show_rows(ui, ROW_HEIGHT, doc.rows.len(), |ui, range| {
                // Rows are painted directly (no widgets): nothing in them is interactive.
                let p = ui.painter();
                let block = ui.max_rect();
                for (k, ix) in range.clone().enumerate() {
                    let row = Rect::from_min_size(pos2(block.left(), block.top() + k as f32 * ROW_HEIGHT), vec2(block.width(), ROW_HEIGHT));
                    diff_row(p, fonts, doc, search, ix, row);
                }
                // Sticky header: the file of the top visible row, painted over the rows.
                if !doc.rows.is_empty() {
                    let view_top = ui.clip_rect().top();
                    let top_row = range.start + ((view_top - block.top()) / ROW_HEIGHT).floor().max(0.0) as usize;
                    let file = doc.file_at_row(top_row.min(doc.rows.len() - 1));
                    let row = Rect::from_min_size(pos2(block.left(), view_top), vec2(block.width(), ROW_HEIGHT));
                    file_header(p, fonts, doc, file, row);
                }
            });
        });
    }
}

impl eframe::App for Spike {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let mut offset = None;
        if let Some(b) = self.bench.as_mut() {
            // Work of the previous frame (build + tessellate + paint, without the vsync wait).
            if let Some(cpu) = frame.info().cpu_usage {
                b.record_work(Duration::from_secs_f32(cpu));
            }
            let s = b.frame();
            if s.done {
                std::process::exit(0);
            }
            offset = Some(s.top_row as f32 * ROW_HEIGHT);
            if self.query != s.query {
                self.query.clear();
                self.query.push_str(s.query);
            }
            ui.ctx().request_repaint();
        }
        if self.first_frame {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        self.top_bar(ui);
        self.side_panel(ui);
        // A tree click is handled above, so it scrolls the diff on the same frame.
        let offset = offset.or(self.scroll_to.take());
        self.diff_pane(ui, offset);
        self.first_frame = false;
    }
}

fn main() -> eframe::Result {
    let mut bench = Bench::from_env("egui");
    let (repo, spec) = dv_bench::fixture();
    let (doc, timings) = DiffDocument::load(&repo, &spec).expect("load fixture");
    if let Some(b) = bench.as_mut() {
        b.loaded(timings, doc.rows.len());
    }
    let tree = FileTree::build(&doc.diff).rows(&doc.diff, &HashSet::new());

    let (w, h) = dv_bench::WINDOW_SIZE;
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("spike-egui")
        .with_inner_size([w, h])
        .with_visible(true)
        .with_active(true);
    if bench.is_some() {
        // eframe stops calling `ui` while the window is occluded; stay above other windows.
        viewport = viewport.with_always_on_top();
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native(
        "spike-egui",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            install_style(&cc.egui_ctx);
            Ok(Box::new(Spike {
                doc,
                tree,
                bench,
                fonts: Fonts::new(),
                query: String::new(),
                searched: String::new(),
                search: SearchResult::default(),
                scroll_to: None,
                first_frame: true,
            }))
        }),
    )
}
