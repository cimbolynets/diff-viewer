//! List models QML renders: one row per `doc.rows` entry for the diff, one per visible
//! tree row for the side panel. Values are computed on demand in `data()`, so only the
//! rows a view actually instantiates cost anything.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++Qt" {
        include!(<QtCore/QAbstractListModel>);
        #[qobject]
        type QAbstractListModel;
    }

    unsafe extern "C++" {
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qmap.h");
        type QMap_QString_QVariant = cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant>;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qvector.h");
        type QVector_i32 = cxx_qt_lib::QVector<i32>;
    }

    extern "RustQt" {
        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        #[qproperty(QString, query, READ, WRITE = set_query, NOTIFY)]
        #[qproperty(QString, status, READ, NOTIFY)]
        #[qproperty(bool, benchmarking, READ, CONSTANT)]
        type DiffModel = super::DiffModelRust;

        #[qobject]
        #[base = QAbstractListModel]
        #[qml_element]
        type TreeModel = super::TreeModelRust;
    }

    unsafe extern "RustQt" {
        #[cxx_name = "setQuery"]
        fn set_query(self: Pin<&mut DiffModel>, query: QString);

        #[cxx_override]
        fn data(self: &DiffModel, index: &QModelIndex, role: i32) -> QVariant;
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &DiffModel) -> QHash_i32_QByteArray;
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &DiffModel, parent: &QModelIndex) -> i32;

        /// Header values (same keys as the FileHeader roles) of the file containing `row`,
        /// for the sticky header.
        #[qinvokable]
        #[cxx_name = "fileHeader"]
        fn file_header(self: &DiffModel, row: i32) -> QMap_QString_QVariant;

        /// Benchmark mode: advances the scenario by one frame, applies its query and
        /// returns the top row to scroll to. Exits the process when the scenario is done.
        #[qinvokable]
        #[cxx_name = "benchFrame"]
        fn bench_frame(self: Pin<&mut DiffModel>) -> f64;

        #[inherit]
        fn index(self: &DiffModel, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;
        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut DiffModel>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QVector_i32,
        );
    }

    unsafe extern "RustQt" {
        #[cxx_override]
        fn data(self: &TreeModel, index: &QModelIndex, role: i32) -> QVariant;
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &TreeModel) -> QHash_i32_QByteArray;
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &TreeModel, parent: &QModelIndex) -> i32;
    }
}

use crate::app;
use crate::theme::qcolor;
use cxx_qt::CxxQtType;
use cxx_qt_lib::{
    QByteArray, QColor, QHash, QHashPair_i32_QByteArray, QMap, QMapPair_QString_QVariant, QModelIndex, QString,
    QVariant, QVector,
};
use dv_bench::theme;
use dv_core::search::{SearchOptions, SearchResult, search};
use dv_core::tree::TreeRowKind;
use dv_core::{DiffDocument, RowKind};
use std::fmt::Write as _;
use std::pin::Pin;

/// Model roles (from `Qt::UserRole`). Header roles are shared by both models.
mod role {
    pub const KIND: i32 = 0x100;
    pub const OLD_NO: i32 = 0x101;
    pub const NEW_NO: i32 = 0x102;
    pub const SIGN: i32 = 0x103;
    pub const ROW_BG: i32 = 0x104;
    pub const GUTTER_BG: i32 = 0x105;
    pub const CODE: i32 = 0x106;
    pub const LABEL: i32 = 0x107;
    pub const STATUS: i32 = 0x108;
    pub const STATUS_COLOR: i32 = 0x109;
    pub const DIR: i32 = 0x10a;
    pub const NAME: i32 = 0x10b;
    pub const ADDITIONS: i32 = 0x10c;
    pub const DELETIONS: i32 = 0x10d;
    pub const DEPTH: i32 = 0x10e;
    pub const IS_DIR: i32 = 0x10f;
    pub const FILE_ROW: i32 = 0x110;

    pub const DIFF: &[(i32, &str)] = &[
        (KIND, "kind"),
        (OLD_NO, "oldNo"),
        (NEW_NO, "newNo"),
        (SIGN, "sign"),
        (ROW_BG, "rowBg"),
        (GUTTER_BG, "gutterBg"),
        (CODE, "code"),
        (LABEL, "label"),
        (STATUS, "status"),
        (STATUS_COLOR, "statusColor"),
        (DIR, "dir"),
        (NAME, "name"),
        (ADDITIONS, "additions"),
        (DELETIONS, "deletions"),
    ];
    pub const HEADER: &[(i32, &str)] = &[
        (STATUS, "status"),
        (STATUS_COLOR, "statusColor"),
        (DIR, "dir"),
        (NAME, "name"),
        (ADDITIONS, "additions"),
        (DELETIONS, "deletions"),
    ];
    pub const TREE: &[(i32, &str)] = &[
        (DEPTH, "depth"),
        (LABEL, "label"),
        (IS_DIR, "isDir"),
        (STATUS, "status"),
        (STATUS_COLOR, "statusColor"),
        (ADDITIONS, "additions"),
        (DELETIONS, "deletions"),
        (FILE_ROW, "fileRow"),
    ];
}

/// Values of the `kind` role (DelegateChooser `roleValue`s in QML).
fn kind_value(kind: RowKind) -> i32 {
    match kind {
        RowKind::FileHeader => 0,
        RowKind::HunkHeader => 1,
        RowKind::Line => 2,
        RowKind::Card => 3,
    }
}

fn role_names(roles: &[(i32, &str)]) -> QHash<QHashPair_i32_QByteArray> {
    let mut out = QHash::<QHashPair_i32_QByteArray>::default();
    for &(r, name) in roles {
        out.insert(r, QByteArray::from(name));
    }
    out
}

fn string(s: &str) -> QVariant {
    QVariant::from(&QString::from(s))
}

fn color(c: Option<u32>) -> QVariant {
    QVariant::from(&c.map(qcolor).unwrap_or_else(|| QColor::from_rgba_f(0.0, 0.0, 0.0, 0.0)))
}

fn line_no(n: u32) -> QVariant {
    if n == 0 { string("") } else { string(&n.to_string()) }
}

fn count_add(n: u64) -> QVariant {
    string(&format!("+{n}"))
}

fn count_del(n: u64) -> QVariant {
    string(&format!("−{n}"))
}

fn header_value(doc: &DiffDocument, file: usize, role: i32) -> QVariant {
    let f = &doc.diff.files[file];
    let path = f.path();
    let split = path.rfind('/').map_or(0, |i| i + 1);
    match role {
        role::STATUS => string(f.status.letter().encode_utf8(&mut [0; 4])),
        role::STATUS_COLOR => color(Some(theme::status(f.status))),
        role::DIR => string(&path[..split]),
        role::NAME => string(&path[split..]),
        role::ADDITIONS => count_add(f.additions as u64),
        role::DELETIONS => count_del(f.deletions as u64),
        _ => QVariant::default(),
    }
}

/// The code of a `Line` row as Qt rich text: one `<span>` per styled run.
fn code_html(doc: &DiffDocument, search: &SearchResult, row: usize, line: usize) -> String {
    let kind = doc.diff.lines[line].kind;
    let text = doc.display_text(line);
    let runs = theme::runs(
        text,
        doc.highlights.line(line),
        doc.emphasis[line],
        theme::emphasis_bg(kind),
        search.for_line(line as u32),
    );
    let mut out = String::with_capacity(text.len() + runs.len() * 48 + 40);
    out.push_str("<span style=\"white-space:pre\">");
    for r in &runs {
        let plain = r.fg == theme::FG_TEXT && r.bg.is_none();
        if !plain {
            let _ = write!(out, "<span style=\"color:#{:06x}", r.fg);
            if let Some(bg) = r.bg {
                let _ = write!(out, ";background-color:#{bg:06x}");
            }
            out.push_str("\">");
        }
        escape_html(&mut out, &text[r.start as usize..r.end as usize]);
        if !plain {
            out.push_str("</span>");
        }
    }
    out.push_str("</span>");
    out
}

fn escape_html(out: &mut String, s: &str) {
    let mut last = 0;
    for (i, b) in s.bytes().enumerate() {
        let esc = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => continue,
        };
        out.push_str(&s[last..i]);
        out.push_str(esc);
        last = i + 1;
    }
    out.push_str(&s[last..]);
}

fn rows_status(doc: &DiffDocument) -> QString {
    QString::from(&format!("{} rows", doc.rows.len()))
}

pub struct DiffModelRust {
    query: QString,
    status: QString,
    benchmarking: bool,
    query_str: String,
    search: SearchResult,
}

impl Default for DiffModelRust {
    fn default() -> Self {
        DiffModelRust {
            query: QString::default(),
            status: rows_status(&app::data().doc),
            benchmarking: app::benchmarking(),
            query_str: String::new(),
            search: SearchResult::default(),
        }
    }
}

impl qobject::DiffModel {
    pub fn set_query(self: Pin<&mut Self>, query: QString) {
        let q = String::from(&query);
        if q != self.query_str {
            self.apply_query(q, query);
        }
    }

    /// Runs the search once and refreshes the `code` role; views re-read visible rows only.
    fn apply_query(mut self: Pin<&mut Self>, q: String, query: QString) {
        let doc = &app::data().doc;
        let result = search(doc, &q, SearchOptions::default()).unwrap_or_default();
        let status =
            if q.is_empty() { rows_status(doc) } else { QString::from(&format!("{} matches", result.matches.len())) };
        {
            let mut r = self.as_mut().rust_mut();
            r.query_str = q;
            r.search = result;
            r.query = query;
            r.status = status;
        }
        self.as_mut().query_changed();
        self.as_mut().status_changed();
        if let Some(last) = doc.rows.len().checked_sub(1) {
            let top = self.index(0, 0, &QModelIndex::default());
            let bottom = self.index(last as i32, 0, &QModelIndex::default());
            let mut roles = QVector::<i32>::default();
            roles.append(role::CODE);
            self.as_mut().data_changed(&top, &bottom, &roles);
        }
    }

    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let doc = &app::data().doc;
        let ix = index.row() as usize;
        let Some(&row) = doc.rows.get(ix) else {
            return QVariant::default();
        };
        if role == role::KIND {
            return QVariant::from(&kind_value(row.kind));
        }
        match row.kind {
            RowKind::FileHeader => header_value(doc, row.file as usize, role),
            RowKind::HunkHeader if role == role::LABEL => {
                string(&format!("{} {}", doc.hunk_label(&row), doc.row_text(&row)))
            }
            RowKind::Card if role == role::LABEL => string(&doc.card_label(row.file as usize)),
            RowKind::Line => {
                let li = row.index as usize;
                let line = &doc.diff.lines[li];
                let (row_bg, gutter_bg, sign) = theme::line_colors(line.kind);
                match role {
                    role::OLD_NO => line_no(line.old_no),
                    role::NEW_NO => line_no(line.new_no),
                    role::SIGN => string(sign),
                    role::ROW_BG => color(row_bg),
                    role::GUTTER_BG => color(gutter_bg),
                    role::CODE => string(&code_html(doc, &self.search, ix, li)),
                    _ => QVariant::default(),
                }
            }
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        role_names(role::DIFF)
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        app::data().doc.rows.len() as i32
    }

    pub fn file_header(&self, row: i32) -> QMap<QMapPair_QString_QVariant> {
        let doc = &app::data().doc;
        let file = doc.file_at_row(row.max(0) as usize);
        let mut out = QMap::<QMapPair_QString_QVariant>::default();
        if file < doc.diff.files.len() {
            for &(r, name) in role::HEADER {
                out.insert(QString::from(name), header_value(doc, file, r));
            }
        }
        out
    }

    pub fn bench_frame(self: Pin<&mut Self>) -> f64 {
        let Some(s) = app::bench_frame() else {
            return 0.0;
        };
        if s.done {
            std::process::exit(0);
        }
        if s.query != self.query_str {
            self.apply_query(s.query.to_owned(), QString::from(s.query));
        }
        s.top_row
    }
}

#[derive(Default)]
pub struct TreeModelRust;

impl qobject::TreeModel {
    pub fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let data = app::data();
        let Some(r) = data.tree.get(index.row() as usize) else {
            return QVariant::default();
        };
        let file = match r.kind {
            TreeRowKind::File { file } => Some(file),
            TreeRowKind::Dir { .. } => None,
        };
        match role {
            role::DEPTH => QVariant::from(&(r.depth as i32)),
            role::LABEL => string(&r.label),
            role::IS_DIR => QVariant::from(&file.is_none()),
            role::STATUS => match file {
                Some(f) => header_value(&data.doc, f, role::STATUS),
                None => string(""),
            },
            role::STATUS_COLOR => color(file.map(|f| theme::status(data.doc.diff.files[f].status))),
            role::ADDITIONS => count_add(r.additions),
            role::DELETIONS => count_del(r.deletions),
            role::FILE_ROW => QVariant::from(&file.map_or(-1, |f| data.doc.file_rows[f] as i32)),
            _ => QVariant::default(),
        }
    }

    pub fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        role_names(role::TREE)
    }

    pub fn row_count(&self, _parent: &QModelIndex) -> i32 {
        app::data().tree.len() as i32
    }
}
