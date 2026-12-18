//! `Theme` QML singleton: `dv_bench::theme` colors and metrics as constant properties.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qcolor.h");
        type QColor = cxx_qt_lib::QColor;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(QColor, bg_window, READ, CONSTANT)]
        #[qproperty(QColor, bg_panel, READ, CONSTANT)]
        #[qproperty(QColor, bg_bar, READ, CONSTANT)]
        #[qproperty(QColor, bg_file_header, READ, CONSTANT)]
        #[qproperty(QColor, bg_hunk_header, READ, CONSTANT)]
        #[qproperty(QColor, bg_input, READ, CONSTANT)]
        #[qproperty(QColor, border, READ, CONSTANT)]
        #[qproperty(QColor, accent, READ, CONSTANT)]
        #[qproperty(QColor, fg_text, READ, CONSTANT)]
        #[qproperty(QColor, fg_dim, READ, CONSTANT)]
        #[qproperty(QColor, fg_line_no, READ, CONSTANT)]
        #[qproperty(QColor, fg_hunk, READ, CONSTANT)]
        #[qproperty(QColor, fg_add_count, READ, CONSTANT)]
        #[qproperty(QColor, fg_del_count, READ, CONSTANT)]
        #[qproperty(QString, mono_family, READ, CONSTANT)]
        #[qproperty(f64, font_ui_size, READ, CONSTANT)]
        #[qproperty(f64, font_mono_size, READ, CONSTANT)]
        #[qproperty(f64, row_height, READ, CONSTANT)]
        #[qproperty(f64, gutter_width, READ, CONSTANT)]
        #[qproperty(f64, sign_width, READ, CONSTANT)]
        #[qproperty(f64, side_panel_width, READ, CONSTANT)]
        #[qproperty(f64, top_bar_height, READ, CONSTANT)]
        #[qproperty(f64, tree_indent, READ, CONSTANT)]
        #[qproperty(i32, window_width, READ, CONSTANT)]
        #[qproperty(i32, window_height, READ, CONSTANT)]
        type Theme = super::ThemeRust;
    }
}

use cxx_qt_lib::{QColor, QString};
use dv_bench::theme as t;

pub fn qcolor(rgb: u32) -> QColor {
    QColor::from_rgb(((rgb >> 16) & 0xff) as i32, ((rgb >> 8) & 0xff) as i32, (rgb & 0xff) as i32)
}

pub struct ThemeRust {
    bg_window: QColor,
    bg_panel: QColor,
    bg_bar: QColor,
    bg_file_header: QColor,
    bg_hunk_header: QColor,
    bg_input: QColor,
    border: QColor,
    accent: QColor,
    fg_text: QColor,
    fg_dim: QColor,
    fg_line_no: QColor,
    fg_hunk: QColor,
    fg_add_count: QColor,
    fg_del_count: QColor,
    mono_family: QString,
    /// Font sizes are logical pixels; QML sets them as `font.pointSize`, which equals
    /// pixels on macOS (72 dpi logical). `font.pixelSize` would round 12.5 to an int.
    font_ui_size: f64,
    font_mono_size: f64,
    row_height: f64,
    gutter_width: f64,
    sign_width: f64,
    side_panel_width: f64,
    top_bar_height: f64,
    tree_indent: f64,
    window_width: i32,
    window_height: i32,
}

impl Default for ThemeRust {
    fn default() -> Self {
        ThemeRust {
            bg_window: qcolor(t::BG_WINDOW),
            bg_panel: qcolor(t::BG_PANEL),
            bg_bar: qcolor(t::BG_BAR),
            bg_file_header: qcolor(t::BG_FILE_HEADER),
            bg_hunk_header: qcolor(t::BG_HUNK_HEADER),
            bg_input: qcolor(t::BG_INPUT),
            border: qcolor(t::BORDER),
            // Focus ring of the search field (as in the GPUI spike).
            accent: qcolor(0x0a84ff),
            fg_text: qcolor(t::FG_TEXT),
            fg_dim: qcolor(t::FG_DIM),
            fg_line_no: qcolor(t::FG_LINE_NO),
            fg_hunk: qcolor(t::FG_HUNK),
            fg_add_count: qcolor(t::FG_ADD_COUNT),
            fg_del_count: qcolor(t::FG_DEL_COUNT),
            mono_family: QString::from("Menlo"),
            font_ui_size: t::FONT_UI_SIZE as f64,
            font_mono_size: t::FONT_MONO_SIZE as f64,
            row_height: dv_bench::ROW_HEIGHT as f64,
            gutter_width: t::GUTTER_WIDTH as f64,
            sign_width: t::SIGN_WIDTH as f64,
            side_panel_width: t::SIDE_PANEL_WIDTH as f64,
            top_bar_height: t::TOP_BAR_HEIGHT as f64,
            tree_indent: t::TREE_INDENT as f64,
            window_width: dv_bench::WINDOW_SIZE.0 as i32,
            window_height: dv_bench::WINDOW_SIZE.1 as i32,
        }
    }
}
