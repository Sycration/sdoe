import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Run sheet: data entry for factor settings, measured environment and responses.
Item {
    id: page
    property var state: ({})
    // Factor and response columns: {key, name, categorical}.
    property var columns: []
    signal importRequested()
    signal exportRequested()

    function reload() {
        const s = Api.call("project.state", {})
        if (s) page.state = s
        const c = Api.call("explore.columns", {})
        if (c && JSON.stringify(c) !== JSON.stringify(page.columns)) page.columns = c
    }
    Connections {
        target: Backend
        function onChanged() { page.reload() }
    }
    Component.onCompleted: reload()

    // Selects the runs that satisfy a condition (the screenshot tour).
    function selectWhere(text) {
        const r = Api.call("runs.select", { where: text })
        if (r) sheet.selectRows(r.rows)
    }

    function startEdit(row, column, seed) {
        sheet.setCurrent(row, column)
        sheet.beginEdit(row, column, seed)
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 6

        RowLayout {
            Layout.fillWidth: true
            Button { text: qsTr("Randomize order"); onClicked: Api.call("runs.randomize", {}) }
            Button {
                text: qsTr("Sort")
                onClicked: sortMenu.popup()
                FitMenu {
                    id: sortMenu
                    MenuItem { text: qsTr("By run order"); onTriggered: Api.call("runs.sort", { by: "run" }) }
                    MenuItem { text: qsTr("By standard order"); onTriggered: Api.call("runs.sort", { by: "std" }) }
                    MenuItem { text: qsTr("By column…"); enabled: page.columns.length > 0; onTriggered: sortDialog.open() }
                }
            }
            Button {
                text: qsTr("Select…")
                enabled: page.state.runs > 0
                onClicked: selectDialog.open()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Select the runs that satisfy a condition, e.g. A > 50 and Catalyst = Pd")
            }
            Button {
                text: qsTr("Recode…")
                enabled: page.state.runs > 0 && page.columns.length > 0
                onClicked: recodeDialog.start()
            }
            Button {
                text: qsTr("Next run…")
                enabled: page.state.factors > 0
                onClicked: nextRun.open()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Suggest settings for one more run given the current environmental conditions")
            }
            Button {
                text: qsTr("Validation split…")
                enabled: page.state.runs > 0
                onClicked: splitDialog.open()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Hold out measured runs at random to validate and test the models")
            }
            Item { Layout.fillWidth: true }
            Button { text: qsTr("Import…"); onClicked: page.importRequested() }
            Button { text: qsTr("Export…"); enabled: page.state.runs > 0; onClicked: page.exportRequested() }
        }

        SheetView {
            id: sheet
            sheet: "runs"
            Layout.fillWidth: true
            Layout.fillHeight: true
        }

        RowLayout {
            Layout.fillWidth: true
            ProgressBar {
                Layout.preferredWidth: 160
                from: 0
                to: Math.max(1, page.state.runs || 0)
                value: page.state.done || 0
            }
            Label {
                text: qsTr("%1 of %2 runs done").arg(page.state.done || 0).arg(page.state.runs || 0)
                color: Theme.muted
            }
            Item { Layout.fillWidth: true }
            Repeater {
                model: [[Theme.envAccent, qsTr("Environmental (measure)")], [Theme.noiseAccent, qsTr("Noise")], [Theme.respAccent, qsTr("Response")]]
                delegate: RowLayout {
                    required property var modelData
                    spacing: 4
                    Rectangle { width: 12; height: 4; color: modelData[0] }
                    Label { text: modelData[1]; color: Theme.muted; rightPadding: 10 }
                }
            }
        }
    }

    NextRunDialog { id: nextRun }
    // Opens the Next run dialog, optionally with a suggestion (the
    // screenshot tour).
    function openNextRun(suggest) { nextRun.open(); if (suggest) nextRun.suggest() }
    function openImprovement(runs) { nextRun.open(); nextRun.proposeImprovement(runs) }
    function closeDialogs() { nextRun.close() }

    Dialog {
        id: sortDialog
        title: qsTr("Sort runs")
        modal: true
        anchors.centerIn: Overlay.overlay
        standardButtons: Dialog.Ok | Dialog.Cancel
        RowLayout {
            FitComboBox { id: sortColumn; model: page.columns.map(c => c.name) }
            CheckBox { id: sortDesc; text: qsTr("Descending") }
        }
        onAccepted: if (sortColumn.currentIndex >= 0) Api.call("runs.sort", { by: page.columns[sortColumn.currentIndex].key, descending: sortDesc.checked })
    }

    Dialog {
        id: selectDialog
        title: qsTr("Select runs")
        modal: true
        anchors.centerIn: Overlay.overlay
        standardButtons: Dialog.Ok | Dialog.Cancel
        onOpened: { condition.forceActiveFocus(); condition.selectAll() }
        TextField {
            id: condition
            implicitWidth: 360
            selectByMouse: true
            placeholderText: qsTr("e.g. Temperature > 50 and Status = Done")
            onAccepted: selectDialog.accept()
        }
        onAccepted: {
            const r = Api.call("runs.select", { where: condition.text })
            if (!r) return
            sheet.selectRows(r.rows)
            Api.message(qsTr("%1 runs selected.").arg(r.rows.length))
        }
    }

    // New values for the distinct values of one column.
    Dialog {
        id: recodeDialog
        title: qsTr("Recode")
        modal: true
        anchors.centerIn: Overlay.overlay
        standardButtons: Dialog.Ok | Dialog.Cancel
        height: Math.min(520, Overlay.overlay ? Overlay.overlay.height - 40 : 520)
        property var values: []
        property var edits: ({})
        function start() {
            if (recodeColumn.currentIndex < 0) recodeColumn.currentIndex = 0
            load()
            open()
        }
        function load() {
            const c = page.columns[recodeColumn.currentIndex]
            const r = c ? Api.call("runs.distinct", { column: c.key }) : null
            values = r ? r.values : []
            edits = ({})
        }
        ColumnLayout {
            anchors.fill: parent
            FitComboBox {
                id: recodeColumn
                model: page.columns.map(c => c.name)
                onActivated: recodeDialog.load()
            }
            ListView {
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredHeight: contentHeight
                Layout.preferredWidth: 380
                clip: true
                model: recodeDialog.values
                ScrollBar.vertical: ScrollBar {}
                delegate: RowLayout {
                    id: vrow
                    required property var modelData
                    width: ListView.view.width
                    Label { text: vrow.modelData.value; Layout.preferredWidth: 140; elide: Text.ElideRight }
                    Label { text: vrow.modelData.count; color: Theme.muted; Layout.preferredWidth: 40; horizontalAlignment: Text.AlignRight }
                    TextField {
                        Layout.fillWidth: true
                        selectByMouse: true
                        placeholderText: vrow.modelData.value
                        onTextEdited: { const e = recodeDialog.edits; e[vrow.modelData.value] = text; recodeDialog.edits = e }
                    }
                }
            }
        }
        onAccepted: {
            const c = page.columns[recodeColumn.currentIndex]
            // An empty field keeps the value; NA clears numeric cells.
            const map = Object.keys(edits).filter(k => edits[k].trim() !== "" && edits[k].trim() !== k)
                .map(k => [k, !c.categorical && edits[k].trim().toUpperCase() === "NA" ? "" : edits[k].trim()])
            if (!c || map.length === 0) return
            const r = Api.call("runs.recode", { column: c.key, map: map })
            if (r) Api.message(qsTr("%1 cells changed.").arg(r.changed))
        }
    }

    // Random assignment of the measured runs to fitting, validation and test.
    Dialog {
        id: splitDialog
        title: qsTr("Validation split")
        modal: true
        anchors.centerIn: Overlay.overlay
        standardButtons: Dialog.Ok | Dialog.Cancel
        GridLayout {
            columns: 2
            Label { text: qsTr("Validation runs (%)") }
            ValueField { id: valPct; Layout.preferredWidth: 80; text: "20" }
            Label { text: qsTr("Test runs (%)") }
            ValueField { id: testPct; Layout.preferredWidth: 80; text: "0" }
        }
        onAccepted: {
            const r = Api.call("runs.validation_split", { validation: Number(valPct.text) / 100, test: Number(testPct.text) / 100 })
            if (r) Api.message(qsTr("%1 validation and %2 test runs.").arg(r.validation).arg(r.test))
        }
    }
}
