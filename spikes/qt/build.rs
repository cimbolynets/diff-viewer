use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("DiffViewer").qml_files([
        "qml/Main.qml",
        "qml/FileHeaderRow.qml",
        "qml/LineRow.qml",
        "qml/TreeRow.qml",
        "qml/Counts.qml",
    ]))
    // QtQml needs QtNetwork on macOS; QtQuick for the ahead-of-time compiled QML.
    .qt_module("Network")
    .qt_module("Quick")
    .files(["src/models.rs", "src/theme.rs"])
    .build();
}
