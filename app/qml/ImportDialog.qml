import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Maps the columns of delimited text or a worksheet to factors, responses
// and run fields.
Dialog {
    id: dlg
    title: qsTr("Import data")
    modal: true
    anchors.centerIn: Overlay.overlay
    width: Math.min(760, Overlay.overlay ? Overlay.overlay.width - 40 : 760)
    height: Math.min(560, Overlay.overlay ? Overlay.overlay.height - 40 : 560)
    standardButtons: Dialog.Cancel
    // Source parameters of import.preview: { text } or { data, sheet }.
    property var source: ({})
    property var preview: null
    property var mapping: []
    // Targets chosen for more than one column (each existing factor, response
    // or run field takes one column).
    readonly property var duplicates: {
        const seen = {}, dup = []
        for (const m of dlg.mapping) {
            if (m === "ignore" || m.startsWith("new_")) continue
            if (seen[m] && dup.indexOf(m) < 0) dup.push(m)
            seen[m] = true
        }
        return dup
    }

    function setTarget(i, key) {
        const m = dlg.mapping.slice()
        m[i] = key
        dlg.mapping = m
    }

    function params() {
        return Object.assign({ missing: missing.text }, dlg.source)
    }

    function load(src) {
        dlg.source = src
        missing.text = "NA, N/A, NaN, ., -, ?, #N/A, missing"
        refresh()
    }

    function refresh() {
        const p = Api.call("import.preview", params())
        if (!p) return
        dlg.preview = p
        dlg.mapping = p.columns.map(c => c.suggestion)
        if (!dlg.visible) open()
    }

    function kindText(c) {
        const k = { numeric: qsTr("numeric"), categorical: qsTr("categorical"), text: qsTr("text"), empty: qsTr("empty") }[c.kind] || c.kind
        return c.missing > 0 ? qsTr("%1, %2 missing").arg(k).arg(c.missing) : k
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8
        RowLayout {
            Layout.fillWidth: true
            FitComboBox {
                visible: dlg.preview !== null && dlg.preview.sheets.length > 1
                model: dlg.preview ? dlg.preview.sheets : []
                currentIndex: dlg.preview ? dlg.preview.sheets.indexOf(dlg.preview.sheet) : -1
                onActivated: (i) => { dlg.source = Object.assign({}, dlg.source, { sheet: dlg.preview.sheets[i] }); dlg.refresh() }
            }
            Label {
                text: dlg.preview ? qsTr("%1 rows, %2 columns").arg(dlg.preview.rows).arg(dlg.preview.columns.length) : ""
                color: Theme.muted
            }
            Item { Layout.fillWidth: true }
            Label { text: qsTr("Missing") }
            TextField {
                id: missing
                Layout.preferredWidth: 220
                selectByMouse: true
                onEditingFinished: if (dlg.visible) dlg.refresh()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Cell texts that mean a missing value, separated by commas")
            }
        }
        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: dlg.preview ? dlg.preview.columns : []
            ScrollBar.vertical: ScrollBar {}
            delegate: RowLayout {
                id: row
                required property var modelData
                required property int index
                width: ListView.view.width
                spacing: 10
                Label {
                    text: row.modelData.name
                    font.bold: true
                    Layout.preferredWidth: Math.min(180, row.width * 0.25)
                    elide: Text.ElideRight
                }
                Label {
                    text: dlg.kindText(row.modelData)
                    color: Theme.muted
                    Layout.preferredWidth: Math.min(150, row.width * 0.18)
                    elide: Text.ElideRight
                }
                Label {
                    text: row.modelData.sample.join(", ")
                    color: Theme.muted
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                }
                FitComboBox {
                    Layout.preferredWidth: Math.min(260, row.width * 0.4)
                    model: dlg.preview.targets.map(t => t[1])
                    currentIndex: Math.max(0, dlg.preview.targets.findIndex(t => t[0] === dlg.mapping[row.index]))
                    onActivated: (i) => dlg.setTarget(row.index, dlg.preview.targets[i][0])
                }
            }
        }
        RowLayout {
            RadioButton { id: append; text: qsTr("Append runs"); checked: true }
            RadioButton { id: replace; text: qsTr("Replace runs") }
            Label {
                Layout.fillWidth: true
                visible: dlg.duplicates.length > 0
                text: qsTr("More than one column has the same target.")
                color: Theme.error
                elide: Text.ElideRight
            }
            Item { Layout.fillWidth: true; visible: dlg.duplicates.length === 0 }
            Button {
                text: qsTr("Import")
                highlighted: true
                enabled: dlg.duplicates.length === 0
                onClicked: {
                    if (replace.checked) confirmReplace.open()
                    else dlg.apply()
                }
            }
        }
    }

    function apply() {
        const r = Api.call("import.apply", Object.assign(params(), { mapping: dlg.mapping, mode: append.checked ? "append" : "replace" }))
        if (r) {
            dlg.close()
            Api.message(qsTr("Imported %1 runs.").arg(r.runs) + (r.messages.length ? " " + r.messages.join(" ") : ""))
        }
    }

    Dialog {
        id: confirmReplace
        anchors.centerIn: Overlay.overlay
        modal: true
        title: qsTr("Replace runs")
        standardButtons: Dialog.Yes | Dialog.No
        Label { text: qsTr("Replace all runs of the project with the imported ones?") }
        onAccepted: dlg.apply()
    }
}
