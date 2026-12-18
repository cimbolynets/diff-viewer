import QtQuick
import DiffViewer

// One diff line: two line-number gutters, the sign and the highlighted code.
Rectangle {
    id: root

    required property string oldNo
    required property string newNo
    required property string sign
    required property color rowBg
    required property color gutterBg
    required property string code

    height: Theme.rowHeight
    color: rowBg

    Rectangle {
        width: Theme.gutterWidth * 2
        height: parent.height
        color: root.gutterBg
    }

    Text {
        width: Theme.gutterWidth
        height: parent.height
        rightPadding: 8
        horizontalAlignment: Text.AlignRight
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.oldNo
        color: Theme.fgLineNo
        font.family: Theme.monoFamily
        font.pointSize: Theme.fontMonoSize
    }

    Text {
        x: Theme.gutterWidth
        width: Theme.gutterWidth
        height: parent.height
        rightPadding: 8
        horizontalAlignment: Text.AlignRight
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.newNo
        color: Theme.fgLineNo
        font.family: Theme.monoFamily
        font.pointSize: Theme.fontMonoSize
    }

    Text {
        x: Theme.gutterWidth * 2
        width: Theme.signWidth
        height: parent.height
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.PlainText
        text: root.sign
        color: Theme.fgLineNo
        font.family: Theme.monoFamily
        font.pointSize: Theme.fontMonoSize
    }

    Text {
        x: Theme.gutterWidth * 2 + Theme.signWidth
        height: parent.height
        verticalAlignment: Text.AlignVCenter
        textFormat: Text.RichText
        wrapMode: Text.NoWrap
        text: root.code
        color: Theme.fgText
        font.family: Theme.monoFamily
        font.pointSize: Theme.fontMonoSize
    }
}
