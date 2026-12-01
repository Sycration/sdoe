import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Candidate models of a response side by side (fit statistics,
// cross-validated and validation errors); the chosen one replaces the
// current model.
Dialog {
    id: dlg
    title: qsTr("Compare models")
    modal: true
    anchors.centerIn: Overlay.overlay
    width: Math.min(1100, Overlay.overlay ? Overlay.overlay.width - 40 : 1100)
    height: Math.min(560, Overlay.overlay ? Overlay.overlay.height - 40 : 560)
    standardButtons: Dialog.Close
    property string rid: ""
    property bool envInteractions: true
    property var comparison: null
    readonly property var ranks: ["auto", "cv", "validation", "aicc", "bic", "adj_r2", "pred_r2"]

    function load() {
        Api.run("model.compare", { response: dlg.rid, env_interactions: dlg.envInteractions, rank: dlg.ranks[rankBox.currentIndex] }, r => dlg.comparison = r)
    }

    function show(id, env) {
        dlg.rid = id
        dlg.envInteractions = env
        dlg.comparison = null
        open()
        load()
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 6
        RowLayout {
            Layout.fillWidth: true
            Label { text: qsTr("Rank by") }
            FitComboBox {
                id: rankBox
                model: [qsTr("Automatic"), qsTr("RMSE (5-fold)"), qsTr("Validation RMSE"), qsTr("AICc"), qsTr("BIC"), qsTr("Adjusted R²"), qsTr("Predicted R²")]
                onActivated: dlg.load()
            }
            Item { Layout.fillWidth: true }
            Button {
                text: qsTr("Use model")
                enabled: !!dlg.comparison && candidates.currentRow >= 0 && !Api.busy
                onClicked: {
                    const c = dlg.comparison.candidates[candidates.currentRow]
                    if (Api.call("model.set", { response: dlg.rid, formula: c.formula, transform: c.transform }) !== undefined) dlg.load()
                }
            }
        }
        ResultTable {
            id: candidates
            Layout.fillWidth: true
            Layout.fillHeight: true
            selectable: true
            table: dlg.comparison ? dlg.comparison.table : null
        }
    }
}
