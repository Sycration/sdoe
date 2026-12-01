import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Sdoe

// Design evaluation: efficiency, prediction variance, correlations and power.
Item {
    id: page
    property var result: null
    property int seenRevision: -1
    property int seenPreview: -1

    // Parameters of evaluate.run and evaluate.sample_size from the controls.
    function params() {
        const p = { source: source.currentIndex === 0 ? "runs" : "preview", snr: snr.text, alpha: alpha.text, power: target.text, half_width: halfWidth.text }
        if (distribution.currentIndex > 0) {
            p.distribution = distribution.currentText
            p.baseline = baseline.text
            p.trials = trials.text
            p.theta = theta.text
            p.cv = cv.text
        }
        const presets = ["", "linear", "2fi", "quadratic", "cubic", ""]
        if (modelBox.currentIndex === 5) p.formula = formula.text
        else p.preset = presets[modelBox.currentIndex]
        p.env_interactions = envInt.checked
        p.ratio = ratio.text
        return p
    }

    function controlsValid() {
        const glm = distribution.currentIndex > 0
        return snr.valid && alpha.valid && target.valid && halfWidth.valid && ratio.valid && (!glm || (baseline.valid && trials.valid && theta.valid && cv.valid))
    }

    function evaluate() {
        if (!controlsValid()) return
        const p = params()
        page.seenRevision = Backend.revision
        page.seenPreview = Api.previewSerial
        Api.fetchLatest("evaluate.run", "evaluate.run", p, r => {
            page.result = r.ok ? r.result : null
            errorLabel.text = r.ok ? "" : r.error
        })
    }

    // Sets the controls from {source, model, formula, snr, alpha, power,
    // halfWidth, distribution, baseline, trials, theta, cv} and evaluates
    // (the screenshot tour).
    function configure(o) {
        if (o.source !== undefined) source.currentIndex = o.source === "preview" ? 1 : 0
        if (o.model !== undefined) modelBox.currentIndex = Math.max(0, ["default", "linear", "2fi", "quadratic", "cubic", "custom"].indexOf(o.model))
        if (o.formula !== undefined) formula.text = o.formula
        if (o.snr !== undefined) snr.text = String(o.snr)
        if (o.alpha !== undefined) alpha.text = String(o.alpha)
        if (o.power !== undefined) target.text = String(o.power)
        if (o.halfWidth !== undefined) halfWidth.text = String(o.halfWidth)
        if (o.distribution !== undefined) distribution.currentIndex = Math.max(0, distribution.model.indexOf(o.distribution))
        if (o.baseline !== undefined) baseline.text = String(o.baseline)
        if (o.trials !== undefined) trials.text = String(o.trials)
        if (o.theta !== undefined) theta.text = String(o.theta)
        if (o.cv !== undefined) cv.text = String(o.cv)
        if (o.ratio !== undefined) ratio.text = String(o.ratio)
        evaluate()
    }

    function openSampleSize() {
        if (controlsValid()) Api.run("evaluate.sample_size", params(), r => { sizeDialog.study = r; sizeDialog.open() })
    }

    function closeDialogs() { sizeDialog.close() }

    onVisibleChanged: if (visible && (seenRevision !== Backend.revision || seenPreview !== Api.previewSerial)) evaluate()
    Connections {
        target: Backend
        function onChanged() { if (page.visible) page.evaluate() }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 8
        spacing: 6

        RowLayout {
            Layout.fillWidth: true
            FitComboBox {
                id: source
                model: [qsTr("Current runs"), qsTr("Design preview")]
                onActivated: page.evaluate()
            }
            FitComboBox {
                id: modelBox
                model: [qsTr("Default model"), qsTr("Linear"), qsTr("Two-factor interactions"), qsTr("Quadratic"), qsTr("Cubic"), qsTr("Custom formula")]
                onActivated: if (currentIndex !== 5) page.evaluate()
            }
            TextField {
                id: formula
                visible: modelBox.currentIndex === 5
                Layout.fillWidth: true
                font.family: "monospace"
                placeholderText: qsTr("Model formula")
                onAccepted: page.evaluate()
            }
            CheckBox {
                id: envInt
                text: qsTr("Environment interactions")
                visible: modelBox.currentIndex >= 2 && modelBox.currentIndex <= 4
                onToggled: page.evaluate()
            }
            FitComboBox {
                id: distribution
                model: ["Normal", "Binomial", "Poisson", "Negative binomial", "Gamma"]
                onActivated: page.evaluate()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Distribution of the response, for power")
            }
            Item { Layout.fillWidth: !formula.visible }
            Button { text: qsTr("Evaluate"); onClicked: page.evaluate() }
            Button {
                text: qsTr("Sample size…")
                enabled: page.controlsValid() && !(page.result && page.result.split)
                onClicked: page.openSampleSize()
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Label { text: qsTr("Baseline"); visible: distribution.currentIndex > 0 }
            ValueField {
                id: baseline
                visible: distribution.currentIndex > 0
                text: distribution.currentIndex === 1 ? "0.5" : "10"
                Layout.preferredWidth: 56
                onApplied: page.evaluate()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Expected mean of the response: a probability for the binomial, a mean count or value otherwise")
            }
            Label { text: qsTr("Trials"); visible: distribution.currentIndex === 1 }
            ValueField { id: trials; visible: distribution.currentIndex === 1; text: "1"; Layout.preferredWidth: 48; onApplied: page.evaluate() }
            Label { text: qsTr("θ"); visible: distribution.currentIndex === 3 }
            ValueField { id: theta; visible: distribution.currentIndex === 3; text: "1"; Layout.preferredWidth: 48; onApplied: page.evaluate() }
            Label { text: qsTr("CV"); visible: distribution.currentIndex === 4 }
            ValueField { id: cv; visible: distribution.currentIndex === 4; text: "0.3"; Layout.preferredWidth: 48; onApplied: page.evaluate() }
            Label { text: distribution.currentIndex > 0 ? qsTr("Effect (link scale)") : qsTr("Effect / σ") }
            ValueField {
                id: snr
                text: "2"
                Layout.preferredWidth: 56
                onApplied: page.evaluate()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Size of the effect to detect, in units of the error standard deviation")
            }
            Label { text: qsTr("α") }
            ValueField {
                id: alpha
                text: "0.05"
                Layout.preferredWidth: 56
                onApplied: page.evaluate()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Significance level of the tests")
            }
            Label { text: qsTr("Target power") }
            ValueField {
                id: target
                text: "0.8"
                Layout.preferredWidth: 56
                onApplied: page.evaluate()
            }
            Label { text: qsTr("Half-width / σ") }
            ValueField {
                id: halfWidth
                allowEmpty: true
                Layout.preferredWidth: 56
                onApplied: page.evaluate()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Largest acceptable half-width of the confidence interval of a predicted mean, in units of the error standard deviation")
            }
            Label { text: qsTr("Whole-plot ratio"); visible: ratio.visible }
            ValueField {
                id: ratio
                visible: !!page.result && page.result.split
                text: "1"
                Layout.preferredWidth: 56
                onApplied: page.evaluate()
                ToolTip.visible: hovered
                ToolTip.delay: 500
                ToolTip.text: qsTr("Ratio of the whole-plot variance to the run-to-run variance")
            }
            Item { Layout.fillWidth: true }
        }

        Label {
            id: errorLabel
            Layout.fillWidth: true
            visible: text.length > 0
            color: Theme.error
            wrapMode: Text.WordWrap
        }

        SplitView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            visible: page.result !== null

            ScrollView {
                id: left
                SplitView.preferredWidth: page.width * 0.42
                contentWidth: availableWidth
                clip: true
                ColumnLayout {
                    width: left.availableWidth - 8
                    spacing: 6
                    Label {
                        Layout.fillWidth: true
                        text: page.result ? page.result.formula : ""
                        font.family: "monospace"
                        wrapMode: Text.WrapAnywhere
                        color: Theme.muted
                    }
                    GridLayout {
                        columns: 2
                        columnSpacing: 14
                        rowSpacing: 2
                        Repeater {
                            model: page.result ? page.result.stats : []
                            delegate: RowLayout {
                                required property var modelData
                                Layout.columnSpan: 2
                                Label { text: modelData[0]; color: Theme.muted; Layout.preferredWidth: 220 }
                                Label { text: modelData[1]; font.bold: true }
                            }
                        }
                    }
                    Repeater {
                        model: page.result ? page.result.warnings : []
                        delegate: Label {
                            required property string modelData
                            Layout.fillWidth: true
                            text: "⚠ " + modelData
                            color: Theme.warn
                            wrapMode: Text.WordWrap
                        }
                    }
                    ResultTable {
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        table: page.result ? page.result.table : null
                    }
                    ResultTable {
                        Layout.fillWidth: true
                        Layout.preferredHeight: implicitHeight
                        visible: rows > 0
                        table: page.result ? page.result.power : null
                    }
                }
            }

            ColumnLayout {
                SplitView.fillWidth: true
                PlotView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.preferredHeight: 3
                    plot: page.result ? page.result.correlation : null
                }
                PlotView {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    Layout.preferredHeight: 2
                    plot: page.result ? page.result.fds : null
                }
            }
        }
    }

    Dialog {
        id: sizeDialog
        property var study: null
        title: qsTr("Sample size")
        modal: true
        anchors.centerIn: Overlay.overlay
        width: Math.min(900, Overlay.overlay ? Overlay.overlay.width - 40 : 900)
        height: Math.min(implicitHeight, Overlay.overlay ? Overlay.overlay.height - 40 : implicitHeight)
        standardButtons: Dialog.Close
        contentHeight: sizeColumn.implicitHeight
        ColumnLayout {
            id: sizeColumn
            anchors.fill: parent
            spacing: 6
            Label {
                Layout.fillWidth: true
                text: sizeDialog.study ? sizeDialog.study.formula : ""
                font.family: "monospace"
                wrapMode: Text.WrapAnywhere
                color: Theme.muted
            }
            Repeater {
                model: sizeDialog.study ? sizeDialog.study.notes : []
                delegate: Label {
                    required property string modelData
                    Layout.fillWidth: true
                    text: "⚠ " + modelData
                    color: Theme.warn
                    wrapMode: Text.WordWrap
                }
            }
            ResultTable {
                // The height comes from the table data: inside a closed
                // dialog the view reports no rows until it is laid out.
                Layout.fillWidth: true
                Layout.fillHeight: true
                Layout.preferredHeight: 34 + 24 * (sizeDialog.study ? sizeDialog.study.table.rows.length : 0)
                Layout.minimumHeight: Layout.preferredHeight
                table: sizeDialog.study ? sizeDialog.study.table : null
            }
        }
    }
}
