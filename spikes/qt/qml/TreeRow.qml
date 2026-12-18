import QtQuick
import DiffViewer

Item {
    id: root

    required property int depth
    required property string label
    required property bool isDir
    required property string status
    required property color statusColor
    required property string additions
    required property string deletions
    required property int fileRow

    signal activated(int row)

    height: Theme.rowHeight

    Text {
        id: statusText

        x: 8 + root.depth * Theme.treeIndent
        width: root.isDir ? 0 : 10
        height: parent.height
        visible: !root.isDir
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.status
        color: root.statusColor
        font.family: Theme.monoFamily
        font.bold: true
        font.pointSize: 10.5
    }

    Text {
        anchors {
            left: statusText.right
            leftMargin: root.isDir ? 0 : 6
            right: counts.left
            rightMargin: 6
        }
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        elide: Text.ElideRight
        text: root.label
        color: root.isDir ? Theme.fgDim : Theme.fgText
        font.pointSize: Theme.fontUiSize
    }

    Counts {
        id: counts

        anchors.right: parent.right
        anchors.rightMargin: 10
        height: parent.height
        additions: root.additions
        deletions: root.deletions
    }

    TapHandler {
        onTapped: if (root.fileRow >= 0) root.activated(root.fileRow)
    }
}
