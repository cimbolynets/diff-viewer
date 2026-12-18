import QtQuick
import DiffViewer

Row {
    id: root

    property string additions
    property string deletions

    spacing: 6

    Text {
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.additions
        color: Theme.fgAddCount
        font.family: Theme.monoFamily
        font.pixelSize: 11
    }

    Text {
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.deletions
        color: Theme.fgDelCount
        font.family: Theme.monoFamily
        font.pixelSize: 11
    }
}
