import Quickshell
import Quickshell.Io
import Quickshell.Wayland
import QtQuick
import qs.Commons
import qs.Ui

// Quick entry over the screen. `omatodo quick --serve` does the work: every key goes to it as a
// JSON line and it answers with the whole card (text, colors, the line under it, the keys), so
// this file only draws. Keyboard only. install.sh fills in @OMATODO@.
Item {
  id: root

  readonly property string binary: "@OMATODO@"
  property var shell: null
  property var manifest: null

  property bool opened: false
  // The last card omatodo sent, or null before the first one.
  property var card: null
  property bool failed: false
  // The running `quick --serve`, one per opening; an earlier one may still be sending a to-do.
  property var serve: null
  property var processes: []

  Component.onDestruction: {
    answerTimer.stop()
    var list = root.processes.slice()
    root.processes = []
    for (var i = 0; i < list.length; i++) {
      if (list[i] && list[i].running) list[i].running = false
    }
  }

  readonly property color background: Color.menu.background
  readonly property color foreground: Color.menu.text
  readonly property color accent: Color.menu.selectedText
  readonly property var borderSpec: Border.surfaceSpec("menu", "border", Color.menu.border, Math.max(1, Style.space(2)))
  readonly property string fontFamily: Style.font.menuFamily
  readonly property int fontSize: Style.font.heading
  readonly property int lineHeight: Math.ceil(metrics.height)

  function open(payloadJson) {
    if (root.opened) {
      // Summoned again while open (the key twice, the bar): keep what is typed.
      Qt.callLater(function() { keyCatcher.forceActiveFocus() })
      return
    }
    root.card = null
    root.failed = false
    root.opened = true
    root.serve = serveProcess.createObject(root)
    root.processes.push(root.serve)
    root.serve.running = true
    answerTimer.restart()
    Qt.callLater(function() { keyCatcher.forceActiveFocus() })
  }

  // The shell hides the overlay (and calls this) on dismiss and on toggle.
  function close() {
    root.opened = false
    answerTimer.stop()
    // The end of its input ends an unfinished session; a saved one ends by itself.
    var proc = root.serve
    if (proc && proc.running && !(root.card && root.card.done)) {
      proc.stdinEnabled = false
      proc.startKillTimer()
    }
    root.serve = null
  }

  function dismiss() {
    root.close()
    if (root.shell && typeof root.shell.hide === "function")
      root.shell.hide((root.manifest && root.manifest.id) || "omatodo")
  }

  // The card on screen, for `omarchy-shell shell call omatodo cardJson` (end-to-end checks).
  function cardJson() {
    return JSON.stringify({ opened: root.opened, failed: root.failed, card: root.card })
  }

  function send(message) {
    if (root.serve && root.serve.running) root.serve.write(JSON.stringify(message) + "\n")
  }

  function columns() {
    return Math.max(10, Math.floor(content.width / Math.max(1, metrics.averageCharacterWidth)) - 3)
  }

  function received(line, process) {
    if (process !== root.serve) return
    var next = null
    try { next = JSON.parse(line) } catch (e) { return }
    var first = root.card === null
    root.card = next
    // A slow first answer still counts.
    root.failed = false
    answerTimer.stop()
    if (first) root.send({ width: root.columns() })
    if (next.done) root.dismiss()
  }

  function ended(process) {
    var idx = root.processes.indexOf(process)
    if (idx !== -1) root.processes.splice(idx, 1)
    if (process === root.serve && root.opened && !(root.card && root.card.done)) root.failed = true
    process.destroy()
  }

  // The key omatodo understands for a Qt key, or "" for one it doesn't.
  function keyName(event) {
    switch (event.key) {
      case Qt.Key_Return: case Qt.Key_Enter: return "Enter"
      case Qt.Key_Escape: return "Esc"
      case Qt.Key_Tab: return "Tab"
      case Qt.Key_Backtab: return "BackTab"
      case Qt.Key_Backspace: return "Backspace"
      case Qt.Key_Delete: return "Delete"
      case Qt.Key_Left: return "Left"
      case Qt.Key_Right: return "Right"
      case Qt.Key_Up: return "Up"
      case Qt.Key_Down: return "Down"
      case Qt.Key_Home: return "Home"
      case Qt.Key_End: return "End"
    }
    var ctrl = (event.modifiers & Qt.ControlModifier) !== 0
    // With Ctrl held, event.text is a control character: the letter comes from the key.
    if (ctrl && event.key >= Qt.Key_A && event.key <= Qt.Key_Z) return "char:" + String.fromCharCode(event.key + 32)
    if (event.text && event.text.length > 0 && event.text.charCodeAt(0) >= 32 && event.text.charCodeAt(0) !== 127)
      return "char:" + event.text
    return ""
  }

  function pressed(event) {
    event.accepted = true
    if (root.failed || !root.card) {
      if (event.key === Qt.Key_Escape) root.dismiss()
      return
    }
    var name = root.keyName(event)
    if (!name) return
    var message = {
      key: name.indexOf("char:") === 0 ? "char" : name,
      ctrl: (event.modifiers & Qt.ControlModifier) !== 0,
      alt: (event.modifiers & Qt.AltModifier) !== 0,
      shift: (event.modifiers & Qt.ShiftModifier) !== 0
    }
    if (message.key === "char") message.text = name.slice(5)
    root.send(message)
  }

  Component {
    id: serveProcess
    Process {
      id: process
      command: ["sh", "-c", "exec \"$0\" quick --serve", root.binary]
      stdinEnabled: true
      function startKillTimer() { killTimer.restart() }
      Timer {
        id: killTimer
        interval: 5000
        repeat: false
        onTriggered: if (process.running) process.running = false
      }
      stdout: SplitParser {
        onRead: function(line) { root.received(line, process) }
      }
      onExited: root.ended(process)
    }
  }

  // No first card soon after opening: omatodo is missing or stuck.
  Timer {
    id: answerTimer
    interval: 2000
    onTriggered: if (root.opened && !root.card) root.failed = true
  }

  FontMetrics {
    id: metrics
    font.family: root.fontFamily
    font.pixelSize: root.fontSize
  }

  PanelWindow {
    id: panel
    visible: root.opened
    anchors { top: true; bottom: true; left: true; right: true }
    color: "transparent"
    WlrLayershell.namespace: "omatodo-quick"
    WlrLayershell.layer: WlrLayer.Overlay
    WlrLayershell.keyboardFocus: WlrKeyboardFocus.Exclusive
    exclusionMode: ExclusionMode.Ignore

    Rectangle {
      anchors.fill: parent
      color: Color.menu.scrim
    }

    BorderSurface {
      id: frame
      width: Math.min(Style.space(560), panel.width - Style.gapsOut * 2)
      height: column.implicitHeight + frame.contentTopInset + frame.contentBottomInset
      radius: Style.cornerRadius
      anchors.centerIn: parent
      color: root.background
      borderSpec: root.borderSpec
      padding: Style.spacing.panelPadding

      Item {
        id: keyCatcher
        anchors.fill: parent
        focus: true
        Keys.priority: Keys.BeforeItem
        Keys.onPressed: function(event) { root.pressed(event) }
      }

      Item {
        id: content
        anchors.fill: parent
        anchors.topMargin: frame.contentTopInset
        anchors.rightMargin: frame.contentRightInset
        anchors.bottomMargin: frame.contentBottomInset
        anchors.leftMargin: frame.contentLeftInset
        onWidthChanged: if (root.card) root.send({ width: root.columns() })

        Column {
          id: column
          width: parent.width
          spacing: Math.round(root.lineHeight / 4)

          Text {
            text: root.card ? root.card.title : "New to-do"
            textFormat: Text.PlainText
            color: root.accent
            font.family: root.fontFamily
            font.pixelSize: root.fontSize
            font.bold: true
          }

          // The typed line: › and the colored pieces, scrolled so the cursor stays in view.
          Item {
            width: parent.width
            height: root.lineHeight
            visible: !root.failed

            Text {
              id: prompt
              text: "› "
              color: root.accent
              font.family: root.fontFamily
              font.pixelSize: root.fontSize
            }

            Item {
              id: field
              anchors.left: prompt.right
              anchors.right: parent.right
              height: parent.height
              clip: true
              readonly property real cursorX: root.card ? metrics.advanceWidth(root.card.text.substring(0, root.card.cursor)) : 0

              Row {
                id: pieces
                x: Math.min(0, field.width - field.cursorX - 2)
                Repeater {
                  model: root.card ? root.card.pieces : []
                  Text {
                    text: modelData.text
                    textFormat: Text.PlainText
                    color: modelData.color || root.foreground
                    font.family: root.fontFamily
                    font.pixelSize: root.fontSize
                    font.bold: modelData.bold
                  }
                }
              }

              Rectangle {
                x: pieces.x + field.cursorX
                width: Math.max(2, Style.space(2))
                height: root.lineHeight
                color: root.foreground
              }
            }
          }

          // What the line means, the names a marker can take, the legend, or the question.
          Repeater {
            model: root.card && !root.failed ? root.card.lines : []
            Row {
              x: prompt.width
              Repeater {
                model: modelData
                Text {
                  text: modelData.text
                  textFormat: Text.PlainText
                  color: modelData.color || root.foreground
                  font.family: root.fontFamily
                  font.pixelSize: root.fontSize
                  font.bold: modelData.bold
                }
              }
            }
          }

          Text {
            x: prompt.width
            text: root.failed ? "omatodo isn't answering · Esc closes" : (root.card ? root.card.keys : "")
            textFormat: Text.PlainText
            color: root.foreground
            opacity: root.failed ? 1 : 0.58
            font.family: root.fontFamily
            font.pixelSize: root.fontSize
          }
        }
      }
    }
  }
}
