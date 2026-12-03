import QtQuick
import Quickshell.Io
import qs.Ui

// Today from omatodo: `omatodo bar` prints a JSON line whenever Today changes, and this shows it.
// Left click opens omatodo, right click opens quick entry (the overlay next to this file). install.sh fills in @OMATODO@.
BarWidget {
  id: root

  readonly property string binary: "@OMATODO@"
  property string label: ""
  property string tip: ""
  property int backoffMs: 2000

  function shellQuote(s) {
    return "'" + s.replace(/'/g, "'\\''") + "'"
  }

  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  Process {
    id: feed
    // Through sh, so a missing omatodo is an ordinary exit: Quickshell never restarts a process
    // whose start failed. exec leaves just omatodo running.
    command: ["sh", "-c", "exec \"$0\" bar", root.binary]
    running: true
    stdout: SplitParser {
      onRead: function(line) {
        try {
          var state = JSON.parse(line)
          root.label = state.text || ""
          root.tip = state.tooltip || ""
          root.backoffMs = 2000
        } catch (e) {}
      }
    }
    onExited: {
      restartTimer.interval = root.backoffMs
      root.backoffMs = Math.min(root.backoffMs * 2, 60000)
      restartTimer.restart()
    }
  }

  // Only wakes up after `omatodo bar` exits (e.g. during an update or when omatodo is missing).
  Timer {
    id: restartTimer
    interval: 2000
    repeat: false
    onTriggered: if (!feed.running) feed.running = true
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: root.label
    tooltipText: root.tip
    hasVisualContent: root.label !== ""
    onPressed: function(b) {
      if (!root.bar) return
      var quoted = root.shellQuote(root.binary)
      if (b === Qt.RightButton) root.bar.run(quoted + " quick --open")
      else root.bar.run("omarchy-launch-or-focus-tui " + quoted)
    }
  }
}
