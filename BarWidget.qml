import QtQuick
import QtQuick.Dialogs
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui

// Image2ASCII Screensaver Studio
// Compact PopupCard whose preview canvas matches the active monitor's exact
// aspect ratio. Drag to pan and scroll to zoom the image freely across the
// entire screensaver canvas, tweak renderer/dither/tone live, preview with
// omarchy-launch-screensaver, and apply atomically with automatic backups.
BarWidget {
  id: root
  moduleName: "m3ssage.image2ascii-screensaver"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  readonly property string pluginDir: decodeURIComponent(String(Qt.resolvedUrl(".")).replace(/^file:\/\//, "")).replace(/\/$/, "")
  readonly property string binPath: pluginDir + "/bin/image2ascii-screensaver"
  readonly property string presetsDir: pluginDir + "/presets"
  readonly property string brandingDir: (Quickshell.env("XDG_CONFIG_HOME") || (Quickshell.env("HOME") + "/.config")) + "/omarchy/branding"
  readonly property string currentScreensaverPath: brandingDir + "/screensaver.txt"
  property url lastFileFolder: "file://" + brandingDir

  property bool popupOpen: false
  property bool pickingFile: false
  property bool showInfo: false
  property string activeTab: "create" // "create" | "gallery" | "history"
  property bool initialized: false

  // Selected source image state.
  property string imagePath: ""
  property string imageLabel: ""

  // Measure the actual JetBrainsMono cell aspect ratio at omarchy-screensaver's
  // ~24px display size so circles/logos keep true proportions and Fit never
  // overflows the real screensaver canvas.
  FontMetrics {
    id: cellMetrics
    font.family: Style.font.family
    font.pixelSize: 24
  }

  readonly property real cellW: Math.max(8, cellMetrics.advanceWidth("M"))
  readonly property real cellH: Math.max(14, cellMetrics.height)
  readonly property real measuredFontRatio: Math.max(0.3, Math.min(0.8, cellW / cellH))

  // Logical monitor dimensions (accounting for HiDPI / fractional scale).
  readonly property real monitorScale: {
    var m = Hyprland.focusedMonitor
    if (m && m.scale > 0) return m.scale
    return 1.0
  }
  readonly property real monitorWidth: {
    var m = Hyprland.focusedMonitor
    if (m && m.width > 0) return m.width / monitorScale
    if (Quickshell.screens.length > 0 && Quickshell.screens[0].width > 0)
      return Quickshell.screens[0].width
    return 1920
  }
  readonly property real monitorHeight: {
    var m = Hyprland.focusedMonitor
    if (m && m.height > 0) return m.height / monitorScale
    if (Quickshell.screens.length > 0 && Quickshell.screens[0].height > 0)
      return Quickshell.screens[0].height
    return 1080
  }
  readonly property real monitorAspect: Math.max(0.5, Math.min(3.0, monitorWidth / Math.max(1, monitorHeight)))

  // Fixed screensaver grid sized to fit comfortably inside omarchy-screensaver
  // on this monitor (90% of logical screen divided by measured cell size).
  readonly property int targetCols: Math.max(40, Math.min(180, Math.floor((monitorWidth * 0.90) / cellW)))
  readonly property int targetRows: Math.max(12, Math.min(80, Math.floor((monitorHeight * 0.90) / cellH)))

  // Viewport framing: zoom expands across the whole screensaver canvas.
  property real zoom: 1.0
  property real panX: 0.0
  property real panY: 0.0

  // Renderer options.
  property string renderMode: "braille"
  property string ditherMode: "diffusion"
  property bool autoCrop: true
  property bool invertTone: false
  property bool showAdjust: false
  property real brightness: 1.0
  property real contrast: 1.0
  property real gammaVal: 1.0
  property int rotateDeg: 0
  property bool flipX: false
  property bool flipY: false

  // Render output state.
  property string artText: ""
  property int artCols: 0
  property int artRows: 0
  property var artWarnings: []
  property bool sourceIsText: false
  property bool rendering: false
  property bool renderQueued: false

  // Action & status state.
  property bool busyAction: false
  property string statusMessage: ""
  property bool statusIsError: false

  // Gallery state.
  property var presetItems: []
  property var searchItems: []
  property var thumbCache: ({})
  property string searchQuery: ""
  property bool searching: false
  property bool fetching: false

  // History state.
  property var backupItems: []

  // Process buffers.
  property string renderStdout: ""
  property string renderStderr: ""
  property string actionStdout: ""
  property string actionStderr: ""
  property string pendingActionKind: ""
  property string pendingRestoreLabel: ""
  property string presetsStdout: ""
  property string presetsStderr: ""
  property string searchStdout: ""
  property string searchStderr: ""
  property int searchSeq: 0
  property int activeSearchSeq: 0
  property string thumbStdout: ""
  property string thumbStderr: ""
  property int thumbSeq: 0
  property int activeThumbSeq: 0
  property string fetchStdout: ""
  property string fetchStderr: ""
  property string pendingFetchLabel: ""
  property string historyStdout: ""
  property string historyStderr: ""

  readonly property color dimText: Qt.darker(Commons.Color.popups.text, 1.35)
  readonly property color surfaceBg: Qt.rgba(
    Commons.Color.popups.text.r,
    Commons.Color.popups.text.g,
    Commons.Color.popups.text.b,
    0.06
  )
  readonly property color surfaceBorder: Qt.rgba(
    Commons.Color.popups.text.r,
    Commons.Color.popups.text.g,
    Commons.Color.popups.text.b,
    0.16
  )

  Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  function close() {
    if (!root.pickingFile) popupOpen = false
  }

  function parseJson(raw) {
    try {
      var data = JSON.parse(String(raw || ""))
      return data && typeof data === "object" ? data : null
    } catch (e) {
      return null
    }
  }

  function setStatus(msg, isErr) {
    root.statusMessage = String(msg || "")
    root.statusIsError = !!isErr
  }

  function appendRenderArgs(args) {
    args.push(root.imagePath)
    args.push("--mode", root.renderMode)
    args.push("--dither", root.ditherMode)
    args.push("--width", String(root.targetCols))
    args.push("--height", String(root.targetRows))
    args.push("--font-ratio", Number(root.measuredFontRatio).toFixed(4))
    args.push("--zoom", Number(root.zoom).toFixed(3))
    args.push("--pan-x", Number(root.panX).toFixed(4))
    args.push("--pan-y", Number(root.panY).toFixed(4))
    args.push("--crop", root.autoCrop ? "true" : "false")
    if (root.invertTone) args.push("--invert")
    args.push("--brightness", Number(root.brightness).toFixed(2))
    args.push("--contrast", Number(root.contrast).toFixed(2))
    args.push("--gamma", Number(root.gammaVal).toFixed(2))
    args.push("--rotate", String(root.rotateDeg))
    if (root.flipX) args.push("--flip-x")
    if (root.flipY) args.push("--flip-y")
    if (root.imageLabel !== "") args.push("--label", root.imageLabel)
  }

  function scheduleRender() {
    if (root.imagePath === "") return
    renderDebounce.restart()
  }

  function triggerRender() {
    if (root.imagePath === "") return
    if (renderProc.running) {
      root.renderQueued = true
      return
    }
    root.rendering = true
    root.renderQueued = false
    root.renderStdout = ""
    root.renderStderr = ""
    var args = [root.binPath, "render"]
    root.appendRenderArgs(args)
    renderProc.command = args
    renderProc.running = true
  }

  function resetView() {
    root.zoom = 1.0
    root.panX = 0.0
    root.panY = 0.0
    root.scheduleRender()
  }

  function zoomBy(factor) {
    root.zoom = Math.max(0.15, Math.min(6.0, root.zoom * factor))
    root.scheduleRender()
  }

  function selectLocalFile(path, label) {
    var clean = String(path || "").replace(/^file:\/\//, "")
    clean = decodeURIComponent(clean)
    if (clean === "") return
    root.imagePath = clean
    if (label && label !== "") {
      root.imageLabel = label
    } else {
      var parts = clean.split("/")
      root.imageLabel = parts[parts.length - 1] || clean
    }
    root.zoom = 1.0
    root.panX = 0.0
    root.panY = 0.0
    root.activeTab = "create"
    root.setStatus("", false)
    root.triggerRender()
  }

  function runPreview() {
    if (root.imagePath === "" || root.busyAction) return
    root.busyAction = true
    root.pendingActionKind = "preview"
    root.actionStdout = ""
    root.actionStderr = ""
    var args = [root.binPath, "preview"]
    root.appendRenderArgs(args)
    actionProc.command = args
    actionProc.running = true
  }

  function runApply() {
    if (root.imagePath === "" || root.busyAction) return
    root.busyAction = true
    root.pendingActionKind = "apply"
    root.actionStdout = ""
    root.actionStderr = ""
    var args = [root.binPath, "apply"]
    root.appendRenderArgs(args)
    actionProc.command = args
    actionProc.running = true
  }

  function runResetStock() {
    if (root.busyAction) return
    root.busyAction = true
    root.pendingActionKind = "reset"
    root.actionStdout = ""
    root.actionStderr = ""
    actionProc.command = [root.binPath, "reset-stock"]
    actionProc.running = true
  }

  function runBackupAction(kind, id, label) {
    if (root.busyAction) return
    root.busyAction = true
    root.pendingActionKind = kind
    root.pendingRestoreLabel = label || id
    root.actionStdout = ""
    root.actionStderr = ""
    actionProc.command = [root.binPath, "backups", kind, id]
    actionProc.running = true
  }

  function loadPresets() {
    if (presetsProc.running) return
    root.presetsStdout = ""
    root.presetsStderr = ""
    presetsProc.command = [root.binPath, "presets", "--dir", root.presetsDir]
    presetsProc.running = true
  }

  function mergeThumbPaths(map) {
    if (!map || typeof map !== "object") return
    var next = {}
    var keys = Object.keys(root.thumbCache || {})
    for (var i = 0; i < keys.length; i++) {
      next[keys[i]] = root.thumbCache[keys[i]]
    }
    var newKeys = Object.keys(map)
    var changed = false
    for (var j = 0; j < newKeys.length; j++) {
      var k = newKeys[j]
      var v = String(map[k] || "")
      if (v !== "" && next[k] !== v) {
        next[k] = v
        changed = true
      }
    }
    if (changed) root.thumbCache = next
  }

  function requestThumbsForItems(items) {
    if (root.activeTab !== "gallery" || !Array.isArray(items) || items.length === 0) return
    var seeded = {}
    var pending = []
    for (var i = 0; i < items.length && pending.length < 20; i++) {
      var item = items[i]
      if (!item || !item.id) continue
      if (item.path && item.path !== "") continue
      if (item.thumb_path && item.thumb_path !== "") {
        seeded[String(item.id)] = String(item.thumb_path)
        continue
      }
      if (root.thumbCache && root.thumbCache[String(item.id)]) continue
      if (item.url && item.url !== "") {
        pending.push({ id: String(item.id), url: String(item.url) })
      }
    }
    root.mergeThumbPaths(seeded)
    if (pending.length === 0) return
    root.thumbSeq += 1
    root.activeThumbSeq = root.thumbSeq
    if (thumbProc.running) thumbProc.running = false
    root.thumbStdout = ""
    root.thumbStderr = ""
    thumbProc.command = [root.binPath, "thumbs", "--items-json", JSON.stringify(pending)]
    thumbProc.running = true
  }

  function runSearch() {
    var q = String(root.searchQuery || "").trim()
    if (q === "") {
      root.searchItems = []
      root.requestThumbsForItems(root.presetItems)
      return
    }
    root.searchSeq += 1
    var seq = root.searchSeq
    root.activeSearchSeq = seq
    if (searchProc.running) searchProc.running = false
    root.searching = true
    root.searchStdout = ""
    root.searchStderr = ""
    searchProc.command = [root.binPath, "search", q, "--limit", "12"]
    searchProc.running = true
  }

  function pickGalleryItem(item) {
    if (!item || root.fetching) return
    if (item.path && item.path !== "") {
      root.selectLocalFile(item.path, item.title)
      return
    }
    if (!item.url || item.url === "") return
    root.fetching = true
    root.pendingFetchLabel = String(item.title || item.id || "Image")
    root.fetchStdout = ""
    root.fetchStderr = ""
    fetchProc.command = [root.binPath, "fetch", "--id", String(item.id), "--url", String(item.url)]
    fetchProc.running = true
  }

  function refreshHistory() {
    if (historyProc.running) return
    root.historyStdout = ""
    root.historyStderr = ""
    historyProc.command = [root.binPath, "backups", "list"]
    historyProc.running = true
  }

  function resetAdjustments() {
    root.brightness = 1.0
    root.contrast = 1.0
    root.gammaVal = 1.0
    root.rotateDeg = 0
    root.flipX = false
    root.flipY = false
    root.scheduleRender()
  }

  onActiveTabChanged: {
    if (activeTab === "gallery") {
      root.requestThumbsForItems(root.searchItems.length > 0 ? root.searchItems : root.presetItems)
    }
  }

  onPopupOpenChanged: {
    if (popupOpen) {
      if (!root.initialized) {
        root.initialized = true
        root.loadPresets()
      }
      root.refreshHistory()
    }
  }

  onTargetColsChanged: if (root.popupOpen && root.imagePath !== "") root.scheduleRender()
  onTargetRowsChanged: if (root.popupOpen && root.imagePath !== "") root.scheduleRender()

  Timer {
    id: renderDebounce
    interval: 75
    repeat: false
    onTriggered: root.triggerRender()
  }

  Timer {
    id: reopenTimer
    interval: 80
    repeat: false
    onTriggered: root.popupOpen = true
  }

  function openFilePicker() {
    root.pickingFile = true
    fileDialog.open()
  }

  function reopenAfterDialog() {
    root.pickingFile = false
    root.popupOpen = true
    reopenTimer.restart()
  }

  FileDialog {
    id: fileDialog
    title: strings.t("panel.source.choose")
    currentFolder: root.lastFileFolder
    nameFilters: [
      "Images & ASCII (*.png *.jpg *.jpeg *.webp *.gif *.bmp *.ico *.svg *.tiff *.tif *.tga *.pnm *.ppm *.pgm *.qoi *.txt *.asc *.ans *.art)",
      "Text art (*.txt *.asc *.ans *.art)",
      "All files (*)"
    ]
    onAccepted: {
      var clean = decodeURIComponent(String(selectedFile || "").replace(/^file:\/\//, ""))
      var slash = clean.lastIndexOf("/")
      if (slash > 0) {
        root.lastFileFolder = "file://" + clean.slice(0, slash)
      }
      root.selectLocalFile(selectedFile, "")
      root.reopenAfterDialog()
    }
    onRejected: {
      root.reopenAfterDialog()
    }
  }

  Process {
    id: renderProc
    stdout: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.renderStdout += data }
    }
    stderr: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.renderStderr += data }
    }
    onExited: function(exitCode) {
      root.rendering = false
      var parsed = root.parseJson(root.renderStdout)
      if (parsed && parsed.ok === true) {
        root.artText = String(parsed.art || "")
        root.artCols = Number(parsed.cols || 0)
        root.artRows = Number(parsed.rows || 0)
        root.artWarnings = Array.isArray(parsed.warnings) ? parsed.warnings : []
        root.sourceIsText = !!parsed.is_text
      } else {
        var msg = parsed && parsed.error ? String(parsed.error) : (root.renderStderr.trim() || strings.t("panel.error.binaryMissing"))
        root.setStatus(strings.t("panel.error.generic").arg(msg), true)
      }
      if (root.renderQueued) {
        root.renderQueued = false
        root.triggerRender()
      }
    }
  }

  Process {
    id: actionProc
    stdout: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.actionStdout += data }
    }
    stderr: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.actionStderr += data }
    }
    onExited: function(exitCode) {
      root.busyAction = false
      var kind = root.pendingActionKind
      root.pendingActionKind = ""
      var parsed = root.parseJson(root.actionStdout)
      if (!parsed || parsed.ok !== true) {
        var err = parsed && parsed.error ? String(parsed.error) : (root.actionStderr.trim() || strings.t("panel.error.binaryMissing"))
        root.setStatus(strings.t("panel.error.generic").arg(err), true)
        return
      }
      if (kind === "preview" || kind === "stage") {
        var draft = String(parsed.draft || "")
        if (draft !== "" && root.bar) {
          root.close()
          root.bar.run("omarchy-launch-screensaver force --input " + Util.shellQuote(draft))
        }
      } else if (kind === "apply") {
        root.setStatus(strings.t("panel.status.applied"), false)
        root.refreshHistory()
      } else if (kind === "restore") {
        root.setStatus(strings.t("panel.status.restored").arg(root.pendingRestoreLabel), false)
        root.refreshHistory()
      } else if (kind === "delete") {
        root.setStatus(strings.t("panel.status.deleted"), false)
        root.refreshHistory()
      } else if (kind === "reset") {
        root.setStatus(strings.t("panel.status.reset"), false)
        root.refreshHistory()
        if (root.imagePath === root.currentScreensaverPath) {
          root.triggerRender()
        }
      }
    }
  }

  Process {
    id: presetsProc
    stdout: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.presetsStdout += data }
    }
    stderr: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.presetsStderr += data }
    }
    onExited: function(exitCode) {
      var parsed = root.parseJson(root.presetsStdout)
      if (!parsed || parsed.ok !== true) {
        var err = parsed && parsed.error ? String(parsed.error) : (root.presetsStderr.trim() || strings.t("panel.error.binaryMissing"))
        root.setStatus(strings.t("panel.error.generic").arg(err), true)
        return
      }
      var items = Array.isArray(parsed.items) ? parsed.items : []
      items.sort(function(a, b) {
        if (a.id === "local:omarchy") return -1
        if (b.id === "local:omarchy") return 1
        return 0
      })
      root.presetItems = items
      if (root.activeTab === "gallery" && root.searchItems.length === 0) {
        root.requestThumbsForItems(root.presetItems)
      }
      if (root.imagePath === "" && root.presetItems.length > 0 && root.presetItems[0].path) {
        root.selectLocalFile(root.presetItems[0].path, root.presetItems[0].title)
      }
    }
  }

  Process {
    id: searchProc
    stdout: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.searchStdout += data }
    }
    stderr: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.searchStderr += data }
    }
    onExited: function(exitCode) {
      if (root.activeSearchSeq !== root.searchSeq) return
      root.searching = false
      var parsed = root.parseJson(root.searchStdout)
      if (!parsed || parsed.ok !== true) {
        var err = parsed && parsed.error ? String(parsed.error) : (root.searchStderr.trim() || strings.t("panel.error.binaryMissing"))
        root.setStatus(strings.t("panel.error.generic").arg(err), true)
        return
      }
      root.searchItems = Array.isArray(parsed.items) ? parsed.items : []
      root.requestThumbsForItems(root.searchItems)
    }
  }

  Process {
    id: thumbProc
    stdout: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.thumbStdout += data }
    }
    stderr: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.thumbStderr += data }
    }
    onExited: function(exitCode) {
      if (root.activeThumbSeq !== root.thumbSeq) return
      var parsed = root.parseJson(root.thumbStdout)
      if (parsed && parsed.ok === true && parsed.thumbs) {
        root.mergeThumbPaths(parsed.thumbs)
      }
    }
  }

  Process {
    id: fetchProc
    stdout: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.fetchStdout += data }
    }
    stderr: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.fetchStderr += data }
    }
    onExited: function(exitCode) {
      root.fetching = false
      var parsed = root.parseJson(root.fetchStdout)
      if (!parsed || parsed.ok !== true) {
        var err = parsed && parsed.error ? String(parsed.error) : (root.fetchStderr.trim() || strings.t("panel.error.binaryMissing"))
        root.setStatus(strings.t("panel.error.generic").arg(err), true)
        return
      }
      var path = String(parsed.path || "")
      if (path !== "") {
        root.selectLocalFile(path, root.pendingFetchLabel)
      }
    }
  }

  Process {
    id: historyProc
    stdout: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.historyStdout += data }
    }
    stderr: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.historyStderr += data }
    }
    onExited: function(exitCode) {
      var parsed = root.parseJson(root.historyStdout)
      if (parsed && parsed.ok === true && Array.isArray(parsed.backups)) {
        root.backupItems = parsed.backups
      }
    }
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: "\u{F02E9}"
    tooltipText: strings.t("bar.tooltip")
    onPressed: function(mouseButton) {
      if (mouseButton === Qt.LeftButton) {
        root.popupOpen = !root.popupOpen
      }
    }
  }

  // KeyboardPanel (layer-shell card) rather than PopupCard (xdg-popup) so the
  // Gallery search TextField receives Wayland keyboard focus and typing.
  KeyboardPanel {
    id: popup
    anchorItem: root
    bar: root.bar
    owner: root
    open: root.popupOpen && !root.pickingFile
    focusTarget: root.activeTab === "gallery" ? searchField : mainColumn
    contentWidth: popup.fittedContentWidth(Style.space(560))
    contentHeight: popup.fittedContentHeight(mainColumn.implicitHeight)

    Column {
      id: mainColumn
      width: parent.width
      spacing: Style.space(10)

      Keys.onEscapePressed: function(event) {
        root.close()
        event.accepted = true
      }

      // Header + Tabs + Info button
      Row {
        width: parent.width
        spacing: Style.space(6)

        Text {
          textFormat: Text.PlainText
          text: strings.t("panel.title")
          color: Commons.Color.popups.text
          font.family: Style.font.family
          font.pixelSize: Style.font.subtitle
          font.bold: true
          anchors.verticalCenter: parent.verticalCenter
          width: Math.max(80, parent.width - tabGroup.implicitWidth - infoBtn.implicitWidth - Style.space(12))
          elide: Text.ElideRight
        }

        ButtonGroup {
          id: tabGroup
          foreground: Commons.Color.popups.text
          accent: Commons.Color.accent
          fontSize: Style.font.bodySmall
          value: root.activeTab
          options: [
            { value: "create", label: strings.t("panel.tab.create") },
            { value: "gallery", label: strings.t("panel.tab.gallery") },
            { value: "history", label: strings.t("panel.tab.history") }
          ]
          onChanged: function(v) {
            root.activeTab = v
            if (v === "history") root.refreshHistory()
            if (v === "gallery") Qt.callLater(function() { searchField.forceActiveFocus() })
          }
        }

        Button {
          id: infoBtn
          text: "i"
          tooltipText: strings.t("panel.info.tooltip")
          bordered: true
          selected: root.showInfo
          foreground: Commons.Color.popups.text
          accent: Commons.Color.accent
          fontSize: Style.font.bodySmall
          onClicked: root.showInfo = !root.showInfo
        }
      }

      // Collapsible About / Support info card
      Rectangle {
        visible: root.showInfo
        width: parent.width
        height: infoCol.implicitHeight + Style.space(16)
        radius: Style.cornerRadius
        color: root.surfaceBg
        border.width: 1
        border.color: root.surfaceBorder

        Column {
          id: infoCol
          anchors.fill: parent
          anchors.margins: Style.space(8)
          spacing: Style.space(6)

          Text {
            width: parent.width
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
            text: strings.t("panel.info.summary")
            color: Commons.Color.popups.text
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
          }

          Text {
            width: parent.width
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
            text: strings.t("panel.info.help")
            color: root.dimText
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
          }

          Row {
            spacing: Style.space(8)

            Button {
              text: strings.t("panel.info.repo")
              bordered: true
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              onClicked: Qt.openUrlExternally("https://github.com/m3ssage/image2ascii-screensaver")
            }

            Button {
              text: strings.t("panel.info.issue")
              bordered: true
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              onClicked: Qt.openUrlExternally("https://github.com/m3ssage/image2ascii-screensaver/issues/new")
            }
          }
        }
      }

      // ---- EDIT TAB ------------------------------------------------------
      Column {
        visible: root.activeTab === "create"
        width: parent.width
        spacing: Style.space(8)

        // Source row + zoom controls
        Row {
          width: parent.width
          spacing: Style.space(6)

          Button {
            id: chooseBtn
            text: strings.t("panel.source.choose")
            bordered: true
            foreground: Commons.Color.popups.text
            accent: Commons.Color.accent
            fontSize: Style.font.bodySmall
            onClicked: root.openFilePicker()
          }

          Button {
            id: currentBtn
            text: strings.t("panel.source.current")
            bordered: true
            foreground: Commons.Color.popups.text
            accent: Commons.Color.accent
            fontSize: Style.font.bodySmall
            onClicked: root.selectLocalFile(root.currentScreensaverPath, "screensaver.txt")
          }

          Text {
            textFormat: Text.PlainText
            text: root.imageLabel !== "" ? root.imageLabel : strings.t("panel.source.none")
            color: root.imageLabel !== "" ? Commons.Color.popups.text : root.dimText
            font.family: Style.font.family
            font.pixelSize: Style.font.bodySmall
            elide: Text.ElideMiddle
            width: Math.max(40, parent.width - chooseBtn.implicitWidth - currentBtn.implicitWidth - zoomControls.implicitWidth - Style.space(18))
            anchors.verticalCenter: parent.verticalCenter
          }

          Row {
            id: zoomControls
            spacing: Style.space(4)
            anchors.verticalCenter: parent.verticalCenter

            Button {
              visible: !root.sourceIsText
              text: "−"
              bordered: true
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              onClicked: root.zoomBy(1.0 / 1.15)
            }

            Text {
              visible: !root.sourceIsText
              textFormat: Text.PlainText
              text: Commons.I18n.formatNumber(Math.round(root.zoom * 100)) + "%"
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              anchors.verticalCenter: parent.verticalCenter
            }

            Button {
              visible: !root.sourceIsText
              text: "+"
              bordered: true
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              onClicked: root.zoomBy(1.15)
            }

            Button {
              text: strings.t("panel.canvas.fit")
              bordered: true
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              onClicked: root.resetView()
            }
          }
        }

        // Monitor-proportioned interactive canvas (drag to pan, scroll to zoom
        // freely across the entire screensaver frame)
        Rectangle {
          id: previewBox
          width: parent.width
          height: Math.max(Style.space(180), Math.min(Style.space(340), Math.round(width / root.monitorAspect)))
          radius: Style.cornerRadius
          color: Commons.Color.background
          border.width: dropArea.containsDrag ? 2 : 1
          border.color: dropArea.containsDrag ? Commons.Color.accent : root.surfaceBorder
          clip: true

          DropArea {
            id: dropArea
            anchors.fill: parent
            onDropped: function(drop) {
              if (drop.hasUrls && drop.urls.length > 0) {
                root.selectLocalFile(drop.urls[0], "")
              }
            }
          }

          MouseArea {
            id: canvasDrag
            anchors.fill: parent
            acceptedButtons: Qt.LeftButton
            cursorShape: pressed ? Qt.ClosedHandCursor : Qt.OpenHandCursor

            property real lastX: 0
            property real lastY: 0

            onPressed: function(mouse) {
              lastX = mouse.x
              lastY = mouse.y
            }
            onPositionChanged: function(mouse) {
              if (!pressed || root.imagePath === "") return
              var dx = mouse.x - lastX
              var dy = mouse.y - lastY
              lastX = mouse.x
              lastY = mouse.y
              root.panX = Math.max(-1.5, Math.min(1.5, root.panX + dx / Math.max(1, previewBox.width)))
              root.panY = Math.max(-1.5, Math.min(1.5, root.panY + dy / Math.max(1, previewBox.height)))
              root.scheduleRender()
            }
            onDoubleClicked: root.resetView()
            onWheel: function(wheel) {
              if (root.imagePath === "") return
              var factor = wheel.angleDelta.y > 0 ? 1.12 : (1.0 / 1.12)
              root.zoomBy(factor)
            }
          }

          Text {
            id: previewText
            anchors.centerIn: parent
            textFormat: Text.PlainText
            text: root.artText !== "" ? root.artText : strings.t("panel.source.drop")
            color: root.artText !== "" ? Commons.Color.foreground : root.dimText
            font.family: Style.font.family
            font.pixelSize: root.artText !== "" ? 10 : Style.font.bodySmall
            lineHeight: 1.0
            horizontalAlignment: Text.AlignLeft
            transformOrigin: Item.Center
            scale: {
              if (root.artText === "" || paintedWidth <= 0 || paintedHeight <= 0)
                return 1.0
              var sx = (previewBox.width - Style.space(12)) / paintedWidth
              var sy = (previewBox.height - Style.space(12)) / paintedHeight
              return Math.min(1.5, Math.min(sx, sy))
            }
          }

          // Subtle overlay hint / rendering indicator
          Text {
            anchors.left: parent.left
            anchors.bottom: parent.bottom
            anchors.margins: Style.space(6)
            textFormat: Text.PlainText
            text: strings.t("panel.canvas.hint")
            color: root.dimText
            opacity: 0.75
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
          }

          Text {
            visible: root.rendering
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.margins: Style.space(6)
            textFormat: Text.PlainText
            text: strings.t("panel.status.rendering")
            color: Commons.Color.accent
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
          }
        }

        // Warnings from crop/renderer
        Text {
          visible: root.artWarnings.length > 0
          width: parent.width
          wrapMode: Text.WordWrap
          textFormat: Text.PlainText
          text: root.artWarnings.join(" • ")
          color: root.dimText
          font.family: Style.font.family
          font.pixelSize: Style.font.caption
        }

        // Text-art note when viewing a .txt/.asc file directly
        Text {
          visible: root.sourceIsText
          width: parent.width
          wrapMode: Text.WordWrap
          textFormat: Text.PlainText
          text: strings.t("panel.source.textNote")
          color: root.dimText
          font.family: Style.font.family
          font.pixelSize: Style.font.caption
        }

        // Mode + Dither
        Row {
          visible: !root.sourceIsText
          width: parent.width
          spacing: Style.space(12)

          Row {
            spacing: Style.space(6)
            Text {
              textFormat: Text.PlainText
              text: strings.t("panel.mode.label")
              color: root.dimText
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              anchors.verticalCenter: parent.verticalCenter
            }
            ButtonGroup {
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              value: root.renderMode
              options: [
                { value: "braille", label: strings.t("panel.mode.braille") },
                { value: "block", label: strings.t("panel.mode.block") },
                { value: "ramp", label: strings.t("panel.mode.ramp") },
                { value: "edges", label: strings.t("panel.mode.edges") }
              ]
              onChanged: function(v) {
                root.renderMode = v
                root.scheduleRender()
              }
            }
          }

          Row {
            visible: root.renderMode !== "edges"
            spacing: Style.space(6)
            Text {
              textFormat: Text.PlainText
              text: strings.t("panel.dither.label")
              color: root.dimText
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              anchors.verticalCenter: parent.verticalCenter
            }
            ButtonGroup {
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              value: root.ditherMode
              options: [
                { value: "diffusion", label: strings.t("panel.dither.diffusion") },
                { value: "ordered", label: strings.t("panel.dither.ordered") },
                { value: "none", label: strings.t("panel.dither.none") }
              ]
              onChanged: function(v) {
                root.ditherMode = v
                root.scheduleRender()
              }
            }
          }
        }

        // Quick toggles + Tone drawer toggle
        Row {
          visible: !root.sourceIsText
          width: parent.width
          spacing: Style.space(14)

          Row {
            spacing: Style.space(6)
            ToggleSwitch {
              checked: root.autoCrop
              trackHeight: 16
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              onToggled: {
                root.autoCrop = !root.autoCrop
                root.scheduleRender()
              }
            }
            Text {
              textFormat: Text.PlainText
              text: strings.t("panel.crop.label")
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              anchors.verticalCenter: parent.verticalCenter
            }
          }

          Row {
            spacing: Style.space(6)
            ToggleSwitch {
              checked: root.invertTone
              trackHeight: 16
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              onToggled: {
                root.invertTone = !root.invertTone
                root.scheduleRender()
              }
            }
            Text {
              textFormat: Text.PlainText
              text: strings.t("panel.invert.label")
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              anchors.verticalCenter: parent.verticalCenter
            }
          }

          Button {
            text: (root.showAdjust ? "▾ " : "▸ ") + strings.t("panel.adjust.toggle")
            foreground: root.dimText
            accent: Commons.Color.accent
            fontSize: Style.font.caption
            onClicked: root.showAdjust = !root.showAdjust
          }
        }

        // Collapsible Tone & Transform drawer
        Column {
          visible: !root.sourceIsText && root.showAdjust
          width: parent.width
          spacing: Style.space(6)

          Row {
            width: parent.width
            spacing: Style.space(8)
            Text {
              textFormat: Text.PlainText
              text: strings.t("panel.adjust.brightness")
              color: root.dimText
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              width: Style.space(72)
              anchors.verticalCenter: parent.verticalCenter
            }
            PanelSlider {
              bar: root.bar
              width: parent.width - Style.space(120)
              minimum: 0.4
              maximum: 2.0
              step: 0.05
              value: root.brightness
              onMoved: function(v) {
                root.brightness = v
                root.scheduleRender()
              }
            }
            Text {
              textFormat: Text.PlainText
              text: Commons.I18n.formatNumber(root.brightness, 2)
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              anchors.verticalCenter: parent.verticalCenter
            }
          }

          Row {
            width: parent.width
            spacing: Style.space(8)
            Text {
              textFormat: Text.PlainText
              text: strings.t("panel.adjust.contrast")
              color: root.dimText
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              width: Style.space(72)
              anchors.verticalCenter: parent.verticalCenter
            }
            PanelSlider {
              bar: root.bar
              width: parent.width - Style.space(120)
              minimum: 0.4
              maximum: 2.0
              step: 0.05
              value: root.contrast
              onMoved: function(v) {
                root.contrast = v
                root.scheduleRender()
              }
            }
            Text {
              textFormat: Text.PlainText
              text: Commons.I18n.formatNumber(root.contrast, 2)
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              anchors.verticalCenter: parent.verticalCenter
            }
          }

          Row {
            width: parent.width
            spacing: Style.space(8)
            Text {
              textFormat: Text.PlainText
              text: strings.t("panel.adjust.gamma")
              color: root.dimText
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              width: Style.space(72)
              anchors.verticalCenter: parent.verticalCenter
            }
            PanelSlider {
              bar: root.bar
              width: parent.width - Style.space(120)
              minimum: 0.4
              maximum: 2.0
              step: 0.05
              value: root.gammaVal
              onMoved: function(v) {
                root.gammaVal = v
                root.scheduleRender()
              }
            }
            Text {
              textFormat: Text.PlainText
              text: Commons.I18n.formatNumber(root.gammaVal, 2)
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              anchors.verticalCenter: parent.verticalCenter
            }
          }

          Row {
            width: parent.width
            spacing: Style.space(8)
            ButtonGroup {
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              value: String(root.rotateDeg)
              options: [
                { value: "0", label: "0°" },
                { value: "90", label: "90°" },
                { value: "180", label: "180°" },
                { value: "270", label: "270°" }
              ]
              onChanged: function(v) {
                root.rotateDeg = Number(v)
                root.scheduleRender()
              }
            }
            Button {
              text: strings.t("panel.adjust.flipX")
              selected: root.flipX
              bordered: true
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              onClicked: {
                root.flipX = !root.flipX
                root.scheduleRender()
              }
            }
            Button {
              text: strings.t("panel.adjust.flipY")
              selected: root.flipY
              bordered: true
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              onClicked: {
                root.flipY = !root.flipY
                root.scheduleRender()
              }
            }
            Button {
              text: strings.t("panel.adjust.reset")
              foreground: root.dimText
              accent: Commons.Color.accent
              fontSize: Style.font.caption
              onClicked: root.resetAdjustments()
            }
          }
        }

        // Footer actions
        Row {
          width: parent.width
          spacing: Style.space(8)

          Button {
            text: strings.t("panel.action.preview")
            bordered: true
            enabled: root.imagePath !== "" && !root.busyAction
            foreground: Commons.Color.popups.text
            accent: Commons.Color.accent
            fontSize: Style.font.body
            onClicked: root.runPreview()
          }

          Button {
            text: strings.t("panel.action.apply")
            bordered: true
            selected: true
            enabled: root.imagePath !== "" && !root.busyAction
            foreground: Commons.Color.popups.text
            accent: Commons.Color.accent
            fontSize: Style.font.body
            onClicked: root.runApply()
          }
        }
      }

      // ---- GALLERY TAB ---------------------------------------------------
      Column {
        visible: root.activeTab === "gallery"
        width: parent.width
        spacing: Style.space(8)

        Row {
          width: parent.width
          spacing: Style.space(6)

          TextField {
            id: searchField
            width: parent.width - searchBtn.implicitWidth - Style.space(6)
            text: root.searchQuery
            placeholderText: strings.t("panel.gallery.searchPlaceholder")
            selectByMouse: true
            activeFocusOnTab: true
            foreground: Commons.Color.popups.text
            accent: Commons.Color.accent
            font.pixelSize: Style.font.bodySmall
            onTextEdited: root.searchQuery = text
            Keys.onReturnPressed: root.runSearch()
            Keys.onEnterPressed: root.runSearch()
            Keys.onEscapePressed: function(event) {
              root.close()
              event.accepted = true
            }
          }

          Button {
            id: searchBtn
            text: strings.t("panel.gallery.search")
            bordered: true
            enabled: !root.searching && !root.fetching
            foreground: Commons.Color.popups.text
            accent: Commons.Color.accent
            fontSize: Style.font.bodySmall
            onClicked: root.runSearch()
          }
        }

        Text {
          textFormat: Text.PlainText
          text: root.fetching
            ? strings.t("panel.gallery.fetching")
            : (root.searching
              ? strings.t("panel.gallery.loading")
              : (root.searchItems.length > 0 ? strings.t("panel.gallery.results") : strings.t("panel.gallery.presets")))
          color: root.dimText
          font.family: Style.font.family
          font.pixelSize: Style.font.caption
        }

        Flickable {
          width: parent.width
          height: Style.space(280)
          contentWidth: width
          contentHeight: galleryCol.implicitHeight
          clip: true

          Column {
            id: galleryCol
            width: parent.width
            spacing: Style.space(4)

            Repeater {
              model: root.searchItems.length > 0 ? root.searchItems : root.presetItems
              delegate: Rectangle {
                required property var modelData
                width: galleryCol.width
                height: Style.space(46)
                radius: Style.cornerRadius
                color: itemMouse.containsMouse ? root.surfaceBorder : root.surfaceBg

                Row {
                  anchors.fill: parent
                  anchors.leftMargin: Style.space(6)
                  anchors.rightMargin: Style.space(10)
                  spacing: Style.space(10)

                  Rectangle {
                    id: thumbBox
                    width: Style.space(34)
                    height: Style.space(34)
                    radius: Math.max(2, Style.cornerRadius - 2)
                    color: Commons.Color.background
                    border.width: 1
                    border.color: root.surfaceBorder
                    anchors.verticalCenter: parent.verticalCenter
                    clip: true

                    Image {
                      id: thumbImg
                      anchors.fill: parent
                      anchors.margins: Style.space(3)
                      asynchronous: true
                      cache: true
                      smooth: true
                      mipmap: true
                      fillMode: Image.PreserveAspectFit
                      sourceSize.width: 64
                      sourceSize.height: 64
                      source: {
                        if (root.activeTab !== "gallery") return ""
                        if (modelData.path && modelData.path !== "")
                          return "file://" + modelData.path
                        var cachedThumb = (root.thumbCache && modelData.id)
                          ? root.thumbCache[String(modelData.id)]
                          : ""
                        if (cachedThumb && cachedThumb !== "")
                          return "file://" + cachedThumb
                        if (modelData.thumb_path && modelData.thumb_path !== "")
                          return "file://" + modelData.thumb_path
                        return ""
                      }
                    }

                    Text {
                      visible: thumbImg.status !== Image.Ready
                      anchors.centerIn: parent
                      textFormat: Text.PlainText
                      text: thumbImg.status === Image.Loading ? "…" : "\u{F02E9}"
                      color: root.dimText
                      font.family: Style.font.family
                      font.pixelSize: Style.font.caption
                    }
                  }

                  Text {
                    textFormat: Text.PlainText
                    text: String(modelData.title || "")
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.bodySmall
                    elide: Text.ElideRight
                    width: Math.max(60, parent.width - thumbBox.width - catTag.implicitWidth - Style.space(20))
                    anchors.verticalCenter: parent.verticalCenter
                  }

                  Text {
                    id: catTag
                    textFormat: Text.PlainText
                    text: String(modelData.category || "")
                    color: root.dimText
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    anchors.verticalCenter: parent.verticalCenter
                  }
                }

                MouseArea {
                  id: itemMouse
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.pickGalleryItem(modelData)
                }
              }
            }
          }
        }
      }

      // ---- HISTORY TAB ---------------------------------------------------
      Column {
        visible: root.activeTab === "history"
        width: parent.width
        spacing: Style.space(8)

        Text {
          visible: root.backupItems.length === 0
          width: parent.width
          wrapMode: Text.WordWrap
          textFormat: Text.PlainText
          text: strings.t("panel.history.empty")
          color: root.dimText
          font.family: Style.font.family
          font.pixelSize: Style.font.bodySmall
        }

        Flickable {
          visible: root.backupItems.length > 0
          width: parent.width
          height: Style.space(260)
          contentWidth: width
          contentHeight: historyCol.implicitHeight
          clip: true

          Column {
            id: historyCol
            width: parent.width
            spacing: Style.space(6)

            Repeater {
              model: root.backupItems
              delegate: Rectangle {
                required property var modelData
                width: historyCol.width
                height: Style.space(48)
                radius: Style.cornerRadius
                color: root.surfaceBg
                border.width: 1
                border.color: root.surfaceBorder

                Row {
                  anchors.fill: parent
                  anchors.margins: Style.space(8)
                  spacing: Style.space(6)

                  Column {
                    width: parent.width - histBtns.implicitWidth - Style.space(6)
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: Style.space(2)

                    Text {
                      textFormat: Text.PlainText
                      width: parent.width
                      elide: Text.ElideRight
                      text: String(modelData.label || "") + (modelData.is_original ? " (" + strings.t("panel.history.original") + ")" : "")
                      color: Commons.Color.popups.text
                      font.family: Style.font.family
                      font.pixelSize: Style.font.bodySmall
                      font.bold: !!modelData.is_original
                    }

                    Text {
                      textFormat: Text.PlainText
                      width: parent.width
                      elide: Text.ElideRight
                      text: String(modelData.created_at || "") + " • " + Commons.I18n.formatNumber(modelData.cols || 0) + "×" + Commons.I18n.formatNumber(modelData.rows || 0)
                      color: root.dimText
                      font.family: Style.font.family
                      font.pixelSize: Style.font.caption
                    }
                  }

                  Row {
                    id: histBtns
                    spacing: Style.space(4)
                    anchors.verticalCenter: parent.verticalCenter

                    Button {
                      text: strings.t("panel.history.preview")
                      bordered: true
                      enabled: !root.busyAction
                      foreground: Commons.Color.popups.text
                      accent: Commons.Color.accent
                      fontSize: Style.font.caption
                      onClicked: root.runBackupAction("stage", String(modelData.id), String(modelData.label))
                    }

                    Button {
                      text: strings.t("panel.history.restore")
                      bordered: true
                      selected: true
                      enabled: !root.busyAction
                      foreground: Commons.Color.popups.text
                      accent: Commons.Color.accent
                      fontSize: Style.font.caption
                      onClicked: root.runBackupAction("restore", String(modelData.id), String(modelData.label))
                    }

                    Button {
                      visible: !modelData.is_original
                      text: "×"
                      tooltipText: strings.t("panel.history.delete")
                      enabled: !root.busyAction
                      foreground: root.dimText
                      accent: Commons.Color.urgent
                      fontSize: Style.font.caption
                      onClicked: root.runBackupAction("delete", String(modelData.id), String(modelData.label))
                    }
                  }
                }
              }
            }
          }
        }

        Button {
          text: strings.t("panel.action.resetStock")
          bordered: true
          enabled: !root.busyAction
          foreground: Commons.Color.popups.text
          accent: Commons.Color.urgent
          fontSize: Style.font.bodySmall
          onClicked: root.runResetStock()
        }
      }

      // Status line
      Text {
        visible: root.statusMessage !== ""
        width: parent.width
        wrapMode: Text.WordWrap
        textFormat: Text.PlainText
        text: root.statusMessage
        color: root.statusIsError ? Commons.Color.urgent : Commons.Color.accent
        font.family: Style.font.family
        font.pixelSize: Style.font.caption
      }
    }
  }
}
