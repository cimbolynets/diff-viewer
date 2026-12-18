//! Qt Quick (QML) spike with a Rust backend via cxx-qt: the shared diff view (see
//! spikes/README.md). Rust owns the document; QML renders it through two
//! `QAbstractListModel`s (`models.rs`) and a `Theme` singleton (`theme.rs`).

mod app;
mod models;
mod theme;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};

fn main() {
    let mut bench = dv_bench::Bench::from_env("qt");
    let (repo, spec) = dv_bench::fixture();
    let (doc, timings) = dv_core::DiffDocument::load(&repo, &spec).expect("load fixture");
    if let Some(b) = bench.as_mut() {
        b.loaded(timings, doc.rows.len());
    }
    app::init(doc, bench);

    let mut app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        engine
            .as_mut()
            .on_object_creation_failed(|_, url| {
                eprintln!("failed to load {}", String::from(&url.to_qstring()));
                std::process::exit(1);
            })
            .release();
        engine.load(&QUrl::from("qrc:/qt/qml/DiffViewer/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
}
