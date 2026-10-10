import QtQuick
import Quickshell.Io
import qs.Ui

// Today from omagtd: `omagtd bar` prints a JSON line whenever Today changes, and this shows it.
// Left click opens omagtd, right click opens quick entry. install.sh fills in @OMAGTD@.
BarWidget {
  id: root

  readonly property string binary: "@OMAGTD@"
  property string label: ""
  property string tip: ""

  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  Process {
    id: feed
    // Through sh, so a missing omagtd is an ordinary exit: Quickshell never restarts a process
    // whose start failed. exec leaves just omagtd running.
    command: ["sh", "-c", "exec \"$0\" bar", root.binary]
    running: true
    stdout: SplitParser {
      onRead: function(line) {
        try {
          var state = JSON.parse(line)
          root.label = state.text || ""
          root.tip = state.tooltip || ""
        } catch (e) {}
      }
    }
  }

  // Every 5 s: if it stopped (or omagtd was missing), start it again.
  Timer {
    interval: 5000
    repeat: true
    running: true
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
      if (b === Qt.RightButton) root.bar.run("omarchy-launch-tui --app-id=org.omarchy.omagtd-quick " + root.binary + " quick")
      else root.bar.run("omarchy-launch-or-focus-tui " + root.binary)
    }
  }
}
