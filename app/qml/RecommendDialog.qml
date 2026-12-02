import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Candidate designs for the goal of the study and the factors of the
// project, within an optional run budget.
Dialog {
    id: dlg
    title: qsTr("Recommend a design")
    modal: true
    anchors.centerIn: Overlay.overlay
    width: Math.min(640, Overlay.overlay ? Overlay.overlay.width - 40 : 640)
    height: Math.min(520, Overlay.overlay ? Overlay.overlay.height - 40 : 520)
    standardButtons: Dialog.Close
    property var goals: []
    property var recommendations: []
    property var notes: []
    signal chosen(string method, var options)

    function start(goal, budget) {
        const g = Api.call("design.goals", {})
        if (g) dlg.goals = g
        if (goal !== undefined) goalBox.currentIndex = Math.max(0, dlg.goals.findIndex(x => x.key === goal))
        if (budget !== undefined) budgetField.text = String(budget)
        open()
        refresh()
    }

    function refresh() {
        const goal = dlg.goals[goalBox.currentIndex]
        if (!goal) return
        const r = Api.call("design.recommend", { goal: goal.key, budget: budgetField.text.trim() })
        dlg.recommendations = r ? r.recommendations : []
        dlg.notes = r ? r.notes : []
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 8
        RowLayout {
            Layout.fillWidth: true
            FitComboBox {
                id: goalBox
                Layout.fillWidth: true
                model: dlg.goals.map(g => g.label)
                onActivated: dlg.refresh()
            }
            Label { text: qsTr("Runs at most") }
            TextField {
                id: budgetField
                Layout.preferredWidth: 70
                selectByMouse: true
                validator: IntValidator { bottom: 0; top: 100000 }
                onEditingFinished: dlg.refresh()
            }
        }
        Repeater {
            model: dlg.notes
            delegate: Label {
                required property string modelData
                Layout.fillWidth: true
                text: modelData
                wrapMode: Text.WordWrap
                color: Theme.muted
            }
        }
        ListView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 6
            model: dlg.recommendations
            ScrollBar.vertical: ScrollBar {}
            delegate: Frame {
                id: card
                required property var modelData
                width: ListView.view.width - 12
                opacity: modelData.within_budget ? 1 : 0.6
                RowLayout {
                    anchors.fill: parent
                    spacing: 10
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Label {
                            text: qsTr("%1, %2 runs").arg(card.modelData.name).arg(card.modelData.runs)
                            font.bold: true
                        }
                        Label {
                            Layout.fillWidth: true
                            text: card.modelData.reason
                            wrapMode: Text.WordWrap
                            color: Theme.muted
                        }
                    }
                    Button {
                        text: qsTr("Use")
                        onClicked: { dlg.chosen(card.modelData.method, card.modelData.options); dlg.close() }
                    }
                }
            }
        }
    }
}
