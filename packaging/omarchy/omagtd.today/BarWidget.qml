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
    command: [root.binary, "bar"]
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
    // If it ever stops (or omagtd is missing), try again in a while.
    onExited: restart.start()
  }

  Timer {
    id: restart
    interval: 5000
    onTriggered: feed.running = true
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
