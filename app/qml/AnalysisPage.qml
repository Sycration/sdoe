import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Model building and analysis for one response.
Item {
    id: page
    // Asks for a design preview of `method` with `options` on the Design page.
    signal designRequested(string method, var options)
    property var responses: []
    property var factors: []
    property string rid: ""
    property var model: null
    property var fit: null
    property string fitError: ""
    property var current: ({})
    property var selectionLog: []
    property var autoTable: null
    property int seenRevision: -1
    property int seenEpoch: -1
    property bool envInteractions: false
    // Terms offered to model selection: "current" (the model's own terms) or a preset.
    property string selectionPool: "current"
    // All responses together (MultiResponseView) instead of one.
    property bool multi: false

    readonly property var modelFactors: page.model ? page.factors.filter(f => (page.model.special_factors || page.model.factors).indexOf(f.id) >= 0) : []
    // "linear", "nonlinear" or "gp".
    readonly property string kind: page.model && page.model.kind ? page.model.kind : "linear"
    // Estimate a nugget in a new Gaussian-process model.
    property bool gpNugget: page.model && page.model.gp ? page.model.gp.nugget : false
    readonly property var numericModelFactors: modelFactors.filter(f => !f.categorical)

    function reload() {
        const r = Api.call("responses.list", {})
        const f = Api.call("factors.list", {})
        const st = Api.call("project.state", {})
        if (!r || !f || !st) return
        const newProject = st.epoch !== page.seenEpoch
        page.seenEpoch = st.epoch
        if (newProject) {
            page.rid = ""
            page.current = {}
            page.selectionLog = []
            page.autoTable = null
            page.fit = null
            page.model = null
            page.fitError = ""
            page.envInteractions = false
            clearResults()
        }
        page.responses = r
        page.factors = f
        const cur = Object.assign({}, page.current)
        for (const x of f) if (cur[x.id] === undefined) cur[x.id] = x.center
        for (const id of Object.keys(cur)) if (!f.some(x => x.id === id)) delete cur[id]
        page.current = cur
        if (!r.find(x => x.id === page.rid)) page.rid = r.length ? r[0].id : ""
        refreshModel()
        page.seenRevision = Backend.revision
    }

    // Increases whenever shown results become invalid; replies of older
    // background requests are dropped.
    property int gen: 0

    function clearResults() {
        page.gen += 1
        equation.text = ""
        pa.plot = null; rn.plot = null; rf.plot = null; ro.plot = null; ck.plot = null; bc.plot = null
        pareto.plot = null; halfn.plot = null
        profiler.model = []
        profiler.prediction = null
        surfacePlot.plot = null
        interPlot.plot = null
        dataPlot.plot = null
        robust.result = null
        robust.error = ""
    }

    function refreshModel() {
        if (!page.rid) {
            page.model = null
            page.fit = null
            page.fitError = ""
            clearResults()
            syncControls()
            return
        }
        page.model = Api.call("model.get", { response: page.rid })
        fixSelectors()
        syncControls()
        const g = ++page.gen
        Api.fetchLatest("analysis.fit", "analysis.fit", { response: page.rid }, res => {
            if (g !== page.gen) return
            page.fit = res.ok ? res.result : null
            page.fitError = res.ok ? "" : res.error
            if (page.fit && page.kind !== "linear" && !formula.activeFocus) formula.text = page.fit.formula
            if (!res.ok) clearResults()
            refreshEquation()
            refreshPlots()
        })
    }

    function syncControls() {
        const ri = page.responses.findIndex(x => x.id === page.rid)
        if (ri >= 0) respBox.currentIndex = ri
        if (page.model) {
            if (!formula.activeFocus) formula.text = page.kind === "nonlinear" ? page.model.nonlinear.formula : page.kind === "gp" ? (page.fit ? page.fit.formula : "") : page.model.formula
            const ti = page.model.transforms.indexOf(page.model.transform)
            if (ti >= 0) transform.currentIndex = ti
            distribution.currentIndex = Math.max(0, page.model.distributions.indexOf(page.model.distribution))
            link.currentIndex = Math.max(0, page.model.links.indexOf(page.model.link))
            trials.currentIndex = 1 + page.model.trial_choices.findIndex(c => c[0] === page.model.trials)
        } else if (!formula.activeFocus) {
            formula.text = ""
        }
    }

    function refreshEquation() {
        if (!page.fit || !page.model || syntax.currentIndex < 0) { equation.text = ""; return }
        const g = page.gen
        const params = { response: page.rid, units: units.currentIndex === 0 ? "actual" : "coded", syntax: page.model.syntaxes[syntax.currentIndex][0] }
        Api.fetchLatest("analysis.equation", "analysis.equation", params, r => {
            if (g === page.gen) equation.text = r.ok ? r.result.text : r.error
        })
    }

    // Requests a plot in the background; `assign(plot)` receives it (or an
    // empty plot with the error as its note) unless the results became invalid.
    function plot(key, kind, extra, assign) {
        const g = page.gen
        const params = Object.assign({ response: page.rid, kind: kind, values: page.current }, extra || {})
        Api.fetchLatest("plot:" + key, "analysis.plot", params, r => {
            if (g !== page.gen) return
            assign(r.ok ? r.result : { title: "", note: r.error, x: { min: 0, max: 1, ticks: [] }, y: { min: 0, max: 1, ticks: [] }, series: [], kind: "xy" })
        })
    }

    function closeDialogs() { compareDialog.close(); nonlinearDialog.close() }
    // Opens the nonlinear model dialog (the screenshot tour).
    function openNonlinear() { nonlinearDialog.show(page.rid, page.model) }

    // Opens the model comparison (screenshot tours).
    function openCompare() { compareDialog.show(page.rid, page.envInteractions) }

    // Model averaging in the profiler (screenshot tours).
    function setAverage(on) {
        profAverage.checked = on
        refreshPlots()
    }

    // Band of the profiler: "ci", "pi" or "none" (screenshot tours).
    function setBand(b) {
        profBand.currentIndex = Math.max(0, ["ci", "pi", "none"].indexOf(b))
        refreshPlots()
    }

    function refreshPlots() {
        if (!page.rid) return
        const t = tabs.currentIndex
        if (t === 0) {
            if (!page.fit) return
            plot("pa", "pred_actual", null, p => pa.plot = p)
            plot("rn", "resid_normal", null, p => rn.plot = p)
            plot("rf", "resid_fitted", null, p => rf.plot = p)
            plot("ro", "resid_order", null, p => ro.plot = p)
            plot("ck", "cooks", null, p => ck.plot = p)
            plot("bc", "boxcox", null, p => bc.plot = p)
        } else if (t === 1) {
            if (!page.fit) return
            plot("pareto", "pareto", null, p => pareto.plot = p)
            plot("halfn", "halfnormal", null, p => halfn.plot = p)
        } else if (t === 2) {
            if (!page.fit) return
            const g = page.gen
            Api.fetchLatest("plot:profiler", "analysis.plot", { response: page.rid, kind: "profiler", values: page.current, band: profBand.band, average: profAverage.checked }, r => {
                if (g !== page.gen) return
                profiler.model = r.ok ? r.result.plots : []
                profiler.prediction = r.ok ? r.result.prediction : null
            })
        } else if (t === 3) {
            if (!page.fit || cx.currentIndex < 0 || cy.currentIndex < 0) return
            const a = page.numericModelFactors[cx.currentIndex], b = page.numericModelFactors[cy.currentIndex]
            if (!a || !b || a.id === b.id) { surfacePlot.plot = null; return }
            plot("surface", surface3d.checked ? "surface" : "contour", { x: a.id, y: b.id, azimuth: surfacePlot.azimuth, elevation: surfacePlot.elevation }, p => surfacePlot.plot = p)
        } else if (t === 4) {
            if (!page.fit || ix.currentIndex < 0 || iy.currentIndex < 0) return
            const a = page.modelFactors[ix.currentIndex], b = page.modelFactors[iy.currentIndex]
            if (!a || !b || a.id === b.id) { interPlot.plot = null; return }
            plot("interaction", "interaction", { x: a.id, y: b.id }, p => interPlot.plot = p)
        } else if (t === 5) {
            if (dx.currentIndex < 0 || !page.factors[dx.currentIndex]) return
            plot("data", "data", { x: page.factors[dx.currentIndex].id }, p => dataPlot.plot = p)
        } else if (t === 6) {
            const g = page.gen
            Api.fetchLatest("robustness", "analysis.robustness", { response: page.rid, sn: ["nominal", "larger", "smaller"][snType.currentIndex] }, r => {
                if (g !== page.gen) return
                robust.result = r.ok ? r.result : null
                robust.error = r.ok ? "" : r.error
            })
        }
    }

    function setFormula(text) {
        if (page.kind === "nonlinear") {
            Api.call("model.nonlinear", { response: page.rid, formula: text })
            return
        }
        if (Api.call("model.set", { response: page.rid, formula: text, hierarchy: hierarchy.checked }) !== undefined) {
            page.selectionLog = []
            // The field keeps the focus after Enter: it shows the canonical formula.
            if (page.model) formula.text = page.model.formula
        }
    }

    function setCurrent(fid, text) {
        const c = Object.assign({}, page.current)
        c[fid] = text
        page.current = c
        refreshPlots()
    }

    // Sets the two factor selectors of a pair to valid, distinct indices.
    function fixPair(a, b, n) {
        if (a.currentIndex < 0 || a.currentIndex >= n) a.currentIndex = 0
        if (b.currentIndex < 0 || b.currentIndex >= n || b.currentIndex === a.currentIndex) b.currentIndex = n > 1 ? (a.currentIndex === 0 ? 1 : 0) : 0
    }
    function fixSelectors() {
        fixPair(cx, cy, page.numericModelFactors.length)
        fixPair(ix, iy, page.modelFactors.length)
        if (dx.currentIndex < 0) dx.currentIndex = 0
    }

    function showTab(i) { tabs.currentIndex = i }
    // Shows the analysis of all responses at tab `i` (the screenshot tour).
    function showMulti(i) { page.multi = true; multiView.showTab(i) }
    // Selects the response named `name` (the screenshot tour).
    function selectResponse(name) {
        const i = page.responses.findIndex(r => r.name === name)
        if (i < 0) return
        page.multi = false
        respBox.currentIndex = i
        respBox.activated(i)
    }
    function showSurface3d() { tabs.currentIndex = 3; surface3d.checked = true; refreshPlots() }

    onVisibleChanged: if (visible && seenRevision !== Backend.revision) reload()
    Connections {
        target: Backend
        function onChanged() { if (page.visible) page.reload() }
    }
    Component.onCompleted: reload()

    MultiResponseView {
        id: multiView
        anchors.fill: parent
        visible: page.multi
        responses: page.responses
        onResponseChosen: (i) => {
            page.multi = false
            respBox.currentIndex = i
            respBox.activated(i)
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 6
        visible: !page.multi

        RowLayout {
            Layout.fillWidth: true
            FitComboBox {
                id: respBox
                Layout.preferredWidth: 160
                model: page.responses.map(r => r.name).concat(page.responses.length >= 2 ? [qsTr("All responses")] : [])
                currentIndex: Math.max(0, page.responses.findIndex(r => r.id === page.rid))
                onActivated: (i) => {
                    if (i >= page.responses.length) {
                        page.multi = true
                        currentIndex = Math.max(0, page.responses.findIndex(r => r.id === page.rid))
                        return
                    }
                    page.rid = page.responses[i].id; page.selectionLog = []; page.autoTable = null; page.refreshModel()
                }
            }
            TextField {
                id: formula
                Layout.fillWidth: true
                readOnly: page.kind === "gp"
                font.family: "monospace"
                placeholderText: qsTr("Model formula, e.g. A + B + A*B + A^2")
                onAccepted: page.setFormula(text)
                ToolTip.visible: hovered && !activeFocus
                ToolTip.delay: 800
                ToolTip.text: qsTr("Terms joined by +. Products with *, powers with ^, (A+B+C)^2 for all interactions up to order 2, - to remove a term.")
            }
            Button { text: qsTr("Apply"); enabled: page.rid !== ""; onClicked: page.setFormula(formula.text) }
            Button {
                text: qsTr("Model")
                enabled: page.rid !== ""
                onClicked: modelMenu.popup()
                FitMenu {
                    id: modelMenu
                    MenuItem { text: qsTr("Linear"); onTriggered: Api.call("model.preset", { response: page.rid, preset: "linear", env_interactions: page.envInteractions }) }
                    MenuItem { text: qsTr("Two-factor interactions"); onTriggered: Api.call("model.preset", { response: page.rid, preset: "2fi", env_interactions: page.envInteractions }) }
                    MenuItem { text: qsTr("Quadratic"); onTriggered: Api.call("model.preset", { response: page.rid, preset: "quadratic", env_interactions: page.envInteractions }) }
                    MenuItem { text: qsTr("Cubic"); onTriggered: Api.call("model.preset", { response: page.rid, preset: "cubic", env_interactions: page.envInteractions }) }
                    MenuItem { text: qsTr("Nonlinear model…"); onTriggered: nonlinearDialog.show(page.rid, page.model) }
                    FitMenu {
                        title: qsTr("Gaussian process")
                        MenuItem { text: qsTr("Gaussian correlation"); onTriggered: Api.call("model.gp", { response: page.rid, kernel: "gauss", nugget: page.gpNugget }) }
                        MenuItem { text: qsTr("Matérn 5/2 correlation"); onTriggered: Api.call("model.gp", { response: page.rid, kernel: "matern52", nugget: page.gpNugget }) }
                        MenuItem {
                            text: qsTr("Estimate a nugget (noise)")
                            checkable: true
                            checked: page.gpNugget
                            onToggled: {
                                page.gpNugget = checked
                                if (page.kind === "gp") Api.call("model.gp", { response: page.rid, kernel: page.model.gp.kernel, nugget: checked })
                            }
                        }
                    }
                    MenuItem {
                        text: qsTr("Include environment × factor interactions")
                        checkable: true
                        checked: page.envInteractions
                        onToggled: page.envInteractions = checked
                    }
                    MenuSeparator {}
                    FitMenu {
                        title: qsTr("Selection terms")
                        Repeater {
                            model: [["current", qsTr("Current model")], ["linear", qsTr("Linear")], ["2fi", qsTr("Two-factor interactions")], ["quadratic", qsTr("Quadratic")]]
                            delegate: MenuItem {
                                required property var modelData
                                text: modelData[1]
                                checkable: true
                                autoExclusive: true
                                checked: page.selectionPool === modelData[0]
                                onTriggered: page.selectionPool = modelData[0]
                            }
                        }
                    }
                    MenuItem {
                        text: qsTr("Stepwise selection (AICc)")
                        onTriggered: Api.run("model.select", { response: page.rid, method: "aicc", pool: page.selectionPool, env_interactions: page.envInteractions }, r => { page.selectionLog = r.steps })
                    }
                    MenuItem {
                        text: qsTr("Backward elimination (p > 0.10)")
                        onTriggered: Api.run("model.select", { response: page.rid, method: "backward", alpha: 0.10, pool: page.selectionPool, env_interactions: page.envInteractions }, r => { page.selectionLog = r.steps })
                    }
                    MenuItem {
                        text: qsTr("Find best model and transform")
                        onTriggered: Api.run("model.auto", { response: page.rid, env_interactions: page.envInteractions }, r => { page.autoTable = r.table })
                    }
                    MenuItem {
                        text: qsTr("Compare models…")
                        onTriggered: compareDialog.show(page.rid, page.envInteractions)
                    }
                }
            }
            CheckBox {
                id: hierarchy
                visible: page.kind === "linear"
                text: qsTr("Hierarchical")
                checked: true
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Adds lower-order terms implied by the formula (A*B adds A and B)")
            }
        }

        // Distribution and transform of the response.
        RowLayout {
            Layout.fillWidth: true
            visible: page.kind === "linear"
            FitComboBox {
                id: distribution
                Layout.preferredWidth: 150
                model: page.model ? page.model.distributions : []
                currentIndex: page.model ? Math.max(0, page.model.distributions.indexOf(page.model.distribution)) : 0
                onActivated: Api.call("model.set", { response: page.rid, distribution: currentText })
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Distribution of the response")
            }
            FitComboBox {
                id: link
                visible: !!page.model && page.model.links.length > 1
                Layout.preferredWidth: 170
                model: page.model ? page.model.links : []
                currentIndex: page.model ? Math.max(0, page.model.links.indexOf(page.model.link)) : 0
                onActivated: Api.call("model.set", { response: page.rid, link: currentText })
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Link function")
            }
            FitComboBox {
                id: trials
                visible: !!page.model && page.model.distribution === "Binomial"
                Layout.preferredWidth: 170
                model: page.model ? [qsTr("1 trial per run")].concat(page.model.trial_choices.map(c => c[1])) : []
                currentIndex: page.model ? 1 + page.model.trial_choices.findIndex(c => c[0] === page.model.trials) : 0
                onActivated: Api.call("model.set", { response: page.rid, trials: currentIndex === 0 ? "" : page.model.trial_choices[currentIndex - 1][0] })
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Response that holds the number of trials of each run; the response counts the successes")
            }
            CheckBox {
                visible: !!page.model && (page.model.distribution === "Binomial" || page.model.distribution === "Poisson")
                text: qsTr("Estimated dispersion")
                checked: !!page.model && page.model.quasi
                onToggled: if (Api.call("model.set", { response: page.rid, quasi: checked }) === undefined) checked = !checked
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Quasi-likelihood: the dispersion is estimated from the data, for counts or proportions with more variation than the distribution allows")
            }
            CheckBox {
                visible: !!page.model && ((page.model.distribution === "Binomial" && page.model.link === "Logit") || page.model.distribution === "Poisson")
                text: qsTr("Firth")
                checked: !!page.model && page.model.firth
                onToggled: if (Api.call("model.set", { response: page.rid, firth: checked }) === undefined) checked = !checked
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Firth's bias-reducing correction; gives finite estimates under separation")
            }
            CheckBox {
                visible: !!page.model && page.model.has_blocks
                text: qsTr("Random blocks")
                checked: !!page.model && page.model.random_blocks
                onToggled: if (Api.call("model.set", { response: page.rid, random_blocks: checked }) === undefined) checked = !checked
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Treats the blocks as a random sample of blocks: a variance component (REML) instead of a fixed effect per block")
            }
            FitComboBox {
                id: transform
                visible: !page.model || page.model.distribution === "Normal"
                Layout.preferredWidth: 130
                model: page.model ? page.model.transforms : []
                currentIndex: page.model ? Math.max(0, page.model.transforms.indexOf(page.model.transform)) : 0
                displayText: page.model && page.model.transforms.indexOf(page.model.transform) < 0 ? page.model.transform : currentText
                onActivated: Api.call("model.set", { response: page.rid, transform: currentText })
                ToolTip.visible: hovered
                ToolTip.delay: 600
                ToolTip.text: qsTr("Response transform")
            }
            Label {
                visible: dispersionField.visible
                text: qsTr("log σ² =")
            }
            TextField {
                id: dispersionField
                visible: !page.model || page.model.distribution === "Normal"
                Layout.fillWidth: true
                Layout.minimumWidth: 120
                placeholderText: qsTr("Variance model (log σ²)")
                text: page.model ? page.model.dispersion : ""
                onAccepted: {
                    if (Api.call("model.set", { response: page.rid, dispersion: text, hierarchy: hierarchy.checked }) !== undefined && page.model)
                        text = page.model.dispersion
                }
                ToolTip.visible: hovered
                ToolTip.delay: 800
                ToolTip.text: qsTr("Terms for the log of the run-to-run variance, e.g. A + B; empty for a constant variance. Press Enter to apply.")
            }
        }

        SplitView {
            Layout.fillWidth: true
            Layout.fillHeight: true

            ScrollView {
                id: left
                SplitView.preferredWidth: page.width * 0.44
                SplitView.minimumWidth: 320
                contentWidth: availableWidth
                clip: true

                ColumnLayout {
                    width: left.availableWidth - 8
                    spacing: 6

                    Label {
                        Layout.fillWidth: true
                        visible: page.fitError.length > 0
                        text: page.responses.length === 0 ? qsTr("Add a response on the Setup page.") : page.fitError
                        color: page.responses.length === 0 ? Theme.muted : Theme.error
                        wrapMode: Text.WordWrap
                    }
                    Repeater {
                        model: page.fit ? page.fit.warnings : []
                        delegate: Label {
                            required property string modelData
                            Layout.fillWidth: true
                            text: "⚠ " + modelData
                            color: Theme.warn
                            wrapMode: Text.WordWrap
                        }
                    }
                    RowLayout {
                        Layout.fillWidth: true
                        visible: !!(page.fit && page.fit.suggestion)
                        Label {
                            Layout.fillWidth: true
                            text: page.fit && page.fit.suggestion ? page.fit.suggestion.text : ""
                            wrapMode: Text.WordWrap
                        }
                        Button {
                            text: qsTr("Preview fold-over")
                            onClicked: page.designRequested(page.fit.suggestion.method, page.fit.suggestion.options)
                        }
                    }
                    // Cells as wide as the widest one, as many per row as
                    // the pane holds.
                    Flow {
                        id: statsFlow
                        visible: page.fit !== null
                        Layout.fillWidth: true
                        spacing: 2
                        property real cellWidth: 0
                        function measure() {
                            let w = 0
                            for (let i = 0; i < statsRepeater.count; i++) {
                                const it = statsRepeater.itemAt(i)
                                if (it) w = Math.max(w, it.implicitWidth)
                            }
                            cellWidth = w + 12
                        }
                        Repeater {
                            id: statsRepeater
                            model: page.fit ? page.fit.stats : []
                            onItemAdded: statsFlow.measure()
                            onItemRemoved: statsFlow.measure()
                            delegate: RowLayout {
                                required property var modelData
                                width: statsFlow.cellWidth
                                spacing: 6
                                onImplicitWidthChanged: statsFlow.measure()
                                Label { text: modelData[0]; color: Theme.muted }
                                Label { text: modelData[1]; font.bold: true; Layout.fillWidth: true }
                            }
                        }
                    }
                    Repeater {
                        model: page.fit ? page.fit.canonical : []
                        delegate: Label {
                            required property string modelData
                            Layout.fillWidth: true
                            text: modelData
                            wrapMode: Text.WordWrap
                        }
                    }
                    Label { visible: page.fit !== null; text: page.kind === "linear" ? qsTr("Coefficients (coded units)") : qsTr("Parameters"); font.bold: true; Layout.topMargin: 6 }
                    ResultTable {
                        visible: page.fit !== null
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        table: page.fit ? page.fit.coefficients : null
                        rowActionText: page.kind === "linear" ? qsTr("Remove term") : ""
                        onRowAction: (row, tag) => Api.call("model.remove_term", { response: page.rid, term: tag })
                    }
                    Label {
                        visible: page.fit !== null && page.kind === "linear"
                        text: !page.fit ? qsTr("Analysis of variance") : page.fit.anova.columns[1] === "Deviance" ? qsTr("Analysis of deviance") : page.fit.anova.columns[1] === "Num df" ? qsTr("F tests") : page.fit.anova.columns[2] === "Chi-square" ? qsTr("Wald tests of the mean") : qsTr("Analysis of variance")
                        font.bold: true
                        Layout.topMargin: 6
                    }
                    ResultTable {
                        visible: page.fit !== null && page.kind === "linear"
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        table: page.fit ? page.fit.anova : null
                        rowActionText: qsTr("Remove term")
                        onRowAction: (row, tag) => Api.call("model.remove_term", { response: page.rid, term: tag })
                    }
                    Label {
                        visible: !!(page.fit && page.fit.dispersion)
                        text: qsTr("Variance model: log σ² = %1").arg(page.fit && page.fit.dispersion ? (page.fit.dispersion.formula || "1") : "")
                        font.bold: true
                        Layout.topMargin: 6
                        Layout.fillWidth: true
                        wrapMode: Text.WordWrap
                    }
                    ResultTable {
                        visible: !!(page.fit && page.fit.dispersion)
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        table: page.fit && page.fit.dispersion ? page.fit.dispersion.coefficients : null
                    }
                    ResultTable {
                        visible: !!(page.fit && page.fit.dispersion)
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        table: page.fit && page.fit.dispersion ? page.fit.dispersion.tests : null
                    }
                    RowLayout {
                        visible: page.fit !== null
                        Layout.topMargin: 6
                        Label { text: qsTr("Equation"); font.bold: true }
                        Item { Layout.fillWidth: true }
                        FitComboBox {
                            id: units
                            model: [qsTr("Actual units"), qsTr("Coded units")]
                            onActivated: page.refreshEquation()
                        }
                        FitComboBox {
                            id: syntax
                            model: page.model ? page.model.syntaxes.map(s => s[1]) : []
                            onActivated: page.refreshEquation()
                        }
                        Button {
                            text: qsTr("Copy")
                            onClicked: { equation.selectAll(); equation.copy(); equation.deselect() }
                        }
                    }
                    TextArea {
                        id: equation
                        visible: page.fit !== null
                        Layout.fillWidth: true
                        readOnly: true
                        selectByMouse: true
                        wrapMode: TextEdit.Wrap
                        font.family: "monospace"
                    }
                    Label { visible: page.autoTable !== null; text: qsTr("Model search"); font.bold: true; Layout.topMargin: 6 }
                    ResultTable {
                        visible: page.autoTable !== null
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        table: page.autoTable
                    }
                    Label {
                        visible: page.selectionLog.length > 0
                        Layout.fillWidth: true
                        text: page.selectionLog.join("\n")
                        color: Theme.muted
                        font.family: "monospace"
                        wrapMode: Text.WordWrap
                    }
                }
            }

            ColumnLayout {
                id: plotPane
                SplitView.fillWidth: true
                spacing: 4
                clip: true
                TabBar {
                    id: tabs
                    // Tabs as wide as their text, or an equal share of a pane
                    // narrower than that (the text is then elided). The share
                    // and the bar's width come from the pane, not from the
                    // tabs, so they do not depend on each other.
                    readonly property real share: plotPane.width / Math.max(1, count)
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.preferredWidth: 0
                    onCurrentIndexChanged: page.refreshPlots()
                    TabButton { text: qsTr("Diagnostics"); width: Math.min(implicitWidth, tabs.share) }
                    TabButton { text: qsTr("Effects"); width: Math.min(implicitWidth, tabs.share) }
                    TabButton { text: qsTr("Profiler"); width: Math.min(implicitWidth, tabs.share) }
                    TabButton { text: qsTr("Surface"); width: Math.min(implicitWidth, tabs.share) }
                    TabButton { text: qsTr("Interaction"); width: Math.min(implicitWidth, tabs.share) }
                    TabButton { text: qsTr("Data"); width: Math.min(implicitWidth, tabs.share) }
                    TabButton { text: qsTr("Robustness"); width: Math.min(implicitWidth, tabs.share) }
                }
                StackLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    currentIndex: tabs.currentIndex

                    GridLayout {
                        columns: width > 900 ? 3 : 2
                        PlotView { id: pa; Layout.fillWidth: true; Layout.fillHeight: true; compact: true }
                        PlotView { id: rn; Layout.fillWidth: true; Layout.fillHeight: true; compact: true }
                        PlotView { id: rf; Layout.fillWidth: true; Layout.fillHeight: true; compact: true }
                        PlotView { id: ro; Layout.fillWidth: true; Layout.fillHeight: true; compact: true }
                        PlotView { id: ck; Layout.fillWidth: true; Layout.fillHeight: true; compact: true }
                        PlotView { id: bc; Layout.fillWidth: true; Layout.fillHeight: true; compact: true }
                    }

                    GridLayout {
                        columns: width > 700 ? 2 : 1
                        PlotView { id: pareto; Layout.fillWidth: true; Layout.fillHeight: true }
                        PlotView { id: halfn; Layout.fillWidth: true; Layout.fillHeight: true }
                    }

                    ColumnLayout {
                        spacing: 4
                        Flow {
                            Layout.fillWidth: true
                            spacing: 8
                            Label {
                                text: profiler.prediction ? qsTr("Prediction %1").arg(profiler.prediction.y) : ""
                                font.bold: true
                                font.pointSize: Qt.application.font.pointSize * 1.2
                            }
                            Label {
                                height: parent.children[0].height
                                verticalAlignment: Text.AlignVCenter
                                text: !profiler.prediction ? "" : profiler.prediction.pi[0] === ""
                                    ? qsTr("95% CI %1 to %2").arg(profiler.prediction.ci[0]).arg(profiler.prediction.ci[1])
                                    : qsTr("95% CI %1 to %2   95% PI %3 to %4").arg(profiler.prediction.ci[0]).arg(profiler.prediction.ci[1]).arg(profiler.prediction.pi[0]).arg(profiler.prediction.pi[1])
                                color: Theme.muted
                            }
                        }
                        RowLayout {
                            Layout.fillWidth: true
                            CheckBox {
                                id: profAverage
                                text: qsTr("Model average")
                                onToggled: page.refreshPlots()
                                ToolTip.visible: hovered
                                ToolTip.delay: 600
                                ToolTip.text: profiler.prediction && profiler.prediction.average
                                              ? qsTr("Weighted by AICc over %1 models with the same transform").arg(profiler.prediction.average.models)
                                              : qsTr("Average the models of the model search, weighted by AICc")
                            }
                            FitComboBox {
                                id: profBand
                                readonly property string band: ["ci", "pi", "none"][currentIndex]
                                model: [qsTr("95% confidence band"), qsTr("95% prediction band"), qsTr("No band")]
                                onActivated: page.refreshPlots()
                            }
                            Item { Layout.fillWidth: true }
                            Button {
                                text: qsTr("Center")
                                onClicked: {
                                    const c = {}
                                    for (const f of page.factors) c[f.id] = f.center
                                    page.current = c
                                    page.refreshPlots()
                                }
                            }
                        }
                        ScrollView {
                            id: profScroll
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            contentWidth: availableWidth
                            clip: true
                            Flow {
                                width: profScroll.availableWidth
                                spacing: 6
                                Repeater {
                                    id: profiler
                                    property var prediction: null
                                    model: []
                                    delegate: ColumnLayout {
                                        id: pcell
                                        required property var modelData
                                        readonly property var factor: page.factors.find(f => f.id === modelData.note)
                                        width: Math.max(240, Math.min(340, (profScroll.availableWidth - 12) / 3))
                                        spacing: 2
                                        PlotView {
                                            Layout.fillWidth: true
                                            Layout.preferredHeight: 210
                                            compact: true
                                            plot: pcell.modelData
                                            onClicked: (x, y) => {
                                                const f = pcell.factor
                                                if (!f) return
                                                if (f.categorical) page.setCurrent(f.id, f.levels[Math.max(0, Math.min(f.levels.length - 1, Math.round(x)))])
                                                else page.setCurrent(f.id, String(Number(x.toPrecision(5))))
                                            }
                                        }
                                        FactorValueEditor {
                                            Layout.alignment: Qt.AlignHCenter
                                            Layout.preferredWidth: 130
                                            factor: pcell.factor
                                            value: pcell.factor ? page.current[pcell.factor.id] || "" : ""
                                            onEdited: (v) => page.setCurrent(pcell.factor.id, v)
                                        }
                                    }
                                }
                            }
                        }
                    }

                    ColumnLayout {
                        RowLayout {
                            FitComboBox { id: cx; model: page.numericModelFactors.map(f => f.symbol + ": " + f.name); onActivated: page.refreshPlots() }
                            FitComboBox { id: cy; model: page.numericModelFactors.map(f => f.symbol + ": " + f.name); onActivated: page.refreshPlots() }
                            CheckBox { id: surface3d; text: qsTr("3D"); onToggled: page.refreshPlots() }
                            Item { Layout.fillWidth: true }
                        }
                        PlotView {
                            id: surfacePlot
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            onRotated: page.refreshPlots()
                        }
                    }

                    ColumnLayout {
                        RowLayout {
                            FitComboBox { id: ix; model: page.modelFactors.map(f => f.symbol + ": " + f.name); onActivated: page.refreshPlots() }
                            FitComboBox { id: iy; model: page.modelFactors.map(f => f.symbol + ": " + f.name); onActivated: page.refreshPlots() }
                            Item { Layout.fillWidth: true }
                        }
                        PlotView { id: interPlot; Layout.fillWidth: true; Layout.fillHeight: true }
                    }

                    ColumnLayout {
                        RowLayout {
                            FitComboBox { id: dx; model: page.factors.map(f => f.symbol + ": " + f.name); currentIndex: 0; onActivated: page.refreshPlots() }
                            Item { Layout.fillWidth: true }
                        }
                        PlotView { id: dataPlot; Layout.fillWidth: true; Layout.fillHeight: true }
                    }

                    ColumnLayout {
                        id: robust
                        property var result: null
                        property string error: ""
                        RowLayout {
                            FitComboBox {
                                id: snType
                                model: [qsTr("Nominal is best"), qsTr("Larger is better"), qsTr("Smaller is better")]
                                onActivated: page.refreshPlots()
                            }
                            Label {
                                Layout.fillWidth: true
                                text: robust.result ? qsTr("Highest S/N: ") + robust.result.best.join(", ") : robust.error
                                color: robust.result ? Theme.text : Theme.muted
                                wrapMode: Text.WordWrap
                            }
                        }
                        ScrollView {
                            id: robScroll
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            contentWidth: availableWidth
                            clip: true
                            ColumnLayout {
                                width: robScroll.availableWidth
                                Flow {
                                    Layout.fillWidth: true
                                    spacing: 6
                                    Repeater {
                                        model: robust.result ? robust.result.plots : []
                                        delegate: PlotView {
                                            required property var modelData
                                            width: 260
                                            height: 200
                                            compact: true
                                            plot: modelData
                                        }
                                    }
                                }
                                ResultTable {
                                    Layout.fillWidth: true
                                    Layout.preferredHeight: implicitHeight
                                    table: robust.result ? robust.result.table : null
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    CompareDialog { id: compareDialog }
    NonlinearDialog { id: nonlinearDialog }
}
