import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Template and format of the exported report.
Dialog {
    id: dlg
    title: qsTr("Export report")
    modal: true
    anchors.centerIn: Overlay.overlay
    standardButtons: Dialog.Ok | Dialog.Cancel
    readonly property var templates: ["full", "summary", "data"]
    readonly property var formats: ["pdf", "docx", "html"]
    readonly property string template: templates[templateBox.currentIndex]
    readonly property string format: formats[formatBox.currentIndex]
    signal chosen(string template, string format)
    GridLayout {
        columns: 2
        Label { text: qsTr("Template") }
        FitComboBox {
            id: templateBox
            model: [qsTr("Full report"), qsTr("Summary"), qsTr("Data sheet")]
        }
        Label { text: qsTr("Format") }
        FitComboBox {
            id: formatBox
            model: [qsTr("PDF"), qsTr("Word (.docx)"), qsTr("HTML")]
        }
    }
    onAccepted: chosen(template, format)
}
