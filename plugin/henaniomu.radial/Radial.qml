import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Hyprland
import Quickshell.Wayland
import qs.Commons
import qs.Commons as Commons
import qs.Ui

// Radial menus opened from a mouse button: hold the button, flick towards an
// item, release to run it. Driven through `omarchy-shell shell summon
// henaniomu.radial '{"cmd":"open","menu":"actions"}'` (see hwd), then
// {"cmd":"commit"} when the button is released, or {"cmd":"cancel"}.
Item {
  id: root

  property var shell: null
  property var manifest: null
  readonly property string pluginId: (manifest && manifest.id) || "henaniomu.radial"
  readonly property string dir: Quickshell.env("HOME") + "/.config/omarchy/plugins/henaniomu.radial"

  // Window mapped / content visible (the latter fades before the former goes).
  property bool opened: false
  property bool presented: false
  property bool ready: false
  property bool abortOnReady: false

  property var menus: ({})
  property string menuName: ""
  property string title: ""
  property var outer: []
  property var inner: []

  // Cursor at open: global layout coordinates and window coordinates.
  property real gx: 0
  property real gy: 0
  property real ox: 0
  property real oy: 0
  property real px: 0
  property real py: 0

  property int hover: -1
  property int hoverRing: 0

  property bool confirming: false
  property var pending: null

  readonly property bool twoRings: inner.length > 0
  readonly property real dead: Style.space(46)
  readonly property real ringOnly: Style.space(132)
  readonly property real ringInner: Style.space(92)
  readonly property real ringOuter: Style.space(196)
  readonly property real bubble: Style.space(72)
  readonly property real bubbleSmall: Style.space(60)

  // The menu is drawn around the cursor but kept fully on screen; direction is
  // always measured from where the cursor was.
  readonly property real extent: (twoRings ? ringOuter : ringOnly) + bubble + Style.space(48)
  readonly property real cx: Math.max(extent, Math.min(win.width - extent, ox))
  readonly property real cy: Math.max(extent, Math.min(win.height - extent, oy))

  // Vibration waveforms for this opening; the daemon sends them (empty string = none).
  property string tickWave: "sharp_state_change"
  property string chooseWave: "completed"

  function open(payloadJson) {
    var p = {}
    try { p = JSON.parse(payloadJson || "{}") } catch (e) {}
    var cmd = p.cmd || "open"
    if (cmd === "commit") { commit(); return }
    if (cmd === "cancel") { cancel(); return }
    // Test hook: pretend the pointer sits dx/dy away from where the menu opened.
    if (cmd === "point") { px = ox + (p.dx || 0); py = oy + (p.dy || 0); updateHover(); return }
    tickWave = p.tick !== undefined ? String(p.tick) : (menus.tick || "sharp_state_change")
    chooseWave = p.choose !== undefined ? String(p.choose) : (menus.choose || "completed")
    begin(p.menu || "actions")
  }

  function close() {
    opened = false
    presented = false
  }

  // Put the cursor back where it was when the menu opened.
  function restoreCursor() {
    if (!ready) return
    Quickshell.execDetached(["hyprctl", "dispatch",
      "hl.dsp.cursor.move({ x = " + Math.round(gx) + ", y = " + Math.round(gy) + " })"])
  }

  function dismiss() {
    holdGuard.stop()
    presented = false
    confirming = false
    confirmTimer.stop()
    closeTimer.restart()
  }

  function toggle() {
    if (opened) dismiss()
    else begin("actions")
  }

  function readMenus() {
    try { menus = JSON.parse(menusFile.text() || "{}") } catch (e) { menus = ({}) }
  }

  function glyphOf(code) {
    var n = parseInt(code, 16)
    return isNaN(n) ? "" : String.fromCodePoint(n)
  }

  function begin(name) {
    closeTimer.stop()
    readMenus()
    var m = menus[name]
    if (!m || (!m.items && m.type !== "switcher")) {
      console.warn("radial: unknown menu", name)
      return
    }
    menuName = name
    title = m.title || ""
    ready = false
    abortOnReady = false
    confirming = false
    pending = null
    hover = -1
    hoverRing = 0
    inner = []
    outer = []
    probe.command = ["sh", "-c",
      "hyprctl cursorpos; " + (m.type === "switcher"
        ? "hyprctl -j clients | jq -c .; hyprctl -j workspaces | jq -c .; hyprctl -j activeworkspace | jq -c ."
        : "")]
    probe.running = true
  }

  function gotProbe(text) {
    var lines = text.split("\n")
    var xy = (lines[0] || "").split(",")
    gx = parseFloat(xy[0]) || 0
    gy = parseFloat(xy[1]) || 0
    var mon = Hyprland.focusedMonitor
    ox = gx - (mon ? mon.x : 0)
    oy = gy - (mon ? mon.y : 0)
    px = ox
    py = oy

    var m = menus[menuName]
    if (m.type === "switcher") buildSwitcher(m, lines)
    else buildItems(m)

    ready = true
    if (abortOnReady) { dismiss(); return }
    opened = true
    presented = true
    holdGuard.restart()
  }

  function buildItems(m) {
    var out = []
    for (var i = 0; i < m.items.length; i++) {
      var it = m.items[i]
      out.push({
        title: it.label || "",
        glyph: glyphOf(it.icon),
        exec: it.exec || [],
        confirm: it.confirm === true,
        danger: it.danger === true,
        confirmText: it.confirmText || it.label || ""
      })
    }
    outer = out
  }

  function shortTitle(s) {
    s = (s || "").replace(/\s+/g, " ").trim()
    return s.length > 28 ? s.slice(0, 27) + "…" : s
  }

  function buildSwitcher(m, lines) {
    var clients = [], workspaces = [], active = { id: 1 }
    try { clients = JSON.parse(lines[1] || "[]") } catch (e) {}
    try { workspaces = JSON.parse(lines[2] || "[]") } catch (e) {}
    try { active = JSON.parse(lines[3] || "{\"id\":1}") } catch (e) {}

    // Each monitor owns a block of ten workspaces (11-20 on the second one).
    var block = Math.floor((active.id - 1) / 10) * 10
    var wsCount = m.workspaces || 5
    var ring = []
    for (var s = 1; s <= wsCount; s++) {
      var id = block + s, n = 0
      for (var w = 0; w < workspaces.length; w++) if (workspaces[w].id === id) n = workspaces[w].windows
      ring.push({
        title: "Desktop " + s,
        glyph: String(s),
        badge: n > 0 ? String(n) : "",
        current: id === active.id,
        exec: ["hyprctl", "dispatch", "hl.dsp.focus({ workspace = " + id + " })"]
      })
    }
    inner = ring

    // Most recently used windows first; the focused one is skipped.
    clients = clients.filter(function(c) { return c.mapped && !c.hidden && c.focusHistoryID > 0 })
    clients.sort(function(a, b) { return a.focusHistoryID - b.focusHistoryID })
    var apps = []
    var limit = m.apps || 8
    for (var i = 0; i < clients.length && apps.length < limit; i++) {
      var c = clients[i]
      var entry = DesktopEntries.heuristicLookup(c.class)
      var icon = Quickshell.iconPath((entry && entry.icon) || (c.class || "").toLowerCase(), true)
      apps.push({
        title: shortTitle(c.title) || c.class,
        imageSource: icon || "",
        letter: ((c.class || "?").charAt(0) || "?").toUpperCase(),
        exec: ["hyprctl", "dispatch", "hl.dsp.focus({ window = \"address:" + c.address + "\" })"]
      })
    }
    outer = apps
  }

  // ---- selection ----
  function sectorOf(n, dx, dy) {
    var a = Math.atan2(dy, dx) * 180 / Math.PI + 90
    if (a < 0) a += 360
    return Math.round(a / (360 / n)) % n
  }

  function updateHover() {
    if (!ready || confirming) return
    var dx = px - ox, dy = py - oy
    var d = Math.sqrt(dx * dx + dy * dy)
    var ring = 0, idx = -1
    if (d > dead) {
      if (twoRings) {
        if (outer.length === 0 || d < (ringInner + ringOuter) / 2) { ring = 1; idx = sectorOf(inner.length, dx, dy) }
        else { ring = 2; idx = sectorOf(outer.length, dx, dy) }
      } else if (outer.length > 0) {
        ring = 2
        idx = sectorOf(outer.length, dx, dy)
      }
    }
    if (ring !== hoverRing || idx !== hover) {
      hoverRing = ring
      hover = idx
      if (idx >= 0) haptic(tickWave)
    }
  }

  function hoverItem() {
    if (hover < 0) return null
    return hoverRing === 1 ? inner[hover] : outer[hover]
  }

  function haptic(wave) {
    if (!wave) return
    Quickshell.execDetached(["hwd", "play", wave])
  }

  // ---- finishing ----
  function cancel() {
    if (!opened && !ready) { abortOnReady = true; return }
    restoreCursor()
    dismiss()
  }

  function commit() {
    if (!ready) { abortOnReady = true; return }
    if (!opened || confirming) return
    var item = hoverItem()
    if (!item) { restoreCursor(); dismiss(); return }
    if (item.confirm) {
      restoreCursor()
      pending = item
      confirming = true
      confirmTimer.restart()
      haptic(tickWave)
      return
    }
    run(item)
  }

  function confirmYes() {
    var item = pending
    confirming = false
    confirmTimer.stop()
    if (item) run(item)
  }

  function run(item) {
    haptic(chooseWave)
    // Put the cursor back first: after the flick it is far from where it was.
    // The action follows once the pointer has settled, so that focus follows
    // the original window and not whatever was in between.
    restoreCursor()
    runTimer.item = item
    runTimer.restart()
    dismiss()
  }

  Timer {
    id: runTimer
    property var item: null
    interval: 70
    onTriggered: if (item && item.exec && item.exec.length) Quickshell.execDetached(item.exec)
  }

  Timer {
    id: closeTimer
    interval: 170
    onTriggered: {
      root.opened = false
      if (root.shell && typeof root.shell.hide === "function") root.shell.hide(root.pluginId)
    }
  }

  // If the "released" signal is ever lost, do not leave the menu on screen.
  Timer {
    id: holdGuard
    interval: 20000
    onTriggered: if (!root.confirming) root.cancel()
  }

  Timer {
    id: confirmTimer
    interval: 5000
    onTriggered: root.cancel()
  }

  FileView {
    id: menusFile
    path: root.dir + "/menus.json"
    blockLoading: true
    watchChanges: true
    onFileChanged: reload()
  }

  Process {
    id: probe
    stdout: StdioCollector {
      onStreamFinished: root.gotProbe(text)
    }
  }

  // ---- view ----
  OverlayWindow {
    id: win
    shown: root.opened
    shownKeyboardFocus: root.confirming ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None
    WlrLayershell.namespace: "omarchy-radial"

    Item {
      id: stage
      anchors.fill: parent
      opacity: root.presented ? 1 : 0
      Behavior on opacity { NumberAnimation { duration: Style.duration(root.presented ? 150 : 110); easing.type: Easing.OutCubic } }

      // Dim the screen, a little more under the menu.
      Rectangle {
        anchors.fill: parent
        color: Qt.alpha(Commons.Color.menu.scrim, 0.5)
      }

      MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onPositionChanged: function(m) {
          root.px = m.x
          root.py = m.y
          root.updateHover()
        }
        onClicked: if (root.confirming) root.cancel()
      }

      Keys.onEscapePressed: root.cancel()
      focus: true

      // Backdrop disc and guide rings.
      Item {
        x: root.cx
        y: root.cy
        visible: !root.confirming

        Rectangle {
          readonly property real r: (root.twoRings ? root.ringOuter : root.ringOnly) + root.bubble * 0.75
          x: -r
          y: -r
          width: r * 2
          height: r * 2
          radius: r
          color: Qt.alpha(Commons.Color.menu.background, 0.55)
          border.width: 1
          border.color: Qt.alpha(Commons.Color.menu.text, 0.12)
          scale: root.presented ? 1 : 0.9
          Behavior on scale { NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic } }
        }

        Rectangle {
          visible: root.twoRings
          x: -root.ringInner - root.bubbleSmall * 0.85
          y: x
          width: -x * 2
          height: width
          radius: width / 2
          color: "transparent"
          border.width: 1
          border.color: Qt.alpha(Commons.Color.menu.text, 0.1)
        }

        // Centre hub with the title and a dot that follows the cursor.
        Rectangle {
          x: -root.dead
          y: -root.dead
          width: root.dead * 2
          height: width
          radius: root.dead
          color: Qt.alpha(Commons.Color.menu.background, 0.9)
          border.width: 1
          border.color: root.hover >= 0 ? Qt.alpha(Commons.Color.accent, 0.8) : Qt.alpha(Commons.Color.menu.text, 0.25)
          Behavior on border.color { ColorAnimation { duration: Style.duration(120) } }
          Text {
            anchors.centerIn: parent
            width: parent.width - Style.space(10)
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideRight
            textFormat: Text.PlainText
            text: root.title
            color: Qt.alpha(Commons.Color.menu.text, 0.7)
            font.family: Style.font.family
            font.pixelSize: Style.font.bodySmall
          }
        }
        Rectangle {
          readonly property real dx: root.px - root.ox
          readonly property real dy: root.py - root.oy
          readonly property real len: Math.sqrt(dx * dx + dy * dy)
          readonly property real lim: root.dead * 0.86
          readonly property real k: len > lim ? lim / len : 1
          width: Style.space(10)
          height: width
          radius: width / 2
          x: dx * k - width / 2
          y: dy * k - height / 2
          color: Commons.Color.accent
          opacity: root.ready ? 1 : 0
        }

        // Items.
        Repeater {
          model: root.inner
          delegate: Bubble {
            required property var modelData
            required property int index
            readonly property real ang: (-90 + index * 360 / root.inner.length) * Math.PI / 180
            readonly property real fly: Math.max(0, Math.min(1, appear))
            size: root.bubbleSmall
            glyph: modelData.glyph || ""
            badge: modelData.badge || ""
            current: modelData.current === true
            title: modelData.title || ""
            selected: root.hoverRing === 1 && root.hover === index
            x: Math.cos(ang) * root.ringInner * fly - width / 2
            y: Math.sin(ang) * root.ringInner * fly - height / 2
            z: selected ? 2 : 1
            SequentialAnimation on appear {
              running: true
              PauseAnimation { duration: Style.duration(index * 20) }
              NumberAnimation { from: 0; to: 1; duration: Style.duration(230); easing.type: Easing.OutCubic }
            }
          }
        }

        Repeater {
          model: root.outer
          delegate: Bubble {
            required property var modelData
            required property int index
            readonly property real ang: (-90 + index * 360 / root.outer.length) * Math.PI / 180
            readonly property real fly: Math.max(0, Math.min(1, appear))
            readonly property real radius: root.twoRings ? root.ringOuter : root.ringOnly
            size: root.bubble
            glyph: modelData.glyph || ""
            imageSource: modelData.imageSource || ""
            letter: modelData.letter || ""
            danger: modelData.danger === true
            title: modelData.title || ""
            selected: root.hoverRing === 2 && root.hover === index
            x: Math.cos(ang) * radius * fly - width / 2
            y: Math.sin(ang) * radius * fly - height / 2
            z: selected ? 2 : 1
            SequentialAnimation on appear {
              running: true
              PauseAnimation { duration: Style.duration(60 + index * 22) }
              NumberAnimation { from: 0; to: 1; duration: Style.duration(240); easing.type: Easing.OutCubic }
            }
          }
        }
      }

      // Confirmation card for dangerous actions: needs a deliberate click.
      Item {
        id: confirmCard
        visible: root.confirming
        x: root.cx - width / 2
        y: root.cy - height / 2
        width: Style.space(340)
        height: Style.space(170)
        scale: root.confirming ? 1 : 0.96
        opacity: root.confirming ? 1 : 0
        Behavior on scale { NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic } }
        Behavior on opacity { NumberAnimation { duration: Style.duration(150); easing.type: Easing.OutCubic } }

        MouseArea { anchors.fill: parent }   // swallow clicks on the card

        Rectangle {
          anchors.fill: parent
          radius: Style.cornerRadius
          color: Commons.Color.menu.background
          border.width: 2
          border.color: Commons.Color.urgent
        }

        Column {
          anchors.top: parent.top
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.margins: Style.space(18)
          spacing: Style.space(6)
          Text {
            width: parent.width
            textFormat: Text.PlainText
            text: root.pending ? root.pending.confirmText : ""
            color: Commons.Color.menu.text
            font.family: Style.font.family
            font.pixelSize: Style.font.title
            font.bold: true
            wrapMode: Text.WordWrap
          }
          Text {
            width: parent.width
            textFormat: Text.PlainText
            text: "Click to confirm. Nothing happens if you do not answer."
            color: Qt.alpha(Commons.Color.menu.text, 0.65)
            font.family: Style.font.family
            font.pixelSize: Style.font.bodySmall
            wrapMode: Text.WordWrap
          }
        }

        Row {
          anchors.bottom: parent.bottom
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.margins: Style.space(18)
          anchors.bottomMargin: Style.space(26)
          spacing: Style.space(12)

          Rectangle {
            width: (parent.width - parent.spacing) / 2
            height: Style.space(40)
            radius: height / 2
            color: noArea.containsMouse ? Qt.alpha(Commons.Color.menu.text, 0.18) : Qt.alpha(Commons.Color.menu.text, 0.08)
            border.width: 1
            border.color: Qt.alpha(Commons.Color.menu.text, 0.3)
            Behavior on color { ColorAnimation { duration: Style.duration(100) } }
            Text {
              anchors.centerIn: parent
              textFormat: Text.PlainText
              text: "Cancel"
              color: Commons.Color.menu.text
              font.family: Style.font.family
              font.pixelSize: Style.font.body
              font.bold: true
            }
            MouseArea { id: noArea; anchors.fill: parent; hoverEnabled: true; onClicked: root.cancel() }
          }

          Rectangle {
            width: (parent.width - parent.spacing) / 2
            height: Style.space(40)
            radius: height / 2
            color: yesArea.containsMouse ? Qt.lighter(Commons.Color.urgent, 1.15) : Commons.Color.urgent
            Behavior on color { ColorAnimation { duration: Style.duration(100) } }
            Text {
              anchors.centerIn: parent
              textFormat: Text.PlainText
              text: "Yes, close it"
              color: Commons.Color.background
              font.family: Style.font.family
              font.pixelSize: Style.font.body
              font.bold: true
            }
            MouseArea { id: yesArea; anchors.fill: parent; hoverEnabled: true; onClicked: root.confirmYes() }
          }
        }

        // Time left before the action is called off.
        Rectangle {
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.bottom: parent.bottom
          anchors.margins: Style.space(18)
          height: Style.space(4)
          radius: height / 2
          color: Qt.alpha(Commons.Color.menu.text, 0.12)
          Rectangle {
            height: parent.height
            radius: height / 2
            color: Commons.Color.urgent
            width: parent.width
            NumberAnimation on width {
              running: root.confirming
              from: confirmCard.width - Style.space(36)
              to: 0
              duration: confirmTimer.interval
            }
          }
        }
      }
    }
  }
}
