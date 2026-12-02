import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import QtCore
import Sdoe

ApplicationWindow {
    id: win
    objectName: "sdoeMain"
    width: 1320
    height: 860
    minimumWidth: 900
    minimumHeight: 560
    visible: true
    title: (fileUrl ? Backend.fileName(fileUrl) : qsTr("Untitled")) + (dirty ? " •" : "") + " — sdoe"

    property string fileUrl: ""
    property bool dirty: false
    property bool canUndo: false
    property bool canRedo: false
    property var pendingAction: null
    property bool quitting: false
    // In the browser, files are uploaded and downloaded instead.
    readonly property bool web: Backend.webFiles()

    function refreshState() {
        const s = Api.call("project.state", {})
        if (!s) return
        win.dirty = s.dirty
        win.canUndo = s.can_undo
        win.canRedo = s.can_redo
    }

    function showStatus(text, isError) {
        status.text = text
        status.color = isError ? Theme.error : Theme.text
        statusTimer.interval = isError ? 9000 : 5000
        statusTimer.restart()
    }

    // Commits the edit in the focused field: text fields send their value to
    // the engine when they lose focus, so focus moves away and comes back.
    function commitEdits() {
        Api.commitRequested()
        const item = win.activeFocusItem
        if (!item || item === focusSink) return
        focusSink.forceActiveFocus()
        if (item.visible) item.forceActiveFocus()
    }

    // Runs `action` after offering to save unsaved changes.
    function guard(action) {
        commitEdits()
        if (!win.dirty) { action(); return }
        win.pendingAction = action
        confirmDialog.open()
    }

    function runPending() {
        const a = win.pendingAction
        win.pendingAction = null
        if (a) a()
    }

    function folderOf(url) {
        const s = url.toString()
        return s.substring(0, s.lastIndexOf("/"))
    }

    function openFile(url) {
        const r = JSON.parse(Backend.readFile(url))
        if (!r.ok) { showStatus(r.error, true); return }
        if (openText(r.text, url.toString()))
            settings.lastFolder = folderOf(url)
    }

    // Opens project text; `name` is the file URL, or the file name in the browser.
    function openText(text, name) {
        if (Api.call("project.open", { text: text }) === undefined) return false
        win.fileUrl = name
        refreshState()
        showStatus(qsTr("Opened %1").arg(Backend.fileName(win.fileUrl)), false)
        return true
    }

    function showOpen() {
        if (web) Backend.openContent(qsTr("sdoe projects (*.sdoe)"), "project")
        else openDialog.open()
    }

    function showImport() {
        if (web) Backend.openContent(qsTr("Data (*.csv *.tsv *.txt *.xlsx)"), "import")
        else importFileDialog.open()
    }

    function showScript() {
        if (web) Backend.openContent(qsTr("Scripts (*.json)"), "script")
        else scriptOpenDialog.open()
    }

    // Exports the report in a template and format, to a file or (in the
    // browser) as a download.
    function exportReport(template, format) {
        const res = Api.call("export.report", { template: template, format: format })
        if (!res) return
        const name = "report." + format
        if (web) {
            if (format === "html") Backend.saveContent(name, res.html)
            else Backend.saveContentData(name, res.data)
            return
        }
        reportDialog.pending = res
        reportDialog.format = format
        reportDialog.open()
    }

    // Exports with the dialog, or in the browser as a download named `name`.
    function showExport(dialog, method, key, name) {
        commitEdits()
        if (!web) { dialog.open(); return }
        const res = Api.call(method, {})
        if (!res) return
        Backend.saveContent(name, res[key])
    }

    // Saves to the current file (asking for a name if there is none); runs `then` on success.
    function save(then) {
        commitEdits()
        if (web) {
            const res = Api.call("project.save", {})
            if (!res) return
            if (!win.fileUrl) win.fileUrl = "untitled.sdoe"
            Backend.saveContent(win.fileUrl, res.text)
            Api.call("project.mark_saved", {})
            refreshState()
            if (then) then()
            return
        }
        if (!win.fileUrl) {
            saveAsDialog.after = then
            saveAsDialog.open()
            return
        }
        saveTo(win.fileUrl, then)
    }

    // Writes the project to `url`; the window takes that file name only when
    // the write succeeds. Runs `then` on success.
    function saveTo(url, then) {
        const res = Api.call("project.save", {})
        if (!res) { win.pendingAction = null; return }
        const err = Backend.writeFile(url, res.text)
        if (err) { showStatus(err, true); win.pendingAction = null; return }
        win.fileUrl = url
        Api.call("project.mark_saved", {})
        refreshState()
        showStatus(qsTr("Saved %1").arg(Backend.fileName(win.fileUrl)), false)
        if (then) then()
    }

    function exportText(url, method, key) {
        const res = Api.call(method, {})
        if (!res) return
        const err = Backend.writeFile(url, res[key])
        if (err) showStatus(err, true)
        else showStatus(qsTr("Exported %1").arg(Backend.fileName(url.toString())), false)
        settings.lastFolder = folderOf(url)
    }

    function loadExample(name) {
        guard(() => {
            if (Api.call("project.example", { name: name }) !== undefined) {
                win.fileUrl = ""
                tabs.currentIndex = 4
            }
        })
    }

    Connections {
        target: Backend
        function onChanged() { win.refreshState() }
        function onContentOpened(purpose, name, text) {
            if (purpose === "project") win.openText(text, name)
            else if (purpose === "import") importDialog.load({ text: text })
            else if (purpose === "import-data") importDialog.load({ data: text })
            else if (purpose === "script") scriptDialog.load(text)
        }
    }
    Connections {
        target: Api
        function onError(message) { win.showStatus(message, true) }
        function onMessage(text) { win.showStatus(text, false) }
    }

    Settings {
        id: settings
        property string lastFolder: ""
        property alias windowWidth: win.width
        property alias windowHeight: win.height
    }

    Component.onCompleted: {
        const f = Backend.startupFile()
        if (f) win.fileUrl = f
        refreshState()
        const startupError = Backend.startupError()
        if (startupError) showStatus(startupError, true)
        if (web) {
            // A browser tab cannot be quit: the last two entries of the File
            // menu (separator and Quit) go.
            fileMenu.removeItem(fileMenu.itemAt(fileMenu.count - 1))
            fileMenu.removeItem(fileMenu.itemAt(fileMenu.count - 1))
            win.showFullScreen()
        }
    }

    onClosing: (close) => {
        commitEdits()
        if (win.dirty && !win.quitting) {
            close.accepted = false
            win.pendingAction = () => { win.quitting = true; Qt.quit() }
            confirmDialog.open()
            return
        }
        // The help window is a window of its own; quitting ends the process
        // when the main window closes while it is open.
        Qt.quit()
    }

    menuBar: MenuBar {
        FitMenu {
            id: fileMenu
            title: qsTr("&File")
            Action { text: qsTr("&New"); shortcut: StandardKey.New; onTriggered: win.guard(() => { Api.call("project.new", {}); win.fileUrl = ""; tabs.currentIndex = 0 }) }
            Action { text: qsTr("&Open…"); shortcut: StandardKey.Open; onTriggered: win.guard(() => win.showOpen()) }
            FitMenu {
                title: qsTr("Open example")
                Action { text: qsTr("Reactor with measured humidity"); onTriggered: win.loadExample("reactor") }
                Action { text: qsTr("Polymer blend (mixture)"); onTriggered: win.loadExample("blend") }
            }
            MenuSeparator {}
            Action { text: qsTr("&Save"); shortcut: StandardKey.Save; onTriggered: win.save(null) }
            Action { text: qsTr("Save &As…"); shortcut: StandardKey.SaveAs; onTriggered: { win.commitEdits(); if (win.web) { win.save(null); return } saveAsDialog.after = null; saveAsDialog.open() } }
            MenuSeparator {}
            Action { text: qsTr("&Import data…"); onTriggered: win.showImport() }
            Action { text: qsTr("Import from clipboard"); onTriggered: { clip.text = ""; clip.paste(); const t = clip.text; clip.text = ""; if (t) importDialog.load({ text: t }) } }
            Action { text: qsTr("Export runs (CSV)…"); onTriggered: win.showExport(csvDialog, "export.csv", "text", "runs.csv") }
            Action { text: qsTr("Export report…"); onTriggered: { win.commitEdits(); reportOptions.open() } }
            Action { text: qsTr("Export analysis (R)…"); onTriggered: win.showExport(rDialog, "export.r", "text", "analysis.R") }
            Action { text: qsTr("Export analysis (Python)…"); onTriggered: win.showExport(pyDialog, "export.python", "text", "analysis.py") }
            MenuSeparator {}
            Action { text: qsTr("Save command log…"); onTriggered: win.showExport(logDialog, "log.get", "text", "commands.json") }
            Action { text: qsTr("Run script…"); onTriggered: win.showScript() }
            MenuSeparator {}
            Action { text: qsTr("&Quit"); shortcut: StandardKey.Quit; onTriggered: win.close() }
        }
        FitMenu {
            title: qsTr("&Edit")
            Action { text: qsTr("&Undo"); shortcut: StandardKey.Undo; enabled: win.canUndo; onTriggered: Api.call("edit.undo", {}) }
            Action { text: qsTr("&Redo"); shortcut: StandardKey.Redo; enabled: win.canRedo; onTriggered: Api.call("edit.redo", {}) }
        }
        FitMenu {
            title: qsTr("&View")
            Repeater {
                model: [qsTr("Setup"), qsTr("Design"), qsTr("Runs"), qsTr("Explore"), qsTr("Analysis"), qsTr("Optimize"), qsTr("Evaluate"), qsTr("Quality")]
                delegate: MenuItem {
                    required property string modelData
                    required property int index
                    text: modelData
                    onTriggered: tabs.currentIndex = index
                }
            }
        }
        FitMenu {
            title: qsTr("&Help")
            Action { text: qsTr("&Documentation"); shortcut: StandardKey.HelpContents; onTriggered: helpWindow.openAt("") }
        }
    }

    header: TabBar {
        id: tabs
        TabButton { text: qsTr("Setup") }
        TabButton { text: qsTr("Design") }
        TabButton { text: qsTr("Runs") }
        TabButton { text: qsTr("Explore") }
        TabButton { text: qsTr("Analysis") }
        TabButton { text: qsTr("Optimize") }
        TabButton { text: qsTr("Evaluate") }
        TabButton { text: qsTr("Quality") }
    }

    Repeater {
        model: 8
        delegate: Item {
            required property int index
            Shortcut {
                sequence: "Ctrl+" + (index + 1)
                onActivated: tabs.currentIndex = index
            }
        }
    }

    Rectangle {
        id: pages
        anchors.fill: parent
        color: Theme.window
    StackLayout {
        anchors.fill: parent
        currentIndex: tabs.currentIndex
        SetupPage {}
        DesignPage { id: designPage; onApplied: tabs.currentIndex = 2 }
        RunsPage {
            id: runsPage
            onImportRequested: win.showImport()
            onExportRequested: win.showExport(csvDialog, "export.csv", "text", "runs.csv")
        }
        ExplorePage { id: explorePage }
        AnalysisPage {
            id: analysisPage
            onDesignRequested: (method, options) => {
                tabs.currentIndex = 1
                designPage.showMethod(method, options)
            }
        }
        OptimizePage { id: optimizePage }
        EvaluatePage { id: evaluatePage }
        QualityPage { id: qualityPage }
    }
    }

    footer: ToolBar {
        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 8
            anchors.rightMargin: 8
            Label {
                id: status
                Layout.fillWidth: true
                elide: Text.ElideRight
                maximumLineCount: 1
                ToolTip.visible: statusHover.hovered && text.length > 0
                ToolTip.text: text
                HoverHandler { id: statusHover }
            }
            BusyIndicator {
                running: Api.busy
                visible: running
                Layout.preferredHeight: 22
                Layout.preferredWidth: 22
            }
        }
    }

    Timer {
        id: statusTimer
        onTriggered: status.text = ""
    }

    // Modal overlay during background computations.
    Popup {
        modal: true
        visible: Api.busy
        closePolicy: Popup.NoAutoClose
        anchors.centerIn: Overlay.overlay
        background: Rectangle { color: "transparent" }
        Overlay.modal: Rectangle { color: Qt.rgba(0, 0, 0, 0.08) }
        ColumnLayout {
            BusyIndicator { running: true; Layout.alignment: Qt.AlignHCenter }
            // Without threads (WebAssembly) a cancel cannot reach a running command.
            Button {
                text: qsTr("Cancel")
                visible: Qt.platform.os !== "wasm"
                Layout.alignment: Qt.AlignHCenter
                onClicked: Api.cancelBusy()
            }
        }
    }

    TextEdit { id: clip; visible: false }
    // Takes the focus for a moment in commitEdits().
    Item { id: focusSink; activeFocusOnTab: false }

    Dialog {
        id: confirmDialog
        anchors.centerIn: parent
        modal: true
        title: qsTr("Unsaved changes")
        standardButtons: Dialog.Save | Dialog.Discard | Dialog.Cancel
        Label { text: qsTr("Save changes to the current project?") }
        onAccepted: win.save(() => win.runPending())
        onDiscarded: win.runPending()
        onRejected: win.pendingAction = null
    }

    FileDialog {
        id: openDialog
        title: qsTr("Open project")
        nameFilters: [qsTr("sdoe projects (*.sdoe)"), qsTr("All files (*)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: win.openFile(selectedFile)
    }

    FileDialog {
        id: saveAsDialog
        property var after: null
        title: qsTr("Save project")
        fileMode: FileDialog.SaveFile
        defaultSuffix: "sdoe"
        nameFilters: [qsTr("sdoe projects (*.sdoe)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: {
            settings.lastFolder = win.folderOf(selectedFile)
            const a = after
            after = null
            win.commitEdits()
            win.saveTo(selectedFile.toString(), a)
        }
        onRejected: { after = null; win.pendingAction = null }
    }

    FileDialog {
        id: importFileDialog
        title: qsTr("Import data")
        nameFilters: [qsTr("Data (*.csv *.tsv *.txt *.xlsx)"), qsTr("All files (*)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: {
            const r = JSON.parse(Backend.readImportFile(selectedFile))
            if (!r.ok) { win.showStatus(r.error, true); return }
            settings.lastFolder = win.folderOf(selectedFile)
            importDialog.load(r.data ? { data: r.data } : { text: r.text })
        }
    }

    FileDialog {
        id: csvDialog
        title: qsTr("Export runs")
        fileMode: FileDialog.SaveFile
        defaultSuffix: "csv"
        nameFilters: [qsTr("CSV (*.csv)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: win.exportText(selectedFile, "export.csv", "text")
    }

    ReportDialog {
        id: reportOptions
        onChosen: (template, format) => win.exportReport(template, format)
    }

    FileDialog {
        id: reportDialog
        property var pending: null
        property string format: "pdf"
        title: qsTr("Export report")
        fileMode: FileDialog.SaveFile
        defaultSuffix: format
        nameFilters: format === "pdf" ? [qsTr("PDF (*.pdf)")] : format === "docx" ? [qsTr("Word document (*.docx)")] : [qsTr("HTML (*.html)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: {
            const res = pending
            pending = null
            if (!res) return
            const err = format === "html" ? Backend.writeFile(selectedFile, res.html) : Backend.writeFileData(selectedFile, res.data)
            if (err) win.showStatus(err, true)
            else win.showStatus(qsTr("Exported %1").arg(Backend.fileName(selectedFile.toString())), false)
            settings.lastFolder = win.folderOf(selectedFile)
        }
        onRejected: pending = null
    }

    FileDialog {
        id: pyDialog
        title: qsTr("Export analysis")
        fileMode: FileDialog.SaveFile
        defaultSuffix: "py"
        nameFilters: [qsTr("Python script (*.py)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: win.exportText(selectedFile, "export.python", "text")
    }

    FileDialog {
        id: logDialog
        title: qsTr("Save command log")
        fileMode: FileDialog.SaveFile
        defaultSuffix: "json"
        nameFilters: [qsTr("Scripts (*.json)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: win.exportText(selectedFile, "log.get", "text")
    }

    FileDialog {
        id: scriptOpenDialog
        title: qsTr("Run script")
        nameFilters: [qsTr("Scripts (*.json)"), qsTr("All files (*)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: {
            const r = JSON.parse(Backend.readFile(selectedFile))
            if (!r.ok) { win.showStatus(r.error, true); return }
            settings.lastFolder = win.folderOf(selectedFile)
            scriptDialog.load(r.text)
        }
    }

    ScriptDialog { id: scriptDialog }

    FileDialog {
        id: rDialog
        title: qsTr("Export analysis")
        fileMode: FileDialog.SaveFile
        defaultSuffix: "R"
        nameFilters: [qsTr("R script (*.R)")]
        currentFolder: settings.lastFolder ? settings.lastFolder : StandardPaths.writableLocation(StandardPaths.DocumentsLocation)
        onAccepted: win.exportText(selectedFile, "export.r", "text")
    }

    ImportDialog { id: importDialog }
    HelpWindow { id: helpWindow }

    // Development aid: with SDOE_SCREENSHOT_DIR set, runs a tour (the JSON
    // file in SDOE_TOUR, or app/tours/overview.json built in) step by step,
    // saves a picture after each step that names one, and quits. The steps
    // are described in app/tours/README.md.
    Item {
        id: tour
        readonly property string dir: Backend.screenshotDir()
        property var steps: []
        property int index: 0
        property int shots: 0
        property string base: ""
        readonly property var tabNames: ["setup", "design", "runs", "explore", "analysis", "optimize", "evaluate", "quality"]
        readonly property var analysisTabs: ["diagnostics", "effects", "profiler", "surface", "interaction", "data", "robustness"]

        Component.onCompleted: if (dir !== "") Qt.callLater(load)

        function load() {
            let path = Backend.tourFile()
            let text = ""
            if (path === "") {
                text = JSON.stringify(builtin)
            } else {
                if (!path.startsWith("/")) path = Backend.currentDir() + "/" + path
                const r = JSON.parse(Backend.readFile("file://" + path))
                if (!r.ok) { console.log("tour: " + r.error); Qt.quit(); return }
                text = r.text
                base = path.substring(0, path.lastIndexOf("/") + 1)
            }
            try {
                steps = JSON.parse(text)
            } catch (e) {
                console.log("tour: " + e)
                Qt.quit()
                return
            }
            index = 0
            next()
        }

        function resolve(p) { return p.startsWith("/") ? p : (base !== "" ? base : Backend.currentDir() + "/") + p }

        function act(s) {
            if (s.size) { win.width = s.size[0]; win.height = s.size[1] }
            if (s.example) Api.call("project.example", { name: s.example })
            if (s.open) {
                const url = "file://" + resolve(s.open)
                const r = JSON.parse(Backend.readFile(url))
                if (r.ok) win.openText(r.text, url)
                else console.log("tour: " + r.error)
            }
            if (s.call) {
                const calls = Array.isArray(s.call[0]) ? s.call : [s.call]
                for (const c of calls) {
                    const r = Api.tryCall(c[0], c[1] || {})
                    if (!r.ok) console.log("tour: " + c[0] + ": " + r.error)
                }
            }
            if (s.tab !== undefined) tabs.currentIndex = typeof s.tab === "number" ? s.tab : tabNames.indexOf(s.tab)
            if (s.design) designPage.showMethod(s.design.method, s.design.options || {})
            if (s.response) analysisPage.selectResponse(s.response)
            if (s.analysisTab !== undefined) analysisPage.showTab(typeof s.analysisTab === "number" ? s.analysisTab : analysisTabs.indexOf(s.analysisTab))
            if (s.multi !== undefined) analysisPage.showMulti(Math.max(0, ["summary", "pca", "pls", "manova"].indexOf(s.multi)))
            if (s.nonlinear) analysisPage.openNonlinear()
            if (s.surface3d) analysisPage.showSurface3d()
            if (s.edit) runsPage.startEdit(s.edit[0], s.edit[1], s.edit.length > 2 ? s.edit[2] : null)
            if (s.evaluate) evaluatePage.configure(s.evaluate)
            if (s.explore) explorePage.configure(s.explore)
            if (s.quality) qualityPage.configure(s.quality)
            if (s.reportOptions) reportOptions.open()
            if (s.recommend) designPage.openRecommend(s.recommend.goal, s.recommend.budget)
            if (s.nextRun) runsPage.openNextRun(s.nextRun.suggest)
            if (s.improvement) runsPage.openImprovement(s.improvement)
            if (s.pareto) optimizePage.computePareto()
            if (s.scriptFile) {
                const r = JSON.parse(Backend.readFile("file://" + resolve(s.scriptFile)))
                if (r.ok) scriptDialog.load(r.text)
                else console.log("tour: " + r.error)
            }
            if (s.select !== undefined) runsPage.selectWhere(s.select)
            if (s.importFile) {
                const r = JSON.parse(Backend.readImportFile("file://" + resolve(s.importFile)))
                if (r.ok) importDialog.load(r.data ? { data: r.data } : { text: r.text })
                else console.log("tour: " + r.error)
            }
            if (s.sampleSize) evaluatePage.openSampleSize()
            if (s.band) { analysisPage.setBand(s.band); optimizePage.setBand(s.band) }
            if (s.average !== undefined) analysisPage.setAverage(s.average)
            if (s.compare) analysisPage.openCompare()
            if (s.optimize) optimizePage.optimize()
            if (s.law) optimizePage.computeLaw()
            if (s.simulate) optimizePage.configureSimulation(s.simulate)
            if (s.help !== undefined) helpWindow.openAt(s.help)
            if (s.helpLink) helpWindow.follow(s.helpLink)
            if (s.helpSearch) helpWindow.searchFor(s.helpSearch)
            if (s.close) { evaluatePage.closeDialogs(); designPage.closeDialogs(); runsPage.closeDialogs(); analysisPage.closeDialogs(); importDialog.close(); reportOptions.close(); scriptDialog.close(); helpWindow.close() }
        }

        function next() {
            if (index >= steps.length) { quitTimer.start(); return }
            const s = steps[index]
            console.log("tour: step " + (index + 1) + (s.shot ? " (" + s.shot + ")" : ""))
            act(s)
            settle.interval = s.wait !== undefined ? s.wait : 1200
            settle.start()
        }

        // Waits for the step's delay, then for background commands to end.
        Timer {
            id: settle
            onTriggered: {
                if (Api.busy) { restart(); return }
                const s = tour.steps[tour.index]
                if (!s.shot) { tour.index += 1; tour.next(); return }
                tour.shots += 1
                const file = tour.dir + "/" + (tour.shots < 10 ? "0" : "") + tour.shots + "-" + s.shot + ".png"
                // The whole window, with menus and dialogs.
                if (Backend.grabWindow(s.target === "help" ? "sdoeHelp" : "sdoeMain", file)) console.log("tour: saved " + file)
                else console.log("tour: could not save " + file)
                tour.index += 1
                tour.next()
            }
        }

        // The tour of the interface used without SDOE_TOUR.
        readonly property var builtin: [
            { example: "reactor", tab: "setup", shot: "setup" },
            { tab: "design", shot: "design" },
            { design: { method: "ccd" }, shot: "design_ccd" },
            { tab: "runs", shot: "runs" },
            { edit: [2, 9, "88."], shot: "edit_text" },
            { edit: [4, 6], shot: "edit_choice" },
            { edit: [-1, -1], tab: "analysis", shot: "analysis" },
            { analysisTab: "effects", shot: "effects" },
            { analysisTab: "profiler", shot: "profiler" },
            { analysisTab: "surface", shot: "contour" },
            { surface3d: true, shot: "surface" },
            { analysisTab: "interaction", shot: "interaction" },
            { tab: "optimize", optimize: true, shot: "optimize" },
            { law: true, shot: "law" },
            { tab: "evaluate", shot: "evaluate" },
            { help: "", target: "help", shot: "help" },
            { helpLink: "analysis.md#effects-tab-screening", target: "help", shot: "help_link" },
            { helpSearch: "lenth pse", target: "help", shot: "help_search" }
        ]
    }
    Timer { id: quitTimer; interval: 800; onTriggered: Qt.quit() }
}
