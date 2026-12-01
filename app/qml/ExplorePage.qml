import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Exploratory plots of the run data: column summary, distributions, box
// plots, a scatterplot matrix and correlations.
Item {
    id: page
    // Factor and response columns: {key, name, kind, categorical}.
    property var columns: []
    property var result: null
    property string error: ""
    // Keys of the columns of the scatterplot matrix and correlations.
    property var chosen: []
    property int seenRevision: -1
    readonly property var kinds: ["summary", "distribution", "box", "scatter_matrix", "correlation"]
    readonly property string kind: kinds[kindBox.currentIndex]
    readonly property var numericColumns: columns.filter(c => !c.categorical)

    function reloadColumns() {
        const c = Api.call("explore.columns", {})
        if (!c) return
        // A new list resets the choices of the lists that show it.
        if (JSON.stringify(c) !== JSON.stringify(page.columns)) page.columns = c
        const keys = c.map(x => x.key)
        let ch = page.chosen.filter(k => keys.indexOf(k) >= 0)
        if (ch.length === 0) ch = keys.slice(0, 5)
        page.chosen = ch
    }

    function refresh() {
        if (!visible) return
        page.seenRevision = Backend.revision
        reloadColumns()
        const base = { where: where.text, excluded: excluded.checked }
        let method = "explore.plot", p
        if (kind === "summary") {
            method = "explore.summary"
            p = base
        } else if (kind === "distribution" || kind === "box") {
            const list = kind === "box" ? page.numericColumns : page.columns
            const c = list[columnBox.currentIndex]
            if (!c) { page.result = null; return }
            p = Object.assign({ kind: kind, column: c.key }, base)
            if (kind === "box" && byBox.currentIndex > 0) p.by = page.columns[byBox.currentIndex - 1].key
        } else {
            p = Object.assign({ kind: kind, columns: page.chosen }, base)
        }
        Api.fetchLatest("explore", method, p, r => {
            page.result = r.ok ? r.result : null
            page.error = r.ok ? "" : r.error
        })
    }

    // Sets the controls from {kind, column, by, columns, where} (column
    // names) and refreshes (the screenshot tour).
    function configure(o) {
        reloadColumns()
        const byName = n => page.columns.find(c => c.name === n || c.name.startsWith(n + " ["))
        if (o.kind !== undefined) kindBox.currentIndex = Math.max(0, kinds.indexOf(o.kind))
        if (o.column !== undefined) {
            const list = kind === "box" ? page.numericColumns : page.columns
            const c = byName(o.column)
            columnBox.currentIndex = Math.max(0, list.indexOf(c))
        }
        if (o.by !== undefined) byBox.currentIndex = 1 + page.columns.indexOf(byName(o.by))
        if (o.columns !== undefined) page.chosen = o.columns.map(n => byName(n)).filter(c => c).map(c => c.key)
        if (o.where !== undefined) where.text = o.where
        refresh()
    }

    onVisibleChanged: if (visible && seenRevision !== Backend.revision) refresh()
    Connections {
        target: Backend
        function onChanged() { if (page.visible) page.refresh() }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 6

        RowLayout {
            Layout.fillWidth: true
            FitComboBox {
                id: kindBox
                model: [qsTr("Summary"), qsTr("Distribution"), qsTr("Box plot"), qsTr("Scatterplot matrix"), qsTr("Correlation")]
                onActivated: page.refresh()
            }
            FitComboBox {
                id: columnBox
                visible: page.kind === "distribution" || page.kind === "box"
                model: (page.kind === "box" ? page.numericColumns : page.columns).map(c => c.name)
                onActivated: page.refresh()
            }
            Label { text: qsTr("by"); visible: page.kind === "box" }
            FitComboBox {
                id: byBox
                visible: page.kind === "box"
                model: [qsTr("None")].concat(page.columns.map(c => c.name))
                onActivated: page.refresh()
            }
            Button {
                text: qsTr("Columns")
                visible: page.kind === "scatter_matrix" || page.kind === "correlation"
                onClicked: columnMenu.popup()
                FitMenu {
                    id: columnMenu
                    Repeater {
                        model: page.kind === "correlation" ? page.numericColumns : page.columns
                        delegate: MenuItem {
                            required property var modelData
                            text: modelData.name
                            checkable: true
                            checked: page.chosen.indexOf(modelData.key) >= 0
                            onTriggered: {
                                const ch = page.chosen.filter(k => k !== modelData.key)
                                if (checked) ch.push(modelData.key)
                                page.chosen = page.columns.map(c => c.key).filter(k => ch.indexOf(k) >= 0)
                                page.refresh()
                            }
                        }
                    }
                }
            }
            TextField {
                id: where
                Layout.fillWidth: true
                Layout.minimumWidth: 120
                selectByMouse: true
                placeholderText: qsTr("All runs, or a condition such as A > 50")
                onEditingFinished: page.refresh()
            }
            CheckBox {
                id: excluded
                text: qsTr("Excluded runs")
                onToggled: page.refresh()
            }
        }

        Label {
            Layout.fillWidth: true
            visible: page.error.length > 0
            text: page.error
            color: Theme.error
            wrapMode: Text.WordWrap
        }

        ScrollView {
            id: scroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: availableWidth
            clip: true
            ColumnLayout {
                width: scroll.availableWidth
                spacing: 8
                // One row of plots, or the scatterplot matrix as a grid.
                GridLayout {
                    id: grid
                    Layout.fillWidth: true
                    visible: !!(page.result && page.result.plots)
                    readonly property int n: page.result && page.result.size ? page.result.size : (page.result && page.result.plots ? page.result.plots.length : 1)
                    columns: Math.max(1, n)
                    rowSpacing: 0
                    columnSpacing: 0
                    Repeater {
                        model: page.result && page.result.plots ? page.result.plots : []
                        delegate: PlotView {
                            id: pv
                            required property var modelData
                            required property int index
                            readonly property bool matrix: !!(page.result && page.result.size)
                            readonly property int row: matrix ? Math.floor(index / grid.n) : 0
                            readonly property int col: matrix ? index % grid.n : index
                            readonly property real cell: Math.max(140, Math.min(260, scroll.availableWidth / grid.n))
                            plot: modelData
                            compact: matrix
                            // In the matrix, tick labels on the left column and
                            // the bottom row only, with fixed margins.
                            marginLeft: matrix ? (col === 0 ? 96 : 8) : -1
                            marginBottom: matrix ? (row === grid.n - 1 ? 40 : 6) : -1
                            hideXTicks: matrix && row !== grid.n - 1
                            hideYTicks: matrix && col !== 0
                            Layout.fillWidth: true
                            Layout.preferredWidth: matrix ? (col === 0 ? cell + 88 : cell) : 100
                            Layout.preferredHeight: matrix ? (row === grid.n - 1 ? cell + 34 : cell)
                                : (page.kind === "correlation" ? Math.min(520, Math.max(300, scroll.availableWidth * 0.6)) : 340)
                        }
                    }
                }
                ResultTable {
                    visible: !!(page.result && page.result.table)
                    Layout.fillWidth: true
                    Layout.preferredHeight: implicitHeight
                    table: page.result ? page.result.table : null
                }
                Item { Layout.fillHeight: true }
            }
        }
    }
}
