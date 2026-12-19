import QtQuick
import qs.Commons
import qs.Commons as Commons

// One round item of the radial menu.
Item {
  id: b

  property string glyph: ""
  property string imageSource: ""
  property string letter: ""
  property string title: ""
  property string badge: ""
  property bool selected: false
  property bool danger: false
  property bool current: false
  property real size: Style.space(72)
  // 0..1: grows out of the menu centre while this goes up.
  property real appear: 0

  readonly property color base: Commons.Color.menu.background
  readonly property color fg: Commons.Color.menu.text
  readonly property color hot: danger ? Commons.Color.urgent : Commons.Color.accent

  width: size
  height: size
  opacity: appear
  scale: (0.55 + 0.45 * appear) * (selected ? 1.2 : 1.0)
  Behavior on scale { NumberAnimation { duration: Style.duration(130); easing.type: Easing.OutCubic } }

  // Soft glow under the selected bubble.
  Rectangle {
    anchors.centerIn: parent
    width: parent.width * 1.5
    height: width
    radius: width / 2
    color: Qt.alpha(b.hot, 0.28)
    opacity: b.selected ? 1 : 0
    Behavior on opacity { NumberAnimation { duration: Style.duration(140); easing.type: Easing.OutCubic } }
  }

  Rectangle {
    id: disc
    anchors.fill: parent
    radius: width / 2
    color: b.selected ? b.hot : Qt.alpha(b.base, 0.94)
    border.width: b.current ? 2 : 1
    border.color: b.selected ? Qt.alpha(b.fg, 0.5) : (b.current ? b.hot : Qt.alpha(b.fg, 0.22))
    Behavior on color { ColorAnimation { duration: Style.duration(120) } }
  }

  Image {
    visible: b.imageSource !== ""
    anchors.centerIn: parent
    width: parent.width * 0.56
    height: width
    source: b.imageSource
    sourceSize.width: width * 2
    sourceSize.height: width * 2
    fillMode: Image.PreserveAspectFit
    smooth: true
  }

  Text {
    visible: b.imageSource === ""
    anchors.centerIn: parent
    textFormat: Text.PlainText
    text: b.glyph !== "" ? b.glyph : b.letter
    color: b.selected ? Commons.Color.background : b.fg
    font.family: Style.font.family
    font.pixelSize: b.glyph !== "" && b.glyph.length > 1 ? Math.round(b.size * 0.42) : Math.round(b.size * 0.4)
    font.bold: b.glyph === "" 
  }

  // Window count on a workspace bubble.
  Rectangle {
    visible: b.badge !== ""
    width: Math.max(height, badgeText.implicitWidth + Style.space(8))
    height: Style.space(18)
    radius: height / 2
    anchors.right: parent.right
    anchors.top: parent.top
    anchors.rightMargin: -Style.space(2)
    anchors.topMargin: -Style.space(2)
    color: b.hot
    Text {
      id: badgeText
      anchors.centerIn: parent
      textFormat: Text.PlainText
      text: b.badge
      color: Commons.Color.background
      font.family: Style.font.family
      font.pixelSize: Style.font.caption
      font.bold: true
    }
  }

  // Name of the selected item.
  Rectangle {
    id: pill
    visible: b.title !== ""
    opacity: b.selected ? 1 : 0
    anchors.horizontalCenter: parent.horizontalCenter
    anchors.top: parent.bottom
    anchors.topMargin: Style.space(10)
    width: pillText.implicitWidth + Style.space(22)
    height: pillText.implicitHeight + Style.space(10)
    radius: height / 2
    color: Qt.alpha(b.base, 0.96)
    border.width: 1
    border.color: Qt.alpha(b.hot, 0.8)
    Behavior on opacity { NumberAnimation { duration: Style.duration(120); easing.type: Easing.OutCubic } }
    Text {
      id: pillText
      anchors.centerIn: parent
      textFormat: Text.PlainText
      text: b.title
      color: b.fg
      font.family: Style.font.family
      font.pixelSize: Style.font.body
      font.bold: true
    }
  }
}
