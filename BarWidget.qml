import QtQuick
import QtQuick.Dialogs
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui

// Image2ASCII Screensaver Studio
// Opens a fullscreen OverlayWindow matching the active monitor's exact size
// and character grid. Drag to pan, scroll to zoom, tweak renderer/dither/tone
// live, preview with omarchy-launch-screensaver, and apply atomically to
// ~/.config/omarchy/branding/screensaver.txt with automatic backup history.
BarWidget {
  id: root
  moduleName: "m3ssage.image2ascii-screensaver"
  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  readonly property string pluginDir: decodeURIComponent(String(Qt.resolvedUrl(".")).replace(/^file:\/\//, "")).replace(/\/$/, "")
  readonly property string binPath: pluginDir + "/bin/image2ascii-screensaver"
  readonly property string presetsDir: pluginDir + "/presets"

  property bool editorOpen: false
  property bool pickingFile: false
  property bool hudVisible: true
  property string activeTab: "create" // "create" | "gallery" | "history"
  property bool initialized: false

  // Selected source image state.
  property string imagePath: ""
  property string imageLabel: ""

  // Viewport framing (replaces manual width slider).
  property real zoom: 1.0
  property real panX: 0.0
  property real panY: 0.0
  readonly property int canvasFontSize: 14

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
  property bool rendering: false
  property bool renderQueued: false

  // Action & status state.
  property bool busyAction: false
  property string statusMessage: ""
  property bool statusIsError: false

  // Gallery state.
  property var presetItems: []
  property var searchItems: []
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
  property string galleryStdout: ""
  property string galleryStderr: ""
  property string pendingGalleryKind: ""
  property string pendingFetchLabel: ""
  property string historyStdout: ""
  property string historyStderr: ""

  readonly property color dimText: Qt.darker(Commons.Color.popups.text, 1.35)
  readonly property color surfaceBg: Qt.rgba(
    Commons.Color.popups.text.r,
    Commons.Color.popups.text.g,
    Commons.Color.popups.text.b,
    0.07
  )
  readonly property color surfaceBorder: Qt.rgba(
    Commons.Color.popups.text.r,
    Commons.Color.popups.text.g,
    Commons.Color.popups.text.b,
    0.18
  )
  readonly property color dockBg: Qt.rgba(
    Commons.Color.popups.background.r,
    Commons.Color.popups.background.g,
    Commons.Color.popups.background.b,
    0.92
  )

  // Character metrics matching the fullscreen monitor canvas.
  FontMetrics {
    id: canvasMetrics
    font.family: Style.font.family
    font.pixelSize: root.canvasFontSize
  }

  readonly property real cellWidth: Math.max(6, canvasMetrics.advanceWidth("M"))
  readonly property real cellHeight: Math.max(10, canvasMetrics.height)
  readonly property real measuredFontRatio: Math.max(0.25, Math.min(1.5, cellWidth / cellHeight))
  readonly property int targetCols: {
    var w = overlay.width > 100 ? overlay.width : 1280
    return Math.max(24, Math.min(260, Math.floor((w - Style.space(24)) / cellWidth)))
  }
  readonly property int targetRows: {
    var h = overlay.height > 100 ? overlay.height : 720
    return Math.max(10, Math.min(130, Math.floor((h - Style.space(24)) / cellHeight)))
  }

  Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  function close() {
    editorOpen = false
    pickingFile = false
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

  function openFilePicker() {
    root.pickingFile = true
    fileDialog.open()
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
    if (galleryProc.running) return
    root.pendingGalleryKind = "presets"
    root.galleryStdout = ""
    root.galleryStderr = ""
    galleryProc.command = [root.binPath, "presets", "--dir", root.presetsDir]
    galleryProc.running = true
  }

  function runSearch() {
    var q = String(root.searchQuery || "").trim()
    if (q === "") {
      root.searchItems = []
      return
    }
    if (galleryProc.running) galleryProc.running = false
    root.searching = true
    root.pendingGalleryKind = "search"
    root.galleryStdout = ""
    root.galleryStderr = ""
    galleryProc.command = [root.binPath, "search", q, "--limit", "12"]
    galleryProc.running = true
  }

  function pickGalleryItem(item) {
    if (!item) return
    if (item.path && item.path !== "") {
      root.selectLocalFile(item.path, item.title)
      return
    }
    if (!item.url || item.url === "") return
    if (galleryProc.running) galleryProc.running = false
    root.fetching = true
    root.pendingGalleryKind = "fetch"
    root.pendingFetchLabel = String(item.title || item.id || "Image")
    root.galleryStdout = ""
    root.galleryStderr = ""
    galleryProc.command = [root.binPath, "fetch", "--id", String(item.id), "--url", String(item.url)]
    galleryProc.running = true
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

  onEditorOpenChanged: {
    if (editorOpen) {
      root.hudVisible = true
      if (!root.initialized) {
        root.initialized = true
        root.loadPresets()
      } else if (root.imagePath !== "") {
        root.scheduleRender()
      }
      root.refreshHistory()
    }
  }

  onTargetColsChanged: if (root.editorOpen && root.imagePath !== "") root.scheduleRender()
  onTargetRowsChanged: if (root.editorOpen && root.imagePath !== "") root.scheduleRender()

  Timer {
    id: renderDebounce
    interval: 75
    repeat: false
    onTriggered: root.triggerRender()
  }

  FileDialog {
    id: fileDialog
    title: strings.t("panel.source.choose")
    nameFilters: ["Images (*.png *.jpg *.jpeg *.webp *.gif *.bmp *.ico *.svg)", "All files (*)"]
    onAccepted: {
      root.pickingFile = false
      root.selectLocalFile(selectedFile, "")
    }
    onRejected: {
      root.pickingFile = false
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
      }
    }
  }

  Process {
    id: galleryProc
    stdout: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.galleryStdout += data }
    }
    stderr: SplitParser {
      splitMarker: ""
      onRead: function(data) { root.galleryStderr += data }
    }
    onExited: function(exitCode) {
      var kind = root.pendingGalleryKind
      root.pendingGalleryKind = ""
      root.searching = false
      root.fetching = false
      var parsed = root.parseJson(root.galleryStdout)
      if (!parsed || parsed.ok !== true) {
        var err = parsed && parsed.error ? String(parsed.error) : (root.galleryStderr.trim() || strings.t("panel.error.binaryMissing"))
        root.setStatus(strings.t("panel.error.generic").arg(err), true)
        return
      }
      if (kind === "presets") {
        root.presetItems = Array.isArray(parsed.items) ? parsed.items : []
        if (root.imagePath === "" && root.presetItems.length > 0 && root.presetItems[0].path) {
          root.selectLocalFile(root.presetItems[0].path, root.presetItems[0].title)
        }
      } else if (kind === "search") {
        root.searchItems = Array.isArray(parsed.items) ? parsed.items : []
      } else if (kind === "fetch") {
        var path = String(parsed.path || "")
        if (path !== "") {
          root.selectLocalFile(path, root.pendingFetchLabel)
        }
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
        root.editorOpen = !root.editorOpen
      }
    }
  }

  // ---- FULLSCREEN MONITOR-SIZED EDITOR OVERLAY ---------------------------
  OverlayWindow {
    id: overlay
    shown: root.editorOpen && !root.pickingFile

    Rectangle {
      id: stage
      anchors.fill: parent
      color: Commons.Color.background
      focus: root.editorOpen && !root.pickingFile && !searchField.activeFocus

      Keys.onEscapePressed: root.close()
      Keys.onPressed: function(event) {
        if (searchField.activeFocus) return
        if (event.key === Qt.Key_Plus || event.key === Qt.Key_Equal) {
          root.zoomBy(1.12)
          event.accepted = true
        } else if (event.key === Qt.Key_Minus) {
          root.zoomBy(1.0 / 1.12)
          event.accepted = true
        } else if (event.key === Qt.Key_0) {
          root.resetView()
          event.accepted = true
        } else if (event.key === Qt.Key_H) {
          root.hudVisible = !root.hudVisible
          event.accepted = true
        }
      }

      // Drag-and-drop image files anywhere onto the fullscreen canvas.
      DropArea {
        id: dropArea
        anchors.fill: parent
        onDropped: function(drop) {
          if (drop.hasUrls && drop.urls.length > 0) {
            root.selectLocalFile(drop.urls[0], "")
          }
        }
      }

      // Fullscreen 1:1 ASCII canvas with drag-to-pan and scroll-to-zoom.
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
          stage.forceActiveFocus()
        }
        onPositionChanged: function(mouse) {
          if (!pressed || root.imagePath === "") return
          var dx = mouse.x - lastX
          var dy = mouse.y - lastY
          lastX = mouse.x
          lastY = mouse.y
          root.panX = Math.max(-1.5, Math.min(1.5, root.panX + dx / Math.max(1, stage.width)))
          root.panY = Math.max(-1.5, Math.min(1.5, root.panY + dy / Math.max(1, stage.height)))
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
        id: artDisplay
        anchors.centerIn: parent
        textFormat: Text.PlainText
        text: root.artText !== "" ? root.artText : strings.t("panel.source.drop")
        color: root.artText !== "" ? Commons.Color.foreground : root.dimText
        font.family: Style.font.family
        font.pixelSize: root.artText !== "" ? root.canvasFontSize : Style.font.subtitle
        lineHeightMode: Text.FixedHeight
        lineHeight: root.cellHeight
        horizontalAlignment: Text.AlignLeft
      }

      // Drop border indicator
      Rectangle {
        visible: dropArea.containsDrag
        anchors.fill: parent
        anchors.margins: Style.space(8)
        color: "transparent"
        border.width: 2
        border.color: Commons.Color.accent
        radius: Style.cornerRadius
      }

      // Top status pill (zoom, grid size, HUD toggle, close)
      Rectangle {
        id: topBar
        anchors.top: parent.top
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.topMargin: Style.space(16)
        height: topRow.implicitHeight + Style.space(12)
        width: topRow.implicitWidth + Style.space(20)
        radius: Style.cornerRadius
        color: root.dockBg
        border.width: 1
        border.color: root.surfaceBorder

        Row {
          id: topRow
          anchors.centerIn: parent
          spacing: Style.space(10)

          Text {
            textFormat: Text.PlainText
            text: Commons.I18n.formatNumber(Math.round(root.zoom * 100)) + "%  •  "
              + Commons.I18n.formatNumber(root.targetCols) + "×" + Commons.I18n.formatNumber(root.targetRows)
              + (root.rendering ? "  •  " + strings.t("panel.status.rendering") : "")
            color: Commons.Color.popups.text
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
            anchors.verticalCenter: parent.verticalCenter
          }

          Text {
            visible: root.hudVisible
            textFormat: Text.PlainText
            text: strings.t("panel.canvas.hint")
            color: root.dimText
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
            anchors.verticalCenter: parent.verticalCenter
          }

          Button {
            text: strings.t("panel.canvas.fit")
            bordered: true
            foreground: Commons.Color.popups.text
            accent: Commons.Color.accent
            fontSize: Style.font.caption
            onClicked: root.resetView()
          }

          Button {
            text: root.hudVisible ? strings.t("panel.canvas.hideHud") : strings.t("panel.canvas.showHud")
            bordered: true
            foreground: Commons.Color.popups.text
            accent: Commons.Color.accent
            fontSize: Style.font.caption
            onClicked: root.hudVisible = !root.hudVisible
          }

          Button {
            text: strings.t("panel.canvas.close")
            bordered: true
            foreground: Commons.Color.popups.text
            accent: Commons.Color.urgent
            fontSize: Style.font.caption
            onClicked: root.close()
          }
        }
      }

      // Floating Control Dock (bottom center)
      Rectangle {
        id: dock
        visible: root.hudVisible
        anchors.bottom: parent.bottom
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottomMargin: Style.space(20)
        width: Math.min(parent.width - Style.space(40), Style.space(760))
        height: dockColumn.implicitHeight + Style.space(24)
        radius: Style.cornerRadius
        color: root.dockBg
        border.width: 1
        border.color: root.surfaceBorder

        // Prevent clicks on the dock from dragging the canvas underneath.
        MouseArea { anchors.fill: parent }

        Column {
          id: dockColumn
          anchors.fill: parent
          anchors.margins: Style.space(12)
          spacing: Style.space(10)

          // Dock header: Tabs + Choose Image + Label + Preview + Apply
          Row {
            width: parent.width
            spacing: Style.space(8)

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
              }
            }

            Button {
              id: chooseBtn
              text: strings.t("panel.source.choose")
              bordered: true
              foreground: Commons.Color.popups.text
              accent: Commons.Color.accent
              fontSize: Style.font.bodySmall
              onClicked: root.openFilePicker()
            }

            Text {
              textFormat: Text.PlainText
              text: root.imageLabel !== "" ? root.imageLabel : strings.t("panel.source.none")
              color: root.imageLabel !== "" ? Commons.Color.popups.text : root.dimText
              font.family: Style.font.family
              font.pixelSize: Style.font.bodySmall
              elide: Text.ElideMiddle
              width: Math.max(40, parent.width - tabGroup.implicitWidth - chooseBtn.implicitWidth - rightActions.implicitWidth - Style.space(24))
              anchors.verticalCenter: parent.verticalCenter
            }

            Row {
              id: rightActions
              spacing: Style.space(6)
              anchors.verticalCenter: parent.verticalCenter

              Button {
                text: strings.t("panel.action.preview")
                bordered: true
                enabled: root.imagePath !== "" && !root.busyAction
                foreground: Commons.Color.popups.text
                accent: Commons.Color.accent
                fontSize: Style.font.bodySmall
                onClicked: root.runPreview()
              }

              Button {
                text: strings.t("panel.action.apply")
                bordered: true
                selected: true
                enabled: root.imagePath !== "" && !root.busyAction
                foreground: Commons.Color.popups.text
                accent: Commons.Color.accent
                fontSize: Style.font.bodySmall
                onClicked: root.runApply()
              }
            }
          }

          // ---- EDIT TAB --------------------------------------------------
          Column {
            visible: root.activeTab === "create"
            width: parent.width
            spacing: Style.space(8)

            // Controls row: Mode, Dither, Crop, Invert, Tone toggle
            Flow {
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
              visible: root.showAdjust
              width: parent.width
              spacing: Style.space(6)

              Row {
                width: parent.width
                spacing: Style.space(12)

                // Brightness
                Row {
                  width: (parent.width - Style.space(24)) / 3
                  spacing: Style.space(6)
                  Text {
                    textFormat: Text.PlainText
                    text: strings.t("panel.adjust.brightness")
                    color: root.dimText
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    anchors.verticalCenter: parent.verticalCenter
                  }
                  PanelSlider {
                    bar: root.bar
                    width: Math.max(60, parent.width - Style.space(100))
                    minimum: 0.4
                    maximum: 2.0
                    step: 0.05
                    value: root.brightness
                    onMoved: function(v) {
                      root.brightness = v
                      root.scheduleRender()
                    }
                  }
                }

                // Contrast
                Row {
                  width: (parent.width - Style.space(24)) / 3
                  spacing: Style.space(6)
                  Text {
                    textFormat: Text.PlainText
                    text: strings.t("panel.adjust.contrast")
                    color: root.dimText
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    anchors.verticalCenter: parent.verticalCenter
                  }
                  PanelSlider {
                    bar: root.bar
                    width: Math.max(60, parent.width - Style.space(90))
                    minimum: 0.4
                    maximum: 2.0
                    step: 0.05
                    value: root.contrast
                    onMoved: function(v) {
                      root.contrast = v
                      root.scheduleRender()
                    }
                  }
                }

                // Gamma
                Row {
                  width: (parent.width - Style.space(24)) / 3
                  spacing: Style.space(6)
                  Text {
                    textFormat: Text.PlainText
                    text: strings.t("panel.adjust.gamma")
                    color: root.dimText
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    anchors.verticalCenter: parent.verticalCenter
                  }
                  PanelSlider {
                    bar: root.bar
                    width: Math.max(60, parent.width - Style.space(82))
                    minimum: 0.4
                    maximum: 2.0
                    step: 0.05
                    value: root.gammaVal
                    onMoved: function(v) {
                      root.gammaVal = v
                      root.scheduleRender()
                    }
                  }
                }
              }

              Row {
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
          }

          // ---- GALLERY TAB -----------------------------------------------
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
                foreground: Commons.Color.popups.text
                accent: Commons.Color.accent
                font.pixelSize: Style.font.bodySmall
                onTextEdited: root.searchQuery = text
                Keys.onReturnPressed: root.runSearch()
                Keys.onEnterPressed: root.runSearch()
                Keys.onEscapePressed: stage.forceActiveFocus()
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
              height: Style.space(180)
              contentWidth: width
              contentHeight: galleryGrid.implicitHeight
              clip: true

              Grid {
                id: galleryGrid
                width: parent.width
                columns: 3
                columnSpacing: Style.space(6)
                rowSpacing: Style.space(6)

                Repeater {
                  model: root.searchItems.length > 0 ? root.searchItems : root.presetItems
                  delegate: Rectangle {
                    required property var modelData
                    width: (galleryGrid.width - Style.space(12)) / 3
                    height: Style.space(34)
                    radius: Style.cornerRadius
                    color: itemMouse.containsMouse ? root.surfaceBorder : root.surfaceBg

                    Row {
                      anchors.fill: parent
                      anchors.leftMargin: Style.space(8)
                      anchors.rightMargin: Style.space(8)
                      spacing: Style.space(6)

                      Text {
                        textFormat: Text.PlainText
                        text: String(modelData.title || "")
                        color: Commons.Color.popups.text
                        font.family: Style.font.family
                        font.pixelSize: Style.font.caption
                        elide: Text.ElideRight
                        width: parent.width - catTag.implicitWidth - Style.space(6)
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

          // ---- HISTORY TAB -----------------------------------------------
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
              height: Style.space(170)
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
                    height: Style.space(44)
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
              fontSize: Style.font.caption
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
  }
}
