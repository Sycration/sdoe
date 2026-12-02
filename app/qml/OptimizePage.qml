import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe
import "Input.js" as In

// Desirability optimisation with fixed or random environmental and noise
// factors, solution profiles and environment-to-setting adjustment laws.
Item {
    id: page
    property var info: null
    property var env: ({})
    property var fixed: ({})
    property var result: null
    property int selected: 0
    property var profile: null
    property var law: null
    property var sim: null
    property var simSd: ({})
    property var pareto: null
    // Responses with a goal ([{id, name}]), the choices of the Pareto plot.
    property var goalResponses: []
    property int seenRevision: -1
    property int seenEpoch: -1

    readonly property var numericEnv: page.info ? page.info.env.filter(e => !e.categorical && e.role === "Environmental") : []

    function reload() {
        const i = Api.call("optimize.get", {})
        const st = Api.call("project.state", {})
        if (!i || !st) return
        if (st.epoch !== page.seenEpoch) {
            page.seenEpoch = st.epoch
            page.result = null
            page.profile = null
            page.law = null
            page.sim = null
            page.selected = 0
            page.pareto = null
            tabs.currentIndex = 0
            lawFactor.currentIndex = 0
        }
        page.info = i
        page.goalResponses = (Api.call("responses.list", {}) || []).filter(r => r.goal !== "None")
        const e = {}
        for (const x of i.env) e[x.id] = { mode: x.mode, value: x.value, mean: x.mean, sd: x.sd }
        page.env = e
        const f = {}
        for (const x of i.fixed) if (x.value !== "") f[x.id] = x.value
        page.fixed = f
        const sd = {}
        for (const x of i.simulation.factors) if (x.sd !== "") sd[x.id] = x.sd
        page.simSd = sd
        simCoef.checked = i.simulation.coefficients
        simErr.checked = i.simulation.error
        simRuns.text = String(i.simulation.runs)
        criterionBox.currentIndex = i.criterion === "probability" ? 1 : 0
        page.seenRevision = Backend.revision
    }

    function settings() {
        return { env: page.env, fixed: page.fixed, criterion: criterionBox.currentIndex === 1 ? "probability" : "desirability" }
    }

    function optimize() {
        const p = settings()
        p.solutions = 8
        Api.run("optimize.run", p, r => {
            page.result = r
            page.sim = null
            page.selected = 0
            page.showProfile()
            tabs.currentIndex = 0
        })
    }

    function showProfile() {
        if (!page.result || page.result.solutions.length === 0) { page.profile = null; return }
        const vals = page.result.solutions[page.selected].values
        const res = page.result
        Api.fetchLatest("optimize.profile", "optimize.profile", { values: vals, band: profBand.band }, r => {
            if (page.result === res) page.profile = r.ok ? r.result : null
        })
    }

    // Band of the profile: "ci", "pi" or "none" (screenshot tours).
    function setBand(b) {
        profBand.currentIndex = Math.max(0, ["none", "ci", "pi"].indexOf(b))
        showProfile()
    }

    // Sets the simulation controls ({sd, coefficients, error, runs}) and
    // simulates the selected solution (screenshot tours).
    function configureSimulation(o) {
        if (o.sd !== undefined) page.simSd = o.sd
        if (o.coefficients !== undefined) simCoef.checked = o.coefficients
        if (o.error !== undefined) simErr.checked = o.error
        if (o.runs !== undefined) simRuns.text = String(o.runs)
        simulate()
    }

    function simulate() {
        if (!page.result || page.result.solutions.length === 0) return
        const p = { values: page.result.solutions[page.selected].values, sd: page.simSd,
                    coefficients: simCoef.checked, error: simErr.checked, runs: Number(simRuns.text) }
        Api.run("optimize.simulate", p, r => { page.sim = r; tabs.currentIndex = 2 })
    }

    // Computes the Pareto front with the responses chosen for the plot.
    function computePareto() {
        Api.call("optimize.set", settings())
        const gx = page.goalResponses[paretoX.currentIndex], gy = page.goalResponses[paretoY.currentIndex]
        const p = {}
        if (gx) p.x = gx.id
        if (gy) p.y = gy.id
        Api.run("optimize.pareto", p, r => { page.pareto = r; tabs.currentIndex = 3 })
    }

    function computeLaw() {
        const f = page.numericEnv[lawFactor.currentIndex]
        if (!f) return
        Api.call("optimize.set", settings())
        Api.run("optimize.control_law", { factor: f.id }, r => { page.law = r; tabs.currentIndex = 1 })
    }

    // The current (centre) value of a factor as text, "" when unknown.
    function centerOf(id) {
        const f = (Api.call("factors.list", {}) || []).find(q => q.id === id)
        return f && f.center !== undefined ? String(f.center) : ""
    }

    function setEnv(id, key, value) {
        const e = Object.assign({}, page.env)
        e[id] = Object.assign({}, e[id])
        e[id][key] = value
        page.env = e
    }

    onVisibleChanged: if (visible && seenRevision !== Backend.revision) reload()
    Connections {
        target: Backend
        function onChanged() { if (page.visible) page.reload() }
    }
    Component.onCompleted: reload()

    SplitView {
        anchors.fill: parent
        anchors.margins: 8

        ScrollView {
            id: left
            SplitView.preferredWidth: 380
            SplitView.minimumWidth: 300
            contentWidth: availableWidth
            clip: true

            ColumnLayout {
                width: left.availableWidth - 8
                spacing: 6

                Label { text: qsTr("Goals"); font.bold: true }
                Repeater {
                    model: page.info ? page.info.goals : []
                    delegate: Label {
                        required property var modelData
                        Layout.fillWidth: true
                        elide: Text.ElideRight
                        color: modelData.goal === "None" ? Theme.muted : Theme.text
                        text: modelData.name + ": " + modelData.goal
                              + (modelData.goal !== "None" && (modelData.lower !== null || modelData.upper !== null)
                                 ? "  [" + (modelData.lower !== null ? modelData.lower : "…") + (modelData.goal === "Target" && modelData.target !== null ? " → " + modelData.target : "") + " – " + (modelData.upper !== null ? modelData.upper : "…") + "]" : "")
                    }
                }

                Label {
                    visible: page.info && page.info.env.length > 0
                    text: qsTr("Environment and noise")
                    font.bold: true
                    Layout.topMargin: 8
                }
                Repeater {
                    model: page.info ? page.info.env : []
                    delegate: ColumnLayout {
                        id: ecell
                        required property var modelData
                        readonly property var s: page.env[modelData.id] || {}
                        Layout.fillWidth: true
                        spacing: 2
                        RowLayout {
                            Layout.fillWidth: true
                            Label {
                                text: ecell.modelData.name
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                color: ecell.modelData.role === "Noise" ? Theme.noiseAccent : Theme.envAccent
                                font.bold: true
                            }
                            FitComboBox {
                                model: [qsTr("Fixed"), qsTr("Random")]
                                currentIndex: ecell.s.mode === "random" ? 1 : 0
                                onActivated: (i) => page.setEnv(ecell.modelData.id, "mode", i === 1 ? "random" : "fixed")
                            }
                        }
                        FactorValueEditor {
                            visible: ecell.s.mode !== "random"
                            Layout.fillWidth: true
                            factor: ecell.modelData
                            value: ecell.s.value || ""
                            onEdited: (v) => page.setEnv(ecell.modelData.id, "value", v)
                        }
                        RowLayout {
                            visible: ecell.s.mode === "random" && !ecell.modelData.categorical
                            Layout.fillWidth: true
                            Label { text: qsTr("Mean") }
                            ValueField {
                                Layout.fillWidth: true
                                text: ecell.s.mean || ""
                                onApplied: (v) => page.setEnv(ecell.modelData.id, "mean", v)
                            }
                            Label { text: qsTr("SD") }
                            ValueField {
                                Layout.fillWidth: true
                                text: ecell.s.sd || ""
                                onApplied: (v) => page.setEnv(ecell.modelData.id, "sd", v)
                            }
                        }
                    }
                }

                Label {
                    visible: page.info && page.info.fixed.length > 0
                    text: qsTr("Hold factors")
                    font.bold: true
                    Layout.topMargin: 8
                }
                Repeater {
                    model: page.info ? page.info.fixed : []
                    delegate: RowLayout {
                        id: fcell
                        required property var modelData
                        Layout.fillWidth: true
                        CheckBox {
                            id: hold
                            text: fcell.modelData.name
                            checked: page.fixed[fcell.modelData.id] !== undefined
                            Layout.fillWidth: true
                            onToggled: {
                                const f = Object.assign({}, page.fixed)
                                if (checked) f[fcell.modelData.id] = In.holdValue(val.value, page.centerOf(fcell.modelData.id), fcell.modelData.levels)
                                else delete f[fcell.modelData.id]
                                page.fixed = f
                            }
                        }
                        FactorValueEditor {
                            id: val
                            enabled: hold.checked
                            Layout.preferredWidth: 120
                            factor: fcell.modelData
                            value: page.fixed[fcell.modelData.id] || ""
                            onEdited: (v) => {
                                const f = Object.assign({}, page.fixed)
                                f[fcell.modelData.id] = v
                                page.fixed = f
                            }
                        }
                    }
                }

                FitComboBox {
                    id: criterionBox
                    Layout.topMargin: 10
                    Layout.fillWidth: true
                    model: [qsTr("Maximize desirability"), qsTr("Maximize probability of meeting all goals")]
                    ToolTip.visible: hovered
                    ToolTip.delay: 600
                    ToolTip.text: qsTr("The probability uses the prediction uncertainty and, with a variance model, the predicted spread of runs")
                }
                Button {
                    text: qsTr("Optimize")
                    highlighted: true
                    enabled: !Api.busy && page.info !== null
                    onClicked: page.optimize()
                }

                Label {
                    visible: page.numericEnv.length > 0
                    text: qsTr("Adjustment law")
                    font.bold: true
                    Layout.topMargin: 12
                    ToolTip.visible: lawHover.hovered
                    ToolTip.delay: 400
                    ToolTip.text: qsTr("Best settings of the controlled factors as a function of an environmental factor, with fitted formulas")
                    HoverHandler { id: lawHover }
                }
                RowLayout {
                    visible: page.numericEnv.length > 0
                    FitComboBox {
                        id: lawFactor
                        Layout.fillWidth: true
                        model: page.numericEnv.map(e => e.name)
                    }
                    Button {
                        text: qsTr("Compute")
                        enabled: !Api.busy
                        onClicked: page.computeLaw()
                    }
                }
            }
        }

        ColumnLayout {
            SplitView.fillWidth: true
            spacing: 4
            TabBar {
                id: tabs
                Layout.fillWidth: true
                TabButton { text: qsTr("Solutions"); width: implicitWidth }
                TabButton { text: qsTr("Adjustment law"); width: implicitWidth; enabled: page.law !== null }
                TabButton { text: qsTr("Simulation"); width: implicitWidth; enabled: !!(page.result && page.result.solutions.length > 0) }
                TabButton { text: qsTr("Pareto front"); width: implicitWidth; enabled: page.goalResponses.length >= 2 }
            }
            StackLayout {
                Layout.fillWidth: true
                Layout.fillHeight: true
                currentIndex: tabs.currentIndex

                ColumnLayout {
                    spacing: 6
                    Repeater {
                        model: page.result ? page.result.notes : []
                        delegate: Label {
                            required property string modelData
                            Layout.fillWidth: true
                            text: modelData
                            wrapMode: Text.WordWrap
                            color: Theme.muted
                        }
                    }
                    ResultTable {
                        id: sols
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.min(implicitHeight, 240)
                        selectable: true
                        table: page.result ? page.result.table : null
                        onRowClicked: (row) => { page.selected = row; page.showProfile() }
                    }
                    RowLayout {
                        visible: page.profile !== null
                        Label {
                            text: page.profile ? qsTr("Desirability %1").arg(page.profile.desirability.toFixed(4)) : ""
                            font.bold: true
                        }
                        Item { Layout.fillWidth: true }
                        FitComboBox {
                            id: profBand
                            readonly property string band: ["none", "ci", "pi"][currentIndex]
                            model: [qsTr("No band"), qsTr("95% confidence band"), qsTr("95% prediction band")]
                            onActivated: page.showProfile()
                        }
                        Button {
                            text: qsTr("Add as confirmation run")
                            onClicked: {
                                const v = page.result.solutions[page.selected].values
                                if (Api.call("design.add_run", { values: v, type: "confirmation" }) !== undefined)
                                    Api.message(qsTr("Added a planned run on the Runs page."))
                            }
                        }
                    }
                    ResultTable {
                        visible: page.profile !== null
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        table: page.profile ? page.profile.uncertainty : null
                    }
                    ScrollView {
                        id: profScroll
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        contentWidth: availableWidth
                        clip: true
                        GridLayout {
                            width: profScroll.availableWidth
                            columns: page.profile && page.profile.rows.length > 0 ? Math.max(1, page.profile.rows[0].length) : 1
                            rowSpacing: 0
                            columnSpacing: 0
                            Repeater {
                                model: page.profile ? [].concat.apply([], page.profile.rows) : []
                                delegate: PlotView {
                                    required property var modelData
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: 150
                                    compact: true
                                    plot: modelData
                                    onClicked: (x, y) => {
                                        const vals = Object.assign({}, page.result.solutions[page.selected].values)
                                        const fid = modelData.note
                                        const f = (Api.call("factors.list", {}) || []).find(q => q.id === fid)
                                        if (!f) return
                                        vals[fid] = f.categorical ? f.levels[Math.max(0, Math.min(f.levels.length - 1, Math.round(x)))] : String(Number(x.toPrecision(5)))
                                        const res = page.result
                                        const sel = page.selected
                                        Api.fetchLatest("optimize.profile", "optimize.profile", { values: vals, band: profBand.band }, r => {
                                            if (!r.ok || page.result !== res || page.selected !== sel) return
                                            res.solutions[sel].values = vals
                                            page.profile = r.result
                                        })
                                    }
                                }
                            }
                        }
                    }
                }

                ScrollView {
                    id: lawScroll
                    contentWidth: availableWidth
                    clip: true
                    ColumnLayout {
                        width: lawScroll.availableWidth
                        spacing: 6
                        TextArea {
                            Layout.fillWidth: true
                            readOnly: true
                            selectByMouse: true
                            wrapMode: TextEdit.Wrap
                            font.family: "monospace"
                            text: page.law ? page.law.formulas.join("\n") : ""
                        }
                        Flow {
                            Layout.fillWidth: true
                            spacing: 6
                            Repeater {
                                model: page.law ? page.law.plots : []
                                delegate: PlotView {
                                    required property var modelData
                                    width: Math.max(300, (lawScroll.availableWidth - 12) / 2)
                                    height: 260
                                    plot: modelData
                                }
                            }
                        }
                        ResultTable {
                            Layout.fillWidth: true
                            Layout.preferredHeight: implicitHeight
                            table: page.law ? page.law.table : null
                        }
                    }
                }

                ScrollView {
                    id: simScroll
                    contentWidth: availableWidth
                    clip: true
                    ColumnLayout {
                        width: simScroll.availableWidth
                        spacing: 6
                        Label {
                            text: qsTr("Solution %1").arg(page.selected + 1)
                            font.bold: true
                        }
                        Flow {
                            Layout.fillWidth: true
                            spacing: 12
                            Repeater {
                                model: page.info ? page.info.simulation.factors : []
                                delegate: RowLayout {
                                    id: sdcell
                                    required property var modelData
                                    Label { text: qsTr("SD of %1").arg(sdcell.modelData.name) + (sdcell.modelData.units ? " [" + sdcell.modelData.units + "]" : "") }
                                    ValueField {
                                        Layout.preferredWidth: 70
                                        allowEmpty: true
                                        text: page.simSd[sdcell.modelData.id] || ""
                                        onApplied: (v) => {
                                            const sd = Object.assign({}, page.simSd)
                                            if (v === "") delete sd[sdcell.modelData.id]
                                            else sd[sdcell.modelData.id] = v
                                            page.simSd = sd
                                        }
                                    }
                                }
                            }
                        }
                        Flow {
                            Layout.fillWidth: true
                            spacing: 12
                            CheckBox { id: simCoef; text: qsTr("Coefficient uncertainty"); checked: true }
                            CheckBox { id: simErr; text: qsTr("Run-to-run variation"); checked: true }
                            RowLayout {
                                Label { text: qsTr("Runs") }
                                ValueField { id: simRuns; Layout.preferredWidth: 70; text: "10000" }
                            }
                            Button {
                                text: qsTr("Simulate")
                                highlighted: true
                                enabled: !Api.busy
                                onClicked: page.simulate()
                            }
                        }
                        Repeater {
                            model: page.sim ? page.sim.notes : []
                            delegate: Label {
                                required property string modelData
                                Layout.fillWidth: true
                                text: modelData
                                wrapMode: Text.WordWrap
                                color: Theme.muted
                            }
                        }
                        ResultTable {
                            visible: page.sim !== null
                            Layout.fillWidth: true
                            Layout.preferredHeight: implicitHeight
                            table: page.sim ? page.sim.table : null
                        }
                        Flow {
                            Layout.fillWidth: true
                            spacing: 6
                            Repeater {
                                model: page.sim ? page.sim.plots : []
                                delegate: PlotView {
                                    required property var modelData
                                    width: Math.max(260, (simScroll.availableWidth - 12) / 2)
                                    height: 220
                                    compact: true
                                    plot: modelData
                                }
                            }
                        }
                    }
                }

                ColumnLayout {
                    spacing: 6
                    RowLayout {
                        Layout.fillWidth: true
                        FitComboBox {
                            id: paretoX
                            model: page.goalResponses.map(r => r.name)
                            currentIndex: 0
                            onActivated: if (page.pareto) page.computePareto()
                        }
                        FitComboBox {
                            id: paretoY
                            model: page.goalResponses.map(r => r.name)
                            currentIndex: page.goalResponses.length > 1 ? 1 : 0
                            onActivated: if (page.pareto) page.computePareto()
                        }
                        Item { Layout.fillWidth: true }
                        Button {
                            text: qsTr("Compute")
                            highlighted: true
                            enabled: !Api.busy && page.goalResponses.length >= 2
                            onClicked: page.computePareto()
                        }
                    }
                    Repeater {
                        model: page.pareto ? page.pareto.notes : []
                        delegate: Label {
                            required property string modelData
                            Layout.fillWidth: true
                            text: modelData
                            wrapMode: Text.WordWrap
                            color: Theme.muted
                        }
                    }
                    PlotView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        Layout.minimumHeight: 200
                        plot: page.pareto ? page.pareto.plot : null
                    }
                    ResultTable {
                        Layout.fillWidth: true
                        Layout.preferredHeight: Math.min(implicitHeight, 260)
                        table: page.pareto ? page.pareto.table : null
                    }
                }
            }
        }
    }
}
