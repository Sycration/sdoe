import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Runs a command script (a saved command log) on the current project,
// leaving out the kinds of commands that are not checked.
Dialog {
    id: dlg
    title: qsTr("Run script")
    modal: true
    anchors.centerIn: Overlay.overlay
    standardButtons: Dialog.Ok | Dialog.Cancel
    property string text: ""
    property var counts: ({})
    readonly property var kinds: [
        ["project", qsTr("Open or create the project")],
        ["setup", qsTr("Factors, responses and constraints")],
        ["design", qsTr("Design")],
        ["data", qsTr("Runs and data entry")],
        ["analysis", qsTr("Models")],
        ["optimize", qsTr("Optimisation settings")],
        ["other", qsTr("Other")]
    ]
    // By default the script repeats the analysis on the data of the current
    // project.
    property var run: ({ project: false, setup: false, design: false, data: false, analysis: true, optimize: true, other: true })

    function load(t) {
        let s
        try { s = JSON.parse(t) } catch (e) { Api.error(qsTr("The file is not a script.")); return }
        const list = Array.isArray(s) ? s : (s.commands || [])
        const c = {}
        for (const cmd of list) {
            const k = cmd.kind || "other"
            c[k] = (c[k] || 0) + 1
        }
        dlg.counts = c
        dlg.text = t
        open()
    }

    ColumnLayout {
        Repeater {
            model: dlg.kinds
            delegate: CheckBox {
                required property var modelData
                visible: (dlg.counts[modelData[0]] || 0) > 0
                text: modelData[1] + " (" + (dlg.counts[modelData[0]] || 0) + ")"
                checked: !!dlg.run[modelData[0]]
                onToggled: { const r = Object.assign({}, dlg.run); r[modelData[0]] = checked; dlg.run = r }
            }
        }
    }

    onAccepted: {
        const skip = dlg.kinds.map(k => k[0]).filter(k => !dlg.run[k])
        const r = Api.call("script.run", { script: dlg.text, skip: skip })
        if (!r) return
        if (r.failed > 0) Api.error(qsTr("Command %1 (%2) failed: %3").arg(r.errors[0].index + 1).arg(r.errors[0].method).arg(r.errors[0].error))
        else Api.message(qsTr("Ran %1 commands.").arg(r.ran))
    }
}
