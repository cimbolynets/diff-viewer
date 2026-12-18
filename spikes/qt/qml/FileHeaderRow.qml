import QtQuick
import DiffViewer

Rectangle {
    id: root

    required property string status
    required property color statusColor
    required property string dir
    required property string name
    required property string additions
    required property string deletions

    height: Theme.rowHeight
    color: Theme.bgFileHeader

    Text {
        id: statusText

        x: 12
        width: 12
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.status
        color: root.statusColor
        font.family: Theme.monoFamily
        font.bold: true
        font.pixelSize: 11
    }

    Text {
        id: dirText

        anchors.left: statusText.right
        anchors.leftMargin: 8
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.dir
        color: Theme.fgDim
        font.pointSize: Theme.fontUiSize
    }

    Text {
        anchors.left: dirText.right
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.name
        color: Theme.fgText
        font.pointSize: Theme.fontUiSize
        font.weight: Font.DemiBold
    }

    Counts {
        anchors.right: parent.right
        anchors.rightMargin: 12
        height: parent.height
        additions: root.additions
        deletions: root.deletions
    }
}
