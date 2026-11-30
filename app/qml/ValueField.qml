import QtQuick
import QtQuick.Controls
import Sdoe
import "Input.js" as In

// Text field for a number that is applied while typing (after a short pause)
// and when editing ends. Invalid text is not applied and has a red border.
TextField {
    id: field
    property bool allowEmpty: false
    readonly property bool valid: In.validNumber(text, allowEmpty)
    signal applied(string value)

    horizontalAlignment: Text.AlignRight
    selectByMouse: true
    color: valid ? Theme.text : Theme.error

    function apply() {
        if (valid) applied(text)
    }

    Timer {
        id: delay
        interval: 400
        onTriggered: field.apply()
    }
    onTextEdited: delay.restart()
    onEditingFinished: { delay.stop(); apply() }

    Rectangle {
        anchors.fill: parent
        color: "transparent"
        border.color: Theme.error
        border.width: 1
        radius: 2
        visible: !field.valid
    }
}
