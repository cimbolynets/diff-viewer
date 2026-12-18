pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls.Basic
import QtQml.Models
import DiffViewer

Window {
    id: window

    width: Theme.windowWidth
    height: Theme.windowHeight
    visible: true
    color: Theme.bgWindow
    title: "spike-qt"
    // Benchmark: stay above other windows; macOS stops rendering covered windows.
    flags: diffModel.benchmarking ? Qt.Window | Qt.WindowStaysOnTopHint : Qt.Window

    Component.onCompleted: {
        raise();
        requestActivate();
    }

    DiffModel {
        id: diffModel
    }

    TreeModel {
        id: treeModel
    }

    // Benchmark driver: runs once per rendered frame, before the views are polished.
    FrameAnimation {
        running: diffModel.benchmarking
        onTriggered: diffView.contentY = diffModel.benchFrame() * Theme.rowHeight
    }

    // Dev check: `spike-qt --screenshot out.png [--query q] [--row n] [--delay ms]` saves the
    // window and quits. grabToImage() skips the window's clear color, so this backdrop stands in for it.
    Rectangle {
        id: shot

        readonly property var args: Qt.application.arguments
        readonly property string path: arg("--screenshot")
        function arg(name) {
            const i = args.indexOf(name);
            return i >= 0 && i + 1 < args.length ? args[i + 1] : "";
        }

        anchors.fill: parent
        z: -1
        visible: path !== ""
        color: window.color
        Component.onCompleted: {
            if (arg("--query") !== "")
                diffModel.query = arg("--query");
            if (arg("--row") !== "")
                diffView.contentY = Number(arg("--row")) * Theme.rowHeight;
        }

        // `--dev-qml file.qml`: loads a dev-only QML file (e.g. synthetic input) into the window.
        Loader {
            source: shot.arg("--dev-qml") !== "" ? "file://" + shot.arg("--dev-qml") : ""
        }

        Timer {
            running: shot.visible
            interval: Number(shot.arg("--delay")) || 1500
            onTriggered: window.contentItem.grabToImage(r => {
                r.saveToFile(shot.path);
                Qt.quit();
            })
        }
    }

    Rectangle {
        id: topBar

        anchors {
            left: parent.left
            right: parent.right
            top: parent.top
        }
        height: Theme.topBarHeight
        color: Theme.bgBar

        Rectangle {
            anchors {
                left: parent.left
                right: parent.right
                bottom: parent.bottom
            }
            height: 1
            color: Theme.border
        }

        TextField {
            id: searchField

            x: 12
            anchors.verticalCenter: parent.verticalCenter
            width: 280
            height: 26
            focus: true
            leftPadding: 8
            rightPadding: 8
            topPadding: 0
            bottomPadding: 0
            verticalAlignment: TextInput.AlignVCenter
            font.family: Theme.monoFamily
            font.pointSize: 12
            color: Theme.fgText
            placeholderText: "Search diff"
            placeholderTextColor: Theme.fgDim
            selectionColor: Theme.accent
            selectedTextColor: Theme.fgText
            text: diffModel.query
            onTextEdited: diffModel.query = text
            Keys.onEscapePressed: diffModel.query = ""

            background: Rectangle {
                radius: 6
                color: Theme.bgInput
                border.width: 1
                border.color: searchField.activeFocus ? Theme.accent : Theme.border
            }
        }

        Text {
            anchors {
                left: searchField.right
                leftMargin: 12
                verticalCenter: parent.verticalCenter
            }
            textFormat: Text.PlainText
            text: diffModel.status
            color: Theme.fgDim
            font.pointSize: 12
        }
    }

    Rectangle {
        id: sidePanel

        anchors {
            left: parent.left
            top: topBar.bottom
            bottom: parent.bottom
        }
        width: Theme.sidePanelWidth
        color: Theme.bgPanel

        Rectangle {
            anchors {
                right: parent.right
                top: parent.top
                bottom: parent.bottom
            }
            width: 1
            color: Theme.border
        }

        ListView {
            id: treeView

            anchors {
                fill: parent
                rightMargin: 1
            }
            clip: true
            model: treeModel
            reuseItems: true
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}

            delegate: TreeRow {
                width: treeView.width
                onActivated: row => diffView.positionViewAtIndex(row, ListView.Beginning)
            }
        }
    }

    Item {
        id: diffPane

        anchors {
            left: sidePanel.right
            right: parent.right
            top: topBar.bottom
            bottom: parent.bottom
        }

        ListView {
            id: diffView

            readonly property int topRow: Math.max(0, Math.floor(contentY / Theme.rowHeight))

            anchors.fill: parent
            clip: true
            model: diffModel
            reuseItems: true
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}

            delegate: DelegateChooser {
                role: "kind"

                DelegateChoice {
                    roleValue: 0 // file header
                    FileHeaderRow {
                        width: diffView.width
                    }
                }
                DelegateChoice {
                    roleValue: 1 // hunk header
                    Rectangle {
                        required property string label

                        width: diffView.width
                        height: Theme.rowHeight
                        color: Theme.bgHunkHeader

                        Text {
                            x: Theme.gutterWidth * 2 + 8
                            height: parent.height
                            verticalAlignment: Text.AlignVCenter
                            textFormat: Text.PlainText
                            text: parent.label
                            color: Theme.fgHunk
                            font.family: Theme.monoFamily
                            font.pointSize: Theme.fontMonoSize
                        }
                    }
                }
                DelegateChoice {
                    roleValue: 2 // line
                    LineRow {
                        width: diffView.width
                    }
                }
                DelegateChoice {
                    roleValue: 3 // card
                    Item {
                        required property string label

                        width: diffView.width
                        height: Theme.rowHeight

                        Text {
                            x: Theme.gutterWidth * 2 + 8
                            height: parent.height
                            verticalAlignment: Text.AlignVCenter
                            textFormat: Text.PlainText
                            text: parent.label
                            color: Theme.fgDim
                            font.italic: true
                            font.pointSize: Theme.fontUiSize
                        }
                    }
                }
            }
        }

        // Sticky header: the file containing the top row.
        FileHeaderRow {
            readonly property var info: diffModel.fileHeader(diffView.topRow)

            anchors {
                left: parent.left
                right: parent.right
                top: parent.top
            }
            status: info.status
            statusColor: info.statusColor
            dir: info.dir
            name: info.name
            additions: info.additions
            deletions: info.deletions
        }
    }
}
