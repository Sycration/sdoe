import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Formula, starting values and bounds of a nonlinear model.
Dialog {
    id: dlg
    title: qsTr("Nonlinear model")
    modal: true
    anchors.centerIn: Overlay.overlay
    width: Math.min(640, Overlay.overlay ? Overlay.overlay.width - 40 : 640)
    height: Math.min(implicitHeight, Overlay.overlay ? Overlay.overlay.height - 40 : implicitHeight)
    standardButtons: Dialog.Ok | Dialog.Cancel
    contentHeight: column.implicitHeight
    property string rid: ""
    // [{name, start, lower, upper}] with text fields.
    property var params: []
    property string error: ""

    // Opens the dialog for response `rid` with its stored model.
    function show(rid, model) {
        dlg.rid = rid
        const nl = model && model.nonlinear ? model.nonlinear : null
        formula.text = nl ? nl.formula : ""
        dlg.params = nl ? nl.parameters.map(q => ({ name: q.name, start: String(q.start), lower: q.lower === undefined || q.lower === null ? "" : String(q.lower), upper: q.upper === undefined || q.upper === null ? "" : String(q.upper) })) : []
        dlg.error = ""
        open()
        formula.forceActiveFocus()
    }

    // Parameters of the formula, keeping the values typed so far.
    function refreshParams() {
        const r = Api.tryCall("model.parameters", { response: dlg.rid, formula: formula.text })
        if (!r.ok) { dlg.error = r.error; return }
        dlg.error = ""
        dlg.params = r.result.map(q => {
            const old = dlg.params.find(o => o.name === q.name)
            return old ? old : { name: q.name, start: String(q.start), lower: q.lower === undefined || q.lower === null ? "" : String(q.lower), upper: q.upper === undefined || q.upper === null ? "" : String(q.upper) }
        })
    }

    function setParam(i, key, text) {
        const ps = dlg.params.slice()
        ps[i] = Object.assign({}, ps[i])
        ps[i][key] = text
        dlg.params = ps
    }

    onAccepted: {
        const num = t => t.trim() === "" ? null : Number(t)
        const parameters = dlg.params.map(q => ({ name: q.name, start: Number(q.start), lower: num(q.lower), upper: num(q.upper) }))
        const r = Api.tryCall("model.nonlinear", { response: dlg.rid, formula: formula.text, parameters: parameters })
        if (!r.ok) {
            dlg.error = r.error
            open()
        }
    }

    ColumnLayout {
        id: column
        width: parent.width
        spacing: 6
        TextField {
            id: formula
            Layout.fillWidth: true
            font.family: "monospace"
            placeholderText: qsTr("e.g. c + a * (1 - exp(-k * Time))")
            onTextEdited: paramTimer.restart()
            ToolTip.visible: hovered && !activeFocus
            ToolTip.delay: 800
            ToolTip.text: qsTr("Factors by symbol or name (actual units; names with spaces in double quotes); other names are parameters. Functions: exp, ln, log10, sqrt, abs, sin, cos, tan, atan, tanh.")
        }
        Timer { id: paramTimer; interval: 300; onTriggered: dlg.refreshParams() }
        Label {
            Layout.fillWidth: true
            visible: dlg.error.length > 0
            text: dlg.error
            color: Theme.error
            wrapMode: Text.WordWrap
        }
        GridLayout {
            Layout.fillWidth: true
            visible: dlg.params.length > 0
            columns: 4
            Label { Layout.row: 0; Layout.column: 0; text: qsTr("Parameter"); font.bold: true }
            Label { Layout.row: 0; Layout.column: 1; text: qsTr("Start"); font.bold: true }
            Label { Layout.row: 0; Layout.column: 2; text: qsTr("Lower bound"); font.bold: true }
            Label { Layout.row: 0; Layout.column: 3; text: qsTr("Upper bound"); font.bold: true }
            Repeater {
                model: dlg.params
                delegate: Label {
                    required property var modelData
                    required property int index
                    Layout.row: index + 1
                    Layout.column: 0
                    text: modelData.name
                    font.family: "monospace"
                }
            }
            Repeater {
                model: dlg.params.length * 3
                delegate: TextField {
                    required property int index
                    readonly property int row: Math.floor(index / 3)
                    readonly property string key: ["start", "lower", "upper"][index % 3]
                    Layout.row: row + 1
                    Layout.column: 1 + index % 3
                    Layout.fillWidth: true
                    text: dlg.params[row] ? dlg.params[row][key] : ""
                    placeholderText: key === "start" ? "1" : (key === "lower" ? "−∞" : "∞")
                    horizontalAlignment: Text.AlignRight
                    validator: DoubleValidator { notation: DoubleValidator.ScientificNotation; locale: "C" }
                    onEditingFinished: dlg.setParam(row, key, text)
                }
            }
        }
    }
}
