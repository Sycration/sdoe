import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Sequential experimentation: settings for the next run at today's
// environmental conditions, chosen for information or for best predicted outcome.
Dialog {
    id: dlg
    title: qsTr("Next run")
    modal: true
    anchors.centerIn: Overlay.overlay
    width: Math.min(620, Overlay.overlay ? Overlay.overlay.width - 40 : 620)
    height: Math.min(implicitHeight, Overlay.overlay ? Overlay.overlay.height - 40 : implicitHeight)
    standardButtons: Dialog.Close
    property var factors: []
    property var envValues: ({})
    property var suggestion: null
    // Proposals of expected improvement ({table, values, notes}).
    property var proposals: null
    // Responses with the goal Maximize or Minimize.
    property var targets: []
    property int seenEpoch: -1

    onAboutToShow: {
        const st = Api.call("project.state", {})
        if (st && st.epoch !== dlg.seenEpoch) {
            dlg.seenEpoch = st.epoch
            dlg.envValues = {}
        }
        const f = Api.call("factors.list", {})
        dlg.factors = f ? f.filter(x => x.role === "Environmental") : []
        const v = {}
        for (const x of dlg.factors) v[x.id] = dlg.envValues[x.id] !== undefined ? dlg.envValues[x.id] : x.center
        dlg.envValues = v
        dlg.suggestion = null
        dlg.proposals = null
        dlg.targets = (Api.call("responses.list", {}) || []).filter(r => r.goal === "Maximize" || r.goal === "Minimize")
    }

    function suggest() {
        if (ei.checked) {
            const t = dlg.targets[eiResponse.currentIndex]
            if (!t) return
            Api.run("design.bayes", { response: t.id, runs: eiRuns.value, env: dlg.envValues }, r => { dlg.proposals = r; dlg.suggestion = null })
            return
        }
        Api.run("design.next_run", { env: dlg.envValues, mode: best.checked ? "best" : "info" }, r => { dlg.suggestion = r; dlg.proposals = null })
    }

    // Selects expected improvement for the first target response and
    // proposes `runs` runs (the screenshot tour).
    function proposeImprovement(runs) {
        ei.checked = true
        eiRuns.value = runs
        suggest()
    }

    contentHeight: column.implicitHeight
    ColumnLayout {
        id: column
        width: parent.width
        height: parent.height
        spacing: 8
        ScrollView {
            id: envScroll
            visible: dlg.factors.length > 0
            Layout.fillWidth: true
            Layout.preferredHeight: Math.min(envGrid.implicitHeight, (Overlay.overlay ? Overlay.overlay.height : 600) * 0.4)
            contentWidth: availableWidth
            clip: true
            GridLayout {
                id: envGrid
                width: envScroll.availableWidth
                columns: 2
                Repeater {
                    model: dlg.factors
                    delegate: Label {
                        required property var modelData
                        required property int index
                        Layout.row: index
                        Layout.column: 0
                        text: modelData.name + (modelData.units ? " [" + modelData.units + "]" : "")
                    }
                }
                Repeater {
                    model: dlg.factors
                    delegate: FactorValueEditor {
                        required property var modelData
                        required property int index
                        Layout.row: index
                        Layout.column: 1
                        Layout.preferredWidth: 160
                        factor: modelData
                        value: dlg.envValues[modelData.id] || ""
                        onEdited: (v) => {
                            const e = Object.assign({}, dlg.envValues)
                            e[modelData.id] = v
                            dlg.envValues = e
                            dlg.suggestion = null
                        }
                    }
                }
            }
        }
        RowLayout {
            RadioButton { id: info; text: qsTr("Most informative"); checked: true }
            RadioButton { id: best; text: qsTr("Best predicted") }
            RadioButton { id: ei; text: qsTr("Expected improvement"); enabled: dlg.targets.length > 0 }
            Item { Layout.fillWidth: true }
            Button { text: qsTr("Suggest"); highlighted: true; enabled: !Api.busy; onClicked: dlg.suggest() }
        }
        RowLayout {
            visible: ei.checked
            FitComboBox {
                id: eiResponse
                model: dlg.targets.map(r => r.name)
            }
            Label { text: qsTr("Runs") }
            SpinBox { id: eiRuns; from: 1; to: 20; value: 1; editable: true }
        }
        Repeater {
            model: dlg.proposals ? dlg.proposals.notes : []
            delegate: Label {
                required property string modelData
                Layout.fillWidth: true
                text: modelData
                wrapMode: Text.WordWrap
                color: Theme.muted
            }
        }
        ResultTable {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            visible: dlg.proposals !== null
            table: dlg.proposals ? dlg.proposals.table : null
        }
        Button {
            visible: dlg.proposals !== null
            text: dlg.proposals && dlg.proposals.values.length > 1 ? qsTr("Add as planned runs") : qsTr("Add as planned run")
            onClicked: {
                for (const v of dlg.proposals.values)
                    if (Api.call("design.add_run", { values: v, type: "improvement" }) === undefined) return
                dlg.close()
            }
        }
        ResultTable {
            Layout.fillWidth: true
            Layout.preferredHeight: implicitHeight
            visible: dlg.suggestion !== null
            table: dlg.suggestion ? dlg.suggestion.table : null
        }
        Label {
            Layout.fillWidth: true
            visible: dlg.suggestion !== null && dlg.suggestion.predictions.length > 0
            text: dlg.suggestion ? dlg.suggestion.predictions.join("\n") : ""
            wrapMode: Text.WordWrap
            color: Theme.muted
        }
        Button {
            visible: dlg.suggestion !== null
            text: qsTr("Add as planned run")
            onClicked: {
                if (Api.call("design.add_run", { values: dlg.suggestion.values, type: best.checked ? "best" : "sequential" }) !== undefined) dlg.close()
            }
        }
    }
}
