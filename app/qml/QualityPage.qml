import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Quality tools on the run data: capability, control charts, gauge R&R,
// bias and linearity, life data, tolerance intervals and equivalence tests.
Item {
    id: page
    // [{id, name}] of the analyses.
    property var kinds: []
    property var specs: []
    property var result: null
    property string error: ""
    property int seenRevision: -1
    // Option values kept per analysis while the page lives.
    property var saved: ({})
    readonly property string kind: kinds.length ? kinds[kindBox.currentIndex].id : ""

    function loadSpecs() {
        if (!kind) return
        const s = Api.call("quality.options", { kind: kind })
        if (!s) return
        // New specs (another analysis, or other columns) reset the form;
        // values of the same analysis stay where the keys and choices allow.
        if (JSON.stringify(s) !== JSON.stringify(page.specs)) {
            const keep = page.saved[kind] || {}
            const v = {}
            for (const o of s) {
                const old = keep[o.key]
                const ok = old !== undefined && (o.kind !== "choice" || o.choices.some(c => c[0] === String(old)))
                v[o.key] = ok ? old : o.default
            }
            form.values = v
            page.specs = s
        }
    }

    function refresh() {
        if (!visible || !kind) return
        page.seenRevision = Backend.revision
        loadSpecs()
        const o = form.collect()
        const sv = Object.assign({}, page.saved)
        sv[kind] = o
        page.saved = sv
        Api.fetchLatest("quality", "quality.run", { kind: kind, options: o, where: where.text, excluded: excluded.checked }, r => {
            page.result = r.ok ? r.result : null
            page.error = r.ok ? "" : r.error
        })
    }

    // Sets the analysis and options (column options by column name) and
    // refreshes (the screenshot tour).
    function configure(o) {
        if (o.kind !== undefined) kindBox.currentIndex = Math.max(0, kinds.findIndex(k => k.id === o.kind))
        loadSpecs()
        const v = Object.assign({}, form.values)
        for (const key in (o.options || {})) {
            let val = o.options[key]
            const spec = page.specs.find(s => s.key === key)
            if (spec && spec.kind === "choice") {
                const c = spec.choices.find(c => c[0] === String(val) || c[1] === String(val) || c[1].startsWith(String(val) + " ["))
                if (c) val = c[0]
            }
            v[key] = val
        }
        form.values = v
        if (o.where !== undefined) where.text = o.where
        refresh()
    }

    Component.onCompleted: {
        const k = Api.call("quality.kinds", {})
        if (k) page.kinds = k
    }
    onVisibleChanged: if (visible && seenRevision !== Backend.revision) refresh()
    Connections {
        target: Backend
        function onChanged() { if (page.visible) page.refresh() }
    }
    Timer {
        id: debounce
        interval: 350
        onTriggered: page.refresh()
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 6

        RowLayout {
            Layout.fillWidth: true
            FitComboBox {
                id: kindBox
                model: page.kinds.map(k => k.name)
                onActivated: page.refresh()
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

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 10

            ScrollView {
                id: formScroll
                Layout.preferredWidth: Math.min(380, Math.max(280, page.width * 0.3))
                Layout.fillHeight: true
                contentWidth: availableWidth
                clip: true
                OptionsForm {
                    id: form
                    width: formScroll.availableWidth - 4
                    labelWidth: Math.min(170, width * 0.48)
                    specs: page.specs
                    onEdited: debounce.restart()
                }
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
                    Label {
                        Layout.fillWidth: true
                        visible: page.error.length > 0
                        text: page.error
                        color: Theme.error
                        wrapMode: Text.WordWrap
                    }
                    Repeater {
                        model: page.result && page.error.length === 0 ? page.result.notes : []
                        delegate: Label {
                            required property string modelData
                            Layout.fillWidth: true
                            text: modelData
                            wrapMode: Text.WordWrap
                        }
                    }
                    GridLayout {
                        id: grid
                        Layout.fillWidth: true
                        readonly property int n: page.result && page.error.length === 0 ? page.result.plots.length : 0
                        visible: n > 0
                        columns: n > 1 && scroll.availableWidth > 760 ? 2 : 1
                        rowSpacing: 4
                        columnSpacing: 4
                        Repeater {
                            model: page.result && page.error.length === 0 ? page.result.plots : []
                            delegate: PlotView {
                                required property var modelData
                                plot: modelData
                                Layout.fillWidth: true
                                Layout.preferredWidth: 100
                                Layout.preferredHeight: grid.columns > 1 ? 280 : 320
                            }
                        }
                    }
                    Repeater {
                        model: page.result && page.error.length === 0 ? page.result.tables : []
                        delegate: ColumnLayout {
                            required property var modelData
                            Layout.fillWidth: true
                            spacing: 2
                            Label {
                                text: modelData.title
                                font.bold: true
                            }
                            ResultTable {
                                Layout.fillWidth: true
                                Layout.preferredHeight: implicitHeight
                                table: modelData.table
                            }
                        }
                    }
                    Item { Layout.fillHeight: true }
                }
            }
        }
    }
}
