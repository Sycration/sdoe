import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Analysis of all responses together: a summary of their models, principal
// components, partial least squares and multivariate tests.
Item {
    id: view
    // The responses of the project ([{id, name}]).
    property var responses: []
    // Selects response `index` for the single-response analysis.
    signal responseChosen(int index)
    // Ids of the responses in the joint analyses.
    property var chosen: []
    property var summary: null
    property var pca: null
    property var pls: null
    property var manova: null
    property string error: ""
    property int gen: 0

    onResponsesChanged: {
        const ids = view.responses.map(r => r.id)
        const kept = view.chosen.filter(id => ids.indexOf(id) >= 0)
        view.chosen = kept.length >= 2 ? kept : ids
    }

    function toggle(id, on) {
        const c = view.chosen.filter(x => x !== id)
        if (on) c.push(id)
        view.chosen = view.responses.map(r => r.id).filter(x => c.indexOf(x) >= 0)
        refresh()
    }

    function params(extra) {
        return Object.assign({ responses: view.chosen }, extra || {})
    }

    function refresh() {
        if (!view.visible) return
        const g = ++view.gen
        const t = tabs.currentIndex
        const done = (assign) => (r => {
            if (g !== view.gen) return
            view.error = r.ok ? "" : r.error
            assign(r.ok ? r.result : null)
        })
        if (t === 0) Api.fetchLatest("multi:summary", "analysis.summary", {}, done(v => view.summary = v))
        else if (t === 1) Api.fetchLatest("multi:pca", "analysis.pca", params({ scale: pcaScale.checked }), done(v => view.pca = v))
        else if (t === 2) Api.fetchLatest("multi:pls", "analysis.pls", params({ formula: formula.text, components: plsComp.value, scale: plsScale.checked }), done(v => view.pls = v))
        else Api.fetchLatest("multi:manova", "analysis.manova", params({ formula: formula.text, test: ["pillai", "wilks", "hotelling", "roy"][test.currentIndex] }), done(v => view.manova = v))
    }

    function showTab(i) { tabs.currentIndex = i }

    onVisibleChanged: if (visible) refresh()
    Connections {
        target: Backend
        function onChanged() { view.refresh() }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 6

        RowLayout {
            Layout.fillWidth: true
            FitComboBox {
                Layout.preferredWidth: 160
                model: view.responses.map(r => r.name).concat([qsTr("All responses")])
                currentIndex: view.responses.length
                onActivated: (i) => { if (i < view.responses.length) { view.responseChosen(i); currentIndex = view.responses.length } }
            }
            Flow {
                Layout.fillWidth: true
                spacing: 4
                visible: tabs.currentIndex > 0
                Repeater {
                    model: view.responses
                    delegate: CheckBox {
                        required property var modelData
                        text: modelData.name
                        checked: view.chosen.indexOf(modelData.id) >= 0
                        enabled: !checked || view.chosen.length > 2
                        onToggled: view.toggle(modelData.id, checked)
                    }
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            visible: tabs.currentIndex >= 2
            TextField {
                id: formula
                Layout.fillWidth: true
                font.family: "monospace"
                placeholderText: qsTr("Model formula (empty: the terms of the responses' models)")
                onAccepted: view.refresh()
            }
            Button { text: qsTr("Apply"); onClicked: view.refresh() }
        }

        TabBar {
            id: tabs
            Layout.fillWidth: true
            onCurrentIndexChanged: view.refresh()
            TabButton { text: qsTr("Summary") }
            TabButton { text: qsTr("Principal components") }
            TabButton { text: qsTr("PLS") }
            TabButton { text: qsTr("MANOVA") }
        }

        Label {
            Layout.fillWidth: true
            visible: view.error.length > 0
            text: view.error
            color: Theme.error
            wrapMode: Text.WordWrap
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: tabs.currentIndex

            // Summary.
            SplitView {
                ScrollView {
                    id: sumLeft
                    SplitView.preferredWidth: view.width * 0.5
                    SplitView.minimumWidth: 320
                    contentWidth: availableWidth
                    clip: true
                    ColumnLayout {
                        width: sumLeft.availableWidth - 8
                        spacing: 6
                        ResultTable {
                            Layout.fillWidth: true
                            Layout.preferredHeight: implicitHeight
                            table: view.summary ? view.summary.table : null
                        }
                        ResultTable {
                            Layout.fillWidth: true
                            Layout.preferredHeight: implicitHeight
                            table: view.summary ? view.summary.terms : null
                        }
                    }
                }
                GridLayout {
                    SplitView.fillWidth: true
                    columns: 1
                    PlotView { Layout.fillWidth: true; Layout.fillHeight: true; plot: view.summary ? view.summary.pvalues : null }
                    PlotView { Layout.fillWidth: true; Layout.fillHeight: true; plot: view.summary ? view.summary.correlation : null }
                }
            }

            // Principal components.
            SplitView {
                ScrollView {
                    id: pcaLeft
                    SplitView.preferredWidth: view.width * 0.42
                    SplitView.minimumWidth: 320
                    contentWidth: availableWidth
                    clip: true
                    ColumnLayout {
                        width: pcaLeft.availableWidth - 8
                        spacing: 6
                        RowLayout {
                            CheckBox { id: pcaScale; text: qsTr("Standardise"); checked: true; onToggled: view.refresh() }
                            Item { Layout.fillWidth: true }
                            FitComboBox {
                                id: pcSave
                                model: view.pca ? view.pca.components.rows.map(r => r[0]) : []
                            }
                            Button {
                                text: qsTr("Save as response")
                                enabled: view.pca !== null && pcSave.currentIndex >= 0
                                onClicked: Api.call("analysis.save_component", view.params({ component: pcSave.currentIndex + 1, scale: pcaScale.checked }))
                            }
                        }
                        ResultTable {
                            Layout.fillWidth: true
                            Layout.preferredHeight: implicitHeight
                            table: view.pca ? view.pca.components : null
                        }
                        ResultTable {
                            Layout.fillWidth: true
                            Layout.preferredHeight: implicitHeight
                            table: view.pca ? view.pca.loadings : null
                        }
                    }
                }
                ColumnLayout {
                    id: pcaPlots
                    SplitView.fillWidth: true
                    PlotView { Layout.fillWidth: true; Layout.preferredHeight: pcaPlots.height * 0.36; compact: true; plot: view.pca ? view.pca.plots[0] : null }
                    PlotView { Layout.fillWidth: true; Layout.fillHeight: true; plot: view.pca && view.pca.plots.length > 1 ? view.pca.plots[1] : null }
                }
            }

            // Partial least squares.
            SplitView {
                ScrollView {
                    id: plsLeft
                    SplitView.preferredWidth: view.width * 0.5
                    SplitView.minimumWidth: 320
                    contentWidth: availableWidth
                    clip: true
                    ColumnLayout {
                        width: plsLeft.availableWidth - 8
                        spacing: 6
                        RowLayout {
                            Label { text: qsTr("Components") }
                            SpinBox {
                                id: plsComp
                                from: 0
                                to: 50
                                value: 0
                                editable: true
                                textFromValue: v => v === 0 ? qsTr("Auto") : String(v)
                                valueFromText: t => t === qsTr("Auto") ? 0 : parseInt(t)
                                onValueModified: view.refresh()
                            }
                            CheckBox { id: plsScale; text: qsTr("Standardise responses"); checked: true; onToggled: view.refresh() }
                        }
                        Repeater {
                            model: view.pls ? view.pls.notes : []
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
                            table: view.pls ? view.pls.stats : null
                        }
                        ResultTable {
                            Layout.fillWidth: true
                            Layout.preferredHeight: implicitHeight
                            table: view.pls ? view.pls.variance : null
                        }
                        ResultTable {
                            Layout.fillWidth: true
                            Layout.preferredHeight: implicitHeight
                            table: view.pls ? view.pls.coefficients : null
                        }
                    }
                }
                GridLayout {
                    SplitView.fillWidth: true
                    columns: width > 700 ? 2 : 1
                    PlotView { Layout.fillWidth: true; Layout.fillHeight: true; Layout.columnSpan: parent.columns; plot: view.pls ? view.pls.plots[0] : null }
                    PlotView { Layout.fillWidth: true; Layout.fillHeight: true; compact: true; plot: view.pls ? view.pls.plots[1] : null }
                    PlotView { Layout.fillWidth: true; Layout.fillHeight: true; compact: true; plot: view.pls ? view.pls.plots[2] : null }
                }
            }

            // Multivariate tests.
            ScrollView {
                id: mvScroll
                contentWidth: availableWidth
                clip: true
                ColumnLayout {
                    width: Math.min(mvScroll.availableWidth - 8, 900)
                    spacing: 6
                    FitComboBox {
                        id: test
                        model: [qsTr("Pillai's trace"), qsTr("Wilks' lambda"), qsTr("Hotelling-Lawley trace"), qsTr("Roy's largest root")]
                        onActivated: view.refresh()
                    }
                    Repeater {
                        model: view.manova ? view.manova.notes : []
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
                        table: view.manova ? view.manova.table : null
                    }
                }
            }
        }
    }
}
