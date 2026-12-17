import QtQuick
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui

BarWidget {
  id: root
  moduleName: "cfarfan.rog"

  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  property bool popupOpen: false
  property int lastPopupSeq: -1
  property string activeTabId: "power" // power, lights, tuning, fans, oled, info
  property bool managingProfiles: false
  property int activeFanChannel: 0 // 0=CPU, 1=GPU

  property bool daemonOnline: false
  property string productName: "ASUS ROG"
  property string activeProfile: "default"
  property bool manualProfile: false
  property var profiles: ["default"]
  property var openWindows: []

  property string platformProfile: "balanced"
  property int batteryPct: -1
  property string batteryStatus: ""
  property int chargeLimit: 80
  property int kbdBrightness: 2
  property int kbdMaxBrightness: 3
  property int cpuTemp: -1
  property int gpuTemp: -1
  property int cpuFanRpm: -1
  property int gpuFanRpm: -1
  property bool pendingReboot: false

  // Armoury attributes
  property var armoury: ({})

  // Aura RGB
  property bool auraAvailable: false
  property string auraMode: "static"
  property string auraColor1: "#FF2A2A"
  property string auraColor2: "#00D4FF"
  property string auraSpeed: "normal"

  // Slash Lighting
  property bool slashAvailable: false
  property bool slashEnabled: true
  property string slashMode: "Flow"
  property int slashBrightness: 128
  property int slashInterval: 2

  // Fan curves
  property bool cpuCurveEnabled: false
  property var cpuCurvePoints: []
  property bool gpuCurveEnabled: false
  property var gpuCurvePoints: []

  // OLED Care (auto-detected via eDP EDID; hidden on non-OLED laptops)
  property bool oledAvailable: false
  property string oledPanelModel: ""
  property int oledRefreshHz: 0
  property var oledAvailableHz: []
  property int oledDimPct: 100
  property bool oledTargetMode: false
  property string barBackground: ""
  property string tempUnit: "c"

  // CPU-Z style System Info
  property var sysInfo: ({})

  readonly property var auraColors: [
    "#FF2A2A", "#FF6B00", "#FFD000", "#00E676",
    "#00D4FF", "#3D5AFE", "#B44CFF", "#FFFFFF"
  ]

  readonly property var auraModes: [
    { id: "static", label: "Static" },
    { id: "breathe", label: "Breathe" },
    { id: "cycle", label: "Cycle" },
    { id: "rainbow", label: "Rainbow" },
    { id: "strobe", label: "Strobe" }
  ]

  readonly property var slashModes: [
    "Static", "Bounce", "Slash", "Loading", "Flow", "Flux", "Spectrum", "Hazard"
  ]

  readonly property var fanPresets: [
    { id: "silent", label: "Silent" },
    { id: "balanced", label: "Balanced" },
    { id: "aggressive", label: "Turbo" },
    { id: "max", label: "Max" }
  ]

  function close() {
    popupOpen = false
    managingProfiles = false
  }

  function sanitize(text) {
    return String(text || "").replace(/[<>]/g, "")
  }

  function formatTemp(celsius) {
    var c = Number(celsius)
    if (root.tempUnit === "f") {
      return Commons.I18n.formatNumber(Math.round(c * 9 / 5 + 32)) + "°F"
    }
    return Commons.I18n.formatNumber(Math.round(c)) + "°C"
  }

  function armouryVal(key, fallback) {
    if (root.armoury && root.armoury[key] !== undefined && root.armoury[key] !== null) {
      return Number(root.armoury[key].value)
    }
    return fallback
  }

  function armouryMin(key, fallback) {
    if (root.armoury && root.armoury[key] && root.armoury[key].min !== null && root.armoury[key].min !== undefined) {
      return Number(root.armoury[key].min)
    }
    return fallback
  }

  function armouryMax(key, fallback) {
    if (root.armoury && root.armoury[key] && root.armoury[key].max !== null && root.armoury[key].max !== undefined) {
      return Number(root.armoury[key].max)
    }
    return fallback
  }

  function hasArmoury(key) {
    return !!(root.armoury && root.armoury[key])
  }

  function stepArmoury(key, delta, fallbackMin, fallbackMax) {
    var cur = root.armouryVal(key, fallbackMin)
    var lo = root.armouryMin(key, fallbackMin)
    var hi = root.armouryMax(key, fallbackMax)
    var next = Math.max(lo, Math.min(hi, cur + delta))
    root.runAction(["set-armoury", key, String(next)])
  }

  function setFanPoint(index, newPct) {
    var isCpu = root.activeFanChannel === 0
    var pts = isCpu ? root.cpuCurvePoints : root.gpuCurvePoints
    if (!Array.isArray(pts) || pts.length !== 8) return
    var clamped = Math.max(0, Math.min(100, Math.round(newPct / 5) * 5))
    var formatted = []
    for (var i = 0; i < 8; i++) {
      var t = Number(pts[i].temp)
      var p = Number(pts[i].pwm)
      if (i === index) {
        p = clamped
      }
      formatted.push(String(t) + ":" + String(p))
    }
    root.runAction(["set-fan-curve", isCpu ? "cpu" : "gpu", "custom", formatted.join(",")])
  }

  function stepFanPoint(index, deltaPct) {
    var isCpu = root.activeFanChannel === 0
    var pts = isCpu ? root.cpuCurvePoints : root.gpuCurvePoints
    if (!Array.isArray(pts) || pts.length !== 8) return
    root.setFanPoint(index, Number(pts[index].pwm) + deltaPct)
  }

  function applyResponse(raw) {
    var trimmed = String(raw || "").trim()
    if (!trimmed) return
    try {
      var parsed = JSON.parse(trimmed)
      if (!parsed || !parsed.status) return
      var st = parsed.status
      root.daemonOnline = true
      if (st.temp_unit === "f" || st.temp_unit === "c") {
        root.tempUnit = String(st.temp_unit)
      }
      if (st.popup_seq !== null && st.popup_seq !== undefined) {
        var seq = Number(st.popup_seq)
        if (root.lastPopupSeq >= 0 && seq !== root.lastPopupSeq) {
          root.popupOpen = !root.popupOpen
          if (!root.popupOpen) root.managingProfiles = false
          else root.refreshBarBackground()
        }
        root.lastPopupSeq = seq
      }
      root.productName = st.product_name ? String(st.product_name) : "ASUS ROG"
      root.activeProfile = st.active_profile ? String(st.active_profile) : "default"
      root.manualProfile = !!st.manual_profile
      root.profiles = Array.isArray(st.profiles) && st.profiles.length > 0 ? st.profiles : ["default"]
      root.openWindows = Array.isArray(st.open_windows) ? st.open_windows : []
      root.platformProfile = st.platform_profile ? String(st.platform_profile) : "balanced"
      root.batteryPct = (st.battery_pct !== null && st.battery_pct !== undefined) ? Number(st.battery_pct) : -1
      root.batteryStatus = st.battery_status ? String(st.battery_status) : ""
      root.chargeLimit = (st.charge_limit !== null && st.charge_limit !== undefined) ? Number(st.charge_limit) : 80
      root.kbdBrightness = (st.kbd_brightness !== null && st.kbd_brightness !== undefined) ? Number(st.kbd_brightness) : 0
      root.kbdMaxBrightness = (st.kbd_max_brightness !== null && st.kbd_max_brightness !== undefined) ? Number(st.kbd_max_brightness) : 3
      root.cpuTemp = (st.cpu_temp_c !== null && st.cpu_temp_c !== undefined) ? Number(st.cpu_temp_c) : -1
      root.gpuTemp = (st.gpu_temp_c !== null && st.gpu_temp_c !== undefined) ? Number(st.gpu_temp_c) : -1
      root.cpuFanRpm = (st.cpu_fan_rpm !== null && st.cpu_fan_rpm !== undefined) ? Number(st.cpu_fan_rpm) : -1
      root.gpuFanRpm = (st.gpu_fan_rpm !== null && st.gpu_fan_rpm !== undefined) ? Number(st.gpu_fan_rpm) : -1
      root.pendingReboot = !!st.pending_reboot
      root.armoury = st.armoury ? st.armoury : ({})

      if (st.aura) {
        root.auraAvailable = !!st.aura.available
        root.auraMode = st.aura.mode ? String(st.aura.mode) : "static"
        root.auraColor1 = st.aura.color1 ? String(st.aura.color1) : "#FF2A2A"
        root.auraColor2 = st.aura.color2 ? String(st.aura.color2) : "#00D4FF"
        root.auraSpeed = st.aura.speed ? String(st.aura.speed) : "normal"
      }

      if (st.slash) {
        root.slashAvailable = !!st.slash.available
        root.slashEnabled = !!st.slash.enabled
        root.slashMode = st.slash.mode ? String(st.slash.mode) : "Flow"
        root.slashBrightness = (st.slash.brightness !== null && st.slash.brightness !== undefined) ? Number(st.slash.brightness) : 128
        root.slashInterval = (st.slash.interval !== null && st.slash.interval !== undefined) ? Number(st.slash.interval) : 2
      }

      if (st.cpu_fan_curve) {
        root.cpuCurveEnabled = !!st.cpu_fan_curve.enabled
        root.cpuCurvePoints = Array.isArray(st.cpu_fan_curve.points) ? st.cpu_fan_curve.points : []
      }
      if (st.gpu_fan_curve) {
        root.gpuCurveEnabled = !!st.gpu_fan_curve.enabled
        root.gpuCurvePoints = Array.isArray(st.gpu_fan_curve.points) ? st.gpu_fan_curve.points : []
      }

      if (st.oled) {
        root.oledAvailable = !!st.oled.available
        root.oledPanelModel = st.oled.panel_model ? String(st.oled.panel_model) : ""
        root.oledRefreshHz = (st.oled.refresh_hz !== null && st.oled.refresh_hz !== undefined) ? Number(st.oled.refresh_hz) : 0
        root.oledAvailableHz = Array.isArray(st.oled.available_hz) ? st.oled.available_hz : []
        root.oledDimPct = (st.oled.dim_pct !== null && st.oled.dim_pct !== undefined) ? Number(st.oled.dim_pct) : 100
        root.oledTargetMode = !!st.oled.target_mode
        if (!root.oledAvailable && root.activeTabId === "oled") {
          root.activeTabId = "power"
        }
      }

      if (st.sysinfo) {
        root.sysInfo = st.sysinfo
      }
    } catch (e) {
      // Ignore transient parse errors
    }
  }

  function runAction(args) {
    if (actionProc.running) return
    actionProc.command = ["omarchy-rog"].concat(args)
    actionProc.running = true
  }

  Commons.Translations {
    id: strings
    directory: Qt.resolvedUrl("i18n")
  }

  Process {
    id: watchProc
    command: ["omarchy-rog", "watch"]
    running: true
    stdout: SplitParser {
      onRead: function(line) {
        root.applyResponse(line)
      }
    }
    onExited: function() {
      root.daemonOnline = false
      reconnectTimer.restart()
    }
  }

  Timer {
    id: reconnectTimer
    interval: 2500
    repeat: false
    onTriggered: watchProc.running = true
  }

  Process {
    id: actionProc
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: root.applyResponse(text)
    }
  }

  Process {
    id: barBgProc
    command: ["omarchy", "bar", "background"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: {
        var val = String(text || "").trim().toLowerCase()
        if (val === "glassy" || val === "none" || val === "opaque") {
          root.barBackground = val
        }
      }
    }
  }

  function refreshBarBackground() {
    if (!barBgProc.running) {
      barBgProc.running = true
    }
  }

  readonly property string perfShort: {
    if (root.platformProfile === "quiet") return "Q"
    if (root.platformProfile === "performance") return "P"
    return "B"
  }

  readonly property string barLabel: {
    if (!root.daemonOnline) return "\u{F0322}"
    if (root.cpuTemp >= 0) {
      return "\u{F0322} " + root.perfShort + " " + root.formatTemp(root.cpuTemp)
    }
    return "\u{F0322} " + root.perfShort
  }

  readonly property string tipText: {
    if (!root.daemonOnline) return strings.t("tooltip.disconnected")
    return strings.t("tooltip.connected")
      .arg(root.sanitize(root.productName))
      .arg(root.sanitize(root.platformProfile))
      .arg(root.sanitize(root.activeProfile))
  }

  WidgetButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    text: root.barLabel
    active: root.daemonOnline && root.platformProfile === "performance"
    tooltipText: root.tipText
    onPressed: function(mouseButton) {
      if (mouseButton === Qt.RightButton) {
        root.runAction(["next-perf"])
      } else {
        root.popupOpen = !root.popupOpen
        if (!root.popupOpen) {
          root.managingProfiles = false
        } else {
          root.runAction(["status"])
          root.refreshBarBackground()
        }
      }
    }
  }

  PopupCard {
    id: popup
    anchorItem: root
    bar: root.bar
    owner: root
    open: root.popupOpen
    contentWidth: popup.fittedContentWidth(
      Math.max(
        Style.space(360),
        headerTitle.implicitWidth
          + (headerTemps.visible ? (Style.space(24) + headerTemps.implicitWidth) : 0)
          + popup.padding * 2
          + Style.space(8)
      )
    )
    contentHeight: popup.fittedContentHeight(column.implicitHeight)

    Column {
      id: column
      width: parent.width
      spacing: Style.space(10)

      readonly property real labelWidth: Math.round(width * 0.38)
      readonly property real colGap: Style.space(8)
      readonly property real controlWidth: width - labelWidth - colGap
      readonly property real controlHeight: Style.space(26)
      readonly property real stepBtnWidth: Style.space(28)
      readonly property color subtleBorder: Qt.rgba(
        Commons.Color.popups.text.r,
        Commons.Color.popups.text.g,
        Commons.Color.popups.text.b,
        0.22
      )
      readonly property color hoverFill: Qt.rgba(
        Commons.Color.accent.r,
        Commons.Color.accent.g,
        Commons.Color.accent.b,
        0.25
      )
      readonly property color activeTabFill: Qt.rgba(
        Commons.Color.accent.r,
        Commons.Color.accent.g,
        Commons.Color.accent.b,
        0.35
      )

      // ================= MAIN VIEW =================
      Column {
        visible: !root.managingProfiles
        width: parent.width
        spacing: Style.space(9)

        // Header: Product name + live temps (auto-expands popup with guaranteed gap)
        Item {
          width: parent.width
          height: Math.max(headerTitle.implicitHeight, headerTemps.implicitHeight)

          Text {
            id: headerTitle
            anchors.left: parent.left
            anchors.right: headerTemps.visible ? headerTemps.left : parent.right
            anchors.rightMargin: headerTemps.visible ? Style.space(20) : 0
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            elide: Text.ElideRight
            text: root.daemonOnline ? root.productName : strings.t("title.disconnected")
            color: Commons.Color.popups.text
            font.family: Style.font.family
            font.pixelSize: Style.font.subtitle
            font.bold: true
          }

          Text {
            id: headerTemps
            visible: root.daemonOnline && (root.cpuTemp >= 0 || root.gpuTemp >= 0)
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            horizontalAlignment: Text.AlignRight
            textFormat: Text.PlainText
            text: {
              var parts = []
              if (root.cpuTemp >= 0) parts.push("CPU " + root.formatTemp(root.cpuTemp))
              if (root.gpuTemp >= 0) parts.push("GPU " + root.formatTemp(root.gpuTemp))
              return parts.join(" · ")
            }
            color: Commons.Color.popups.text
            opacity: 0.85
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
            font.bold: true

            MouseArea {
              anchors.fill: parent
              cursorShape: Qt.PointingHandCursor
              onClicked: root.runAction(["set-temp-unit", root.tempUnit === "f" ? "c" : "f"])
            }
          }
        }

        // Offline hint
        Text {
          visible: !root.daemonOnline
          width: parent.width
          textFormat: Text.PlainText
          wrapMode: Text.WordWrap
          text: strings.t("subtitle.disconnected")
          color: Commons.Color.popups.text
          opacity: 0.72
          font.family: Style.font.family
          font.pixelSize: Style.font.body
        }

        // Tabs: Power | Lights | Tuning | Fans (| OLED) | Info
        Row {
          id: tabBar
          visible: root.daemonOnline
          width: parent.width
          spacing: Style.space(4)

          readonly property var tabList: root.oledAvailable
            ? [
                { id: "power", label: strings.t("tab.power") },
                { id: "lights", label: strings.t("tab.lights") },
                { id: "tuning", label: strings.t("tab.tuning") },
                { id: "fans", label: strings.t("tab.fans") },
                { id: "oled", label: strings.t("tab.oled") },
                { id: "info", label: strings.t("tab.info") }
              ]
            : [
                { id: "power", label: strings.t("tab.power") },
                { id: "lights", label: strings.t("tab.lights") },
                { id: "tuning", label: strings.t("tab.tuning") },
                { id: "fans", label: strings.t("tab.fans") },
                { id: "info", label: strings.t("tab.info") }
              ]

          Repeater {
            model: tabBar.tabList

            Rectangle {
              required property var modelData
              readonly property bool isSel: root.activeTabId === modelData.id
              width: (tabBar.width - Style.space(4) * (tabBar.tabList.length - 1)) / tabBar.tabList.length
              height: Style.space(25)
              radius: Style.cornerRadius
              color: isSel ? column.activeTabFill : (tabMa.containsMouse ? column.hoverFill : "transparent")
              border.width: 1
              border.color: isSel ? Commons.Color.accent : column.subtleBorder

              Text {
                anchors.centerIn: parent
                textFormat: Text.PlainText
                text: modelData.label
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.caption
                font.bold: parent.isSel
              }

              MouseArea {
                id: tabMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.activeTabId = modelData.id
              }
            }
          }
        }

        // ==================== TAB 0: POWER ====================
        Column {
          visible: root.daemonOnline && root.activeTabId === "power"
          width: parent.width
          spacing: Style.space(8)

          // Live Fan RPM + Battery pill strip
          Rectangle {
            width: parent.width
            height: Style.space(26)
            radius: Style.cornerRadius
            color: Qt.rgba(Commons.Color.popups.text.r, Commons.Color.popups.text.g, Commons.Color.popups.text.b, 0.06)
            border.width: 1
            border.color: column.subtleBorder

            Text {
              anchors.centerIn: parent
              textFormat: Text.PlainText
              text: {
                var cpuRpm = root.cpuFanRpm >= 0 ? Commons.I18n.formatNumber(root.cpuFanRpm) : "-"
                var gpuRpm = root.gpuFanRpm >= 0 ? Commons.I18n.formatNumber(root.gpuFanRpm) : "-"
                var bat = root.batteryPct >= 0 ? (Commons.I18n.formatNumber(root.batteryPct) + "%") : "-"
                return "CPU " + cpuRpm + " RPM  ·  GPU " + gpuRpm + " RPM  ·  BAT " + bat
              }
              color: Commons.Color.popups.text
              opacity: 0.85
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
            }
          }

          // Profile selector row + manage gear
          Row {
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.profile")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Rectangle {
                width: column.controlWidth - column.stepBtnWidth - Style.space(4)
                height: column.controlHeight
                radius: Style.cornerRadius
                color: profArea.containsMouse ? column.hoverFill : "transparent"
                border.width: 1
                border.color: column.subtleBorder

                Text {
                  anchors.centerIn: parent
                  width: parent.width - Style.space(10)
                  horizontalAlignment: Text.AlignHCenter
                  elide: Text.ElideRight
                  textFormat: Text.PlainText
                  text: root.activeProfile + (root.manualProfile ? " (pin)" : "")
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.body
                }

                MouseArea {
                  id: profArea
                  anchors.fill: parent
                  hoverEnabled: true
                  acceptedButtons: Qt.LeftButton | Qt.RightButton
                  cursorShape: Qt.PointingHandCursor
                  onClicked: function(ev) {
                    if (ev.button === Qt.RightButton) {
                      root.runAction(["set-profile", "auto"])
                    } else if (root.profiles.length > 0) {
                      var idx = root.profiles.indexOf(root.activeProfile)
                      var next = root.profiles[(idx + 1) % root.profiles.length]
                      root.runAction(["set-profile", next])
                    }
                  }
                }
              }

              Rectangle {
                width: column.stepBtnWidth
                height: column.controlHeight
                radius: Style.cornerRadius
                color: gearArea.containsMouse ? column.hoverFill : "transparent"
                border.width: 1
                border.color: column.subtleBorder

                Text {
                  anchors.centerIn: parent
                  textFormat: Text.PlainText
                  text: "⚙"
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.body
                }

                MouseArea {
                  id: gearArea
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: {
                    root.runAction(["status"])
                    root.managingProfiles = true
                  }
                }
              }
            }
          }

          // Thermal profile: Quiet | Balanced | Perf
          Row {
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.thermal")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Repeater {
                model: [
                  { id: "quiet", label: strings.t("value.quiet") },
                  { id: "balanced", label: strings.t("value.balanced") },
                  { id: "performance", label: strings.t("value.performance") }
                ]

                Rectangle {
                  required property var modelData
                  width: (column.controlWidth - Style.space(8)) / 3
                  height: column.controlHeight
                  radius: Style.cornerRadius
                  color: root.platformProfile === modelData.id ? column.activeTabFill : (perfMa.containsMouse ? column.hoverFill : "transparent")
                  border.width: 1
                  border.color: root.platformProfile === modelData.id ? Commons.Color.accent : column.subtleBorder

                  Text {
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: modelData.label
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    font.bold: root.platformProfile === modelData.id
                  }

                  MouseArea {
                    id: perfMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runAction(["set-perf", modelData.id])
                  }
                }
              }
            }
          }

          // Battery Charge Limit: 60% | 80% | 100%
          Row {
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.chargeLimit")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Repeater {
                model: [60, 80, 100]

                Rectangle {
                  required property int modelData
                  width: (column.controlWidth - Style.space(8)) / 3
                  height: column.controlHeight
                  radius: Style.cornerRadius
                  color: root.chargeLimit === modelData ? column.activeTabFill : (chgMa.containsMouse ? column.hoverFill : "transparent")
                  border.width: 1
                  border.color: root.chargeLimit === modelData ? Commons.Color.accent : column.subtleBorder

                  Text {
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: Commons.I18n.formatNumber(modelData) + "%"
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    font.bold: root.chargeLimit === modelData
                  }

                  MouseArea {
                    id: chgMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runAction(["set-charge-limit", String(modelData)])
                  }
                }
              }
            }
          }

          // GPU Mode: Eco (dgpu_disable=1) | Std (mux=1,dgpu=0) | MUX (mux=0)
          Row {
            visible: root.hasArmoury("dgpu_disable") || root.hasArmoury("gpu_mux_mode")
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.gpuMode")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              // Eco
              Rectangle {
                property bool isSel: root.armouryVal("dgpu_disable", 0) === 1
                width: (column.controlWidth - Style.space(8)) / 3
                height: column.controlHeight
                radius: Style.cornerRadius
                color: isSel ? column.activeTabFill : (ecoMa.containsMouse ? column.hoverFill : "transparent")
                border.width: 1
                border.color: isSel ? Commons.Color.accent : column.subtleBorder
                Text {
                  anchors.centerIn: parent
                  textFormat: Text.PlainText
                  text: strings.t("value.eco")
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.caption
                  font.bold: parent.isSel
                }
                MouseArea {
                  id: ecoMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["set-armoury", "dgpu_disable", "1"])
                }
              }

              // Standard
              Rectangle {
                property bool isSel: root.armouryVal("dgpu_disable", 0) === 0 && root.armouryVal("gpu_mux_mode", 1) === 1
                width: (column.controlWidth - Style.space(8)) / 3
                height: column.controlHeight
                radius: Style.cornerRadius
                color: isSel ? column.activeTabFill : (stdMa.containsMouse ? column.hoverFill : "transparent")
                border.width: 1
                border.color: isSel ? Commons.Color.accent : column.subtleBorder
                Text {
                  anchors.centerIn: parent
                  textFormat: Text.PlainText
                  text: strings.t("value.standard")
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.caption
                  font.bold: parent.isSel
                }
                MouseArea {
                  id: stdMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: {
                    root.runAction(["set-armoury", "dgpu_disable", "0"])
                    if (root.armouryVal("gpu_mux_mode", 1) === 0) {
                      root.runAction(["set-armoury", "gpu_mux_mode", "1"])
                    }
                  }
                }
              }

              // Ultimate MUX
              Rectangle {
                property bool isSel: root.armouryVal("gpu_mux_mode", 1) === 0
                width: (column.controlWidth - Style.space(8)) / 3
                height: column.controlHeight
                radius: Style.cornerRadius
                color: isSel ? column.activeTabFill : (muxMa.containsMouse ? column.hoverFill : "transparent")
                border.width: 1
                border.color: isSel ? Commons.Color.accent : column.subtleBorder
                Text {
                  anchors.centerIn: parent
                  textFormat: Text.PlainText
                  text: strings.t("value.ultimate")
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.caption
                  font.bold: parent.isSel
                }
                MouseArea {
                  id: muxMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["set-armoury", "gpu_mux_mode", "0"])
                }
              }
            }
          }

          Text {
            visible: root.pendingReboot
            width: parent.width
            textFormat: Text.PlainText
            text: "⚠ " + strings.t("hint.reboot")
            color: Commons.Color.accent
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
          }
        }

        // ==================== TAB 1: LIGHTS ====================
        Column {
          visible: root.daemonOnline && root.activeTabId === "lights"
          width: parent.width
          spacing: Style.space(8)

          // Keyboard backlight brightness 0..3
          Row {
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.kbdBright")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Repeater {
                model: [0, 1, 2, 3]

                Rectangle {
                  required property int modelData
                  width: (column.controlWidth - Style.space(12)) / 4
                  height: column.controlHeight
                  radius: Style.cornerRadius
                  color: root.kbdBrightness === modelData ? column.activeTabFill : (kbMa.containsMouse ? column.hoverFill : "transparent")
                  border.width: 1
                  border.color: root.kbdBrightness === modelData ? Commons.Color.accent : column.subtleBorder

                  Text {
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: modelData === 0 ? strings.t("value.off") : Commons.I18n.formatNumber(modelData)
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    font.bold: root.kbdBrightness === modelData
                  }

                  MouseArea {
                    id: kbMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runAction(["set-kbd-brightness", String(modelData)])
                  }
                }
              }
            }
          }

          // Aura RGB Mode
          Row {
            visible: root.auraAvailable
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.auraMode")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Rectangle {
              width: column.controlWidth
              height: column.controlHeight
              radius: Style.cornerRadius
              color: auraModeMa.containsMouse ? column.hoverFill : "transparent"
              border.width: 1
              border.color: column.subtleBorder

              Text {
                anchors.centerIn: parent
                textFormat: Text.PlainText
                text: root.auraMode.charAt(0).toUpperCase() + root.auraMode.slice(1)
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.body
              }

              MouseArea {
                id: auraModeMa
                anchors.fill: parent
                hoverEnabled: true
                acceptedButtons: Qt.LeftButton | Qt.RightButton
                cursorShape: Qt.PointingHandCursor
                onClicked: function(ev) {
                  root.runAction([ev.button === Qt.RightButton ? "prev-aura" : "next-aura"])
                }
              }
            }
          }

          // Aura Speed
          Row {
            visible: root.auraAvailable
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.auraSpeed")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Repeater {
                model: [
                  { id: "slow", label: strings.t("value.slow") },
                  { id: "normal", label: strings.t("value.normal") },
                  { id: "fast", label: strings.t("value.fast") }
                ]

                Rectangle {
                  required property var modelData
                  width: (column.controlWidth - Style.space(8)) / 3
                  height: column.controlHeight
                  radius: Style.cornerRadius
                  color: root.auraSpeed === modelData.id ? column.activeTabFill : (spMa.containsMouse ? column.hoverFill : "transparent")
                  border.width: 1
                  border.color: root.auraSpeed === modelData.id ? Commons.Color.accent : column.subtleBorder

                  Text {
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: modelData.label
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    font.bold: root.auraSpeed === modelData.id
                  }

                  MouseArea {
                    id: spMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runAction(["set-aura", "-", "-", "-", modelData.id])
                  }
                }
              }
            }
          }

          // Aura Color Swatches
          Row {
            visible: root.auraAvailable
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.auraColor")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Repeater {
                model: root.auraColors

                Rectangle {
                  required property string modelData
                  width: (column.controlWidth - Style.space(28)) / 8
                  height: Style.space(20)
                  anchors.verticalCenter: parent.verticalCenter
                  radius: Style.space(4)
                  color: modelData
                  border.width: root.auraColor1.toUpperCase() === modelData ? 2 : 1
                  border.color: root.auraColor1.toUpperCase() === modelData ? Commons.Color.popups.text : column.subtleBorder

                  MouseArea {
                    anchors.fill: parent
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runAction(["set-aura", "-", modelData, "-", "-"])
                  }
                }
              }
            }
          }

          // Slash Lid Lighting toggle + mode
          Row {
            visible: root.slashAvailable
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.slash")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Rectangle {
                width: Math.round(column.controlWidth * 0.34)
                height: column.controlHeight
                radius: Style.cornerRadius
                color: root.slashEnabled ? column.activeTabFill : (slTogMa.containsMouse ? column.hoverFill : "transparent")
                border.width: 1
                border.color: root.slashEnabled ? Commons.Color.accent : column.subtleBorder

                Text {
                  anchors.centerIn: parent
                  textFormat: Text.PlainText
                  text: root.slashEnabled ? strings.t("value.on") : strings.t("value.off")
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.caption
                  font.bold: root.slashEnabled
                }

                MouseArea {
                  id: slTogMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["toggle-slash"])
                }
              }

              Rectangle {
                width: column.controlWidth - Math.round(column.controlWidth * 0.34) - Style.space(4)
                height: column.controlHeight
                radius: Style.cornerRadius
                color: slModeMa.containsMouse ? column.hoverFill : "transparent"
                border.width: 1
                border.color: column.subtleBorder

                Text {
                  anchors.centerIn: parent
                  textFormat: Text.PlainText
                  text: root.slashMode
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.caption
                }

                MouseArea {
                  id: slModeMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["next-slash"])
                }
              }
            }
          }

          // Slash Brightness stepper
          Row {
            visible: root.slashAvailable && root.slashEnabled
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.slashBright")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Rectangle {
                width: column.stepBtnWidth
                height: column.controlHeight
                radius: Style.cornerRadius
                color: slBm.containsMouse ? column.hoverFill : "transparent"
                border.width: 1
                border.color: column.subtleBorder
                Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "−"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.body }
                MouseArea {
                  id: slBm
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["set-slash", "on", "-", String(Math.max(0, root.slashBrightness - 32)), "-"])
                }
              }

              Text {
                width: column.controlWidth - column.stepBtnWidth * 2 - Style.space(8)
                anchors.verticalCenter: parent.verticalCenter
                horizontalAlignment: Text.AlignHCenter
                textFormat: Text.PlainText
                text: Commons.I18n.formatNumber(Math.round(root.slashBrightness * 100 / 255)) + "%"
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.body
              }

              Rectangle {
                width: column.stepBtnWidth
                height: column.controlHeight
                radius: Style.cornerRadius
                color: slBp.containsMouse ? column.hoverFill : "transparent"
                border.width: 1
                border.color: column.subtleBorder
                Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "+"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.body }
                MouseArea {
                  id: slBp
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["set-slash", "on", "-", String(Math.min(255, root.slashBrightness + 32)), "-"])
                }
              }
            }
          }
        }

        // ==================== TAB 2: TUNING (ARMOURY) ====================
        Column {
          visible: root.daemonOnline && root.activeTabId === "tuning"
          width: parent.width
          spacing: Style.space(8)

          // Helper rows for Armoury numeric limits
          Repeater {
            model: [
              { key: "ppt_pl1_spl", label: strings.t("label.pl1"), unit: "W", step: 5, lo: 28, hi: 90 },
              { key: "ppt_pl2_sppt", label: strings.t("label.pl2"), unit: "W", step: 5, lo: 28, hi: 135 },
              { key: "nv_dynamic_boost", label: strings.t("label.nvBoost"), unit: "W", step: 5, lo: 5, hi: 20 },
              { key: "nv_temp_target", label: strings.t("label.nvTemp"), unit: "°C", step: 1, lo: 75, hi: 87 }
            ]

            Row {
              required property var modelData
              visible: root.hasArmoury(modelData.key)
              width: parent.width
              spacing: column.colGap

              Text {
                width: column.labelWidth
                anchors.verticalCenter: parent.verticalCenter
                textFormat: Text.PlainText
                text: modelData.label
                color: Commons.Color.popups.text
                opacity: 0.82
                font.family: Style.font.family
                font.pixelSize: Style.font.body
              }

              Row {
                width: column.controlWidth
                spacing: Style.space(4)

                Rectangle {
                  width: column.stepBtnWidth
                  height: column.controlHeight
                  radius: Style.cornerRadius
                  color: armMinus.containsMouse ? column.hoverFill : "transparent"
                  border.width: 1
                  border.color: column.subtleBorder
                  Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "−"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.body }
                  MouseArea {
                    id: armMinus
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.stepArmoury(modelData.key, -modelData.step, modelData.lo, modelData.hi)
                  }
                }

                Text {
                  width: column.controlWidth - column.stepBtnWidth * 2 - Style.space(8)
                  anchors.verticalCenter: parent.verticalCenter
                  horizontalAlignment: Text.AlignHCenter
                  textFormat: Text.PlainText
                  text: modelData.key === "nv_temp_target"
                    ? root.formatTemp(root.armouryVal(modelData.key, modelData.lo))
                    : (Commons.I18n.formatNumber(root.armouryVal(modelData.key, modelData.lo)) + modelData.unit)
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.body
                }

                Rectangle {
                  width: column.stepBtnWidth
                  height: column.controlHeight
                  radius: Style.cornerRadius
                  color: armPlus.containsMouse ? column.hoverFill : "transparent"
                  border.width: 1
                  border.color: column.subtleBorder
                  Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "+"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.body }
                  MouseArea {
                    id: armPlus
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.stepArmoury(modelData.key, modelData.step, modelData.lo, modelData.hi)
                  }
                }
              }
            }
          }

          // Toggle rows: Panel Overdrive & Boot Sound
          Repeater {
            model: [
              { key: "panel_overdrive", label: strings.t("label.panelOd") },
              { key: "boot_sound", label: strings.t("label.bootSound") }
            ]

            Row {
              required property var modelData
              visible: root.hasArmoury(modelData.key)
              width: parent.width
              spacing: column.colGap

              Text {
                width: column.labelWidth
                anchors.verticalCenter: parent.verticalCenter
                textFormat: Text.PlainText
                text: modelData.label
                color: Commons.Color.popups.text
                opacity: 0.82
                font.family: Style.font.family
                font.pixelSize: Style.font.body
              }

              Rectangle {
                property bool isOn: root.armouryVal(modelData.key, 0) !== 0
                width: column.controlWidth
                height: column.controlHeight
                radius: Style.cornerRadius
                color: isOn ? column.activeTabFill : (togMa.containsMouse ? column.hoverFill : "transparent")
                border.width: 1
                border.color: isOn ? Commons.Color.accent : column.subtleBorder

                Text {
                  anchors.centerIn: parent
                  textFormat: Text.PlainText
                  text: parent.isOn ? strings.t("value.on") : strings.t("value.off")
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.body
                  font.bold: parent.isOn
                }

                MouseArea {
                  id: togMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["set-armoury", modelData.key, parent.isOn ? "0" : "1"])
                }
              }
            }
          }
        }

        // ==================== TAB 3: FANS ====================
        Column {
          id: fansTab
          visible: root.daemonOnline && root.activeTabId === "fans"
          width: parent.width
          spacing: Style.space(8)

          readonly property bool isCpu: root.activeFanChannel === 0
          readonly property bool isCustom: isCpu ? root.cpuCurveEnabled : root.gpuCurveEnabled
          readonly property string fanName: isCpu ? "cpu" : "gpu"
          readonly property int currentTemp: isCpu ? root.cpuTemp : root.gpuTemp
          readonly property var curvePoints: isCpu ? root.cpuCurvePoints : root.gpuCurvePoints

          // Fan channel switcher: CPU Fan (temp + RPM) | GPU Fan (temp + RPM)
          Row {
            width: parent.width
            spacing: Style.space(6)

            Repeater {
              model: [
                {
                  idx: 0,
                  label: strings.t("label.cpuFan")
                    + (root.cpuFanRpm >= 0 ? (" · " + Commons.I18n.formatNumber(root.cpuFanRpm)) : "")
                },
                {
                  idx: 1,
                  label: strings.t("label.gpuFan")
                    + (root.gpuFanRpm >= 0 ? (" · " + Commons.I18n.formatNumber(root.gpuFanRpm)) : "")
                }
              ]

              Rectangle {
                required property var modelData
                width: (parent.width - Style.space(6)) / 2
                height: column.controlHeight
                radius: Style.cornerRadius
                color: root.activeFanChannel === modelData.idx ? column.activeTabFill : (fcMa.containsMouse ? column.hoverFill : "transparent")
                border.width: 1
                border.color: root.activeFanChannel === modelData.idx ? Commons.Color.accent : column.subtleBorder

                Text {
                  anchors.centerIn: parent
                  textFormat: Text.PlainText
                  text: modelData.label
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.caption
                  font.bold: root.activeFanChannel === modelData.idx
                }

                MouseArea {
                  id: fcMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.activeFanChannel = modelData.idx
                }
              }
            }
          }

          // Mode: Auto vs Custom
          Row {
            width: parent.width
            spacing: Style.space(6)

            Rectangle {
              width: (parent.width - Style.space(6)) / 2
              height: column.controlHeight
              radius: Style.cornerRadius
              color: !fansTab.isCustom ? column.activeTabFill : (faMa.containsMouse ? column.hoverFill : "transparent")
              border.width: 1
              border.color: !fansTab.isCustom ? Commons.Color.accent : column.subtleBorder
              Text {
                anchors.centerIn: parent
                textFormat: Text.PlainText
                text: strings.t("value.auto")
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.caption
                font.bold: !fansTab.isCustom
              }
              MouseArea {
                id: faMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.runAction(["set-fan-curve", fansTab.fanName, "auto"])
              }
            }

            Rectangle {
              width: (parent.width - Style.space(6)) / 2
              height: column.controlHeight
              radius: Style.cornerRadius
              color: fansTab.isCustom ? column.activeTabFill : (fcuMa.containsMouse ? column.hoverFill : "transparent")
              border.width: 1
              border.color: fansTab.isCustom ? Commons.Color.accent : column.subtleBorder
              Text {
                anchors.centerIn: parent
                textFormat: Text.PlainText
                text: strings.t("value.custom")
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.caption
                font.bold: fansTab.isCustom
              }
              MouseArea {
                id: fcuMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.runAction(["set-fan-curve", fansTab.fanName, "custom"])
              }
            }
          }

          // Visual 8-point Fan Curve Chart (Temp -> Fan Speed %)
          Rectangle {
            width: parent.width
            height: Style.space(104)
            radius: Style.cornerRadius
            color: Qt.rgba(Commons.Color.popups.text.r, Commons.Color.popups.text.g, Commons.Color.popups.text.b, 0.05)
            border.width: 1
            border.color: column.subtleBorder

            Row {
              anchors.fill: parent
              anchors.margins: Style.space(6)
              spacing: Style.space(4)

              Repeater {
                model: fansTab.curvePoints

                Item {
                  required property int index
                  required property var modelData
                  width: (parent.width - Style.space(28)) / 8
                  height: parent.height

                  readonly property real pct: Math.max(0, Math.min(100, Number(modelData.pwm)))
                  readonly property bool isHot: fansTab.currentTemp >= 0 && fansTab.currentTemp >= Number(modelData.temp)
                  readonly property real barMaxH: height - Style.space(30)

                  // % value above bar
                  Text {
                    width: parent.width
                    anchors.top: parent.top
                    horizontalAlignment: Text.AlignHCenter
                    textFormat: Text.PlainText
                    text: Commons.I18n.formatNumber(parent.pct)
                    color: Commons.Color.popups.text
                    opacity: barMa.containsMouse ? 1.0 : 0.72
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption - 1
                  }

                  // Bar track + fill
                  Rectangle {
                    id: barTrack
                    width: parent.width - Style.space(4)
                    height: parent.barMaxH
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.bottom: tempLbl.top
                    anchors.bottomMargin: Style.space(3)
                    radius: Style.space(3)
                    color: Qt.rgba(Commons.Color.popups.text.r, Commons.Color.popups.text.g, Commons.Color.popups.text.b, 0.10)

                    Rectangle {
                      width: parent.width
                      height: Math.max(Style.space(3), Math.round(parent.height * (parent.parent.pct / 100.0)))
                      anchors.bottom: parent.bottom
                      radius: Style.space(3)
                      color: parent.parent.isHot
                        ? Commons.Color.accent
                        : Qt.rgba(Commons.Color.accent.r, Commons.Color.accent.g, Commons.Color.accent.b, fansTab.isCustom ? 0.65 : 0.42)
                      Behavior on height { NumberAnimation { duration: Style.duration(140); easing.type: Easing.OutCubic } }
                    }
                  }

                  // Temp label below bar
                  Text {
                    id: tempLbl
                    width: parent.width
                    anchors.bottom: parent.bottom
                    horizontalAlignment: Text.AlignHCenter
                    textFormat: Text.PlainText
                    text: root.formatTemp(modelData.temp)
                    color: parent.isHot ? Commons.Color.accent : Commons.Color.popups.text
                    opacity: parent.isHot ? 1.0 : 0.75
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption - 2
                    font.bold: parent.isHot
                  }

                  // Click anywhere on a bar to set that point's % directly (switches to Custom)
                  MouseArea {
                    id: barMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: function(ev) {
                      var localY = ev.y - barTrack.y
                      var ratio = 1.0 - Math.max(0, Math.min(1, localY / Math.max(1, barTrack.height)))
                      root.setFanPoint(index, Math.round(ratio * 100))
                    }
                  }
                }
              }
            }
          }

          // Hint line (Auto vs Custom)
          Text {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            textFormat: Text.PlainText
            text: fansTab.isCustom ? strings.t("label.curveHint") : strings.t("label.autoCurveHint")
            color: Commons.Color.popups.text
            opacity: 0.68
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
          }

          // Custom-only controls: Presets + 8-point fine-tuning grid
          Column {
            visible: fansTab.isCustom
            width: parent.width
            spacing: Style.space(6)

            // Curve Presets: Silent | Balanced | Turbo | Max
            Row {
              width: parent.width
              spacing: Style.space(4)

              Repeater {
                model: root.fanPresets

                Rectangle {
                  required property var modelData
                  width: (parent.width - Style.space(12)) / 4
                  height: Style.space(24)
                  radius: Style.cornerRadius
                  color: fpMa.containsMouse ? column.hoverFill : "transparent"
                  border.width: 1
                  border.color: column.subtleBorder

                  Text {
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: modelData.label
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                  }

                  MouseArea {
                    id: fpMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runAction([
                      "set-fan-curve",
                      fansTab.fanName,
                      "custom",
                      modelData.id
                    ])
                  }
                }
              }
            }

            // 8-point Curve Grid (2 columns x 4 rows)
            Grid {
              width: parent.width
              columns: 2
              columnSpacing: Style.space(6)
              rowSpacing: Style.space(4)

              Repeater {
                model: fansTab.curvePoints

                Rectangle {
                  required property int index
                  required property var modelData
                  width: (parent.width - Style.space(6)) / 2
                  height: Style.space(24)
                  radius: Style.cornerRadius
                  color: Qt.rgba(Commons.Color.popups.text.r, Commons.Color.popups.text.g, Commons.Color.popups.text.b, 0.05)
                  border.width: 1
                  border.color: column.subtleBorder

                  Row {
                    anchors.fill: parent
                    anchors.leftMargin: Style.space(6)
                    anchors.rightMargin: Style.space(4)
                    spacing: Style.space(4)

                    Text {
                      width: Style.space(42)
                      anchors.verticalCenter: parent.verticalCenter
                      textFormat: Text.PlainText
                      text: root.formatTemp(modelData.temp)
                      color: Commons.Color.popups.text
                      opacity: 0.78
                      font.family: Style.font.family
                      font.pixelSize: Style.font.caption
                    }

                    Rectangle {
                      width: Style.space(20)
                      height: Style.space(18)
                      anchors.verticalCenter: parent.verticalCenter
                      radius: Style.space(3)
                      color: pmMa.containsMouse ? column.hoverFill : "transparent"
                      Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "−"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.caption }
                      MouseArea {
                        id: pmMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.stepFanPoint(index, -5)
                      }
                    }

                    Text {
                      width: Style.space(34)
                      anchors.verticalCenter: parent.verticalCenter
                      horizontalAlignment: Text.AlignHCenter
                      textFormat: Text.PlainText
                      text: Commons.I18n.formatNumber(modelData.pwm) + "%"
                      color: Commons.Color.popups.text
                      font.family: Style.font.family
                      font.pixelSize: Style.font.caption
                      font.bold: true
                    }

                    Rectangle {
                      width: Style.space(20)
                      height: Style.space(18)
                      anchors.verticalCenter: parent.verticalCenter
                      radius: Style.space(3)
                      color: ppMa.containsMouse ? column.hoverFill : "transparent"
                      Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "+"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.caption }
                      MouseArea {
                        id: ppMa
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.stepFanPoint(index, 5)
                      }
                    }
                  }
                }
              }
            }
          }
        }

        // ==================== TAB 4: OLED CARE (OLED-ONLY) ====================
        Column {
          visible: root.daemonOnline && root.oledAvailable && root.activeTabId === "oled"
          width: parent.width
          spacing: Style.space(8)

          // Detected OLED panel info badge
          Rectangle {
            visible: root.oledPanelModel.length > 0
            width: parent.width
            height: Style.space(24)
            radius: Style.cornerRadius
            color: Qt.rgba(Commons.Color.popups.text.r, Commons.Color.popups.text.g, Commons.Color.popups.text.b, 0.06)
            border.width: 1
            border.color: column.subtleBorder

            Text {
              anchors.centerIn: parent
              width: parent.width - Style.space(12)
              horizontalAlignment: Text.AlignHCenter
              elide: Text.ElideRight
              textFormat: Text.PlainText
              text: "OLED · " + root.oledPanelModel
              color: Commons.Color.popups.text
              opacity: 0.85
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
            }
          }

          // Flicker-Free Software Dimming (30%..100%)
          Row {
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.oledDim")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Rectangle {
                width: column.stepBtnWidth
                height: column.controlHeight
                radius: Style.cornerRadius
                color: dimMinMa.containsMouse ? column.hoverFill : "transparent"
                border.width: 1
                border.color: column.subtleBorder
                Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "−"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.body }
                MouseArea {
                  id: dimMinMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["set-oled-dim", String(Math.max(30, root.oledDimPct - 10))])
                }
              }

              Text {
                width: column.controlWidth - column.stepBtnWidth * 2 - Style.space(8)
                anchors.verticalCenter: parent.verticalCenter
                horizontalAlignment: Text.AlignHCenter
                textFormat: Text.PlainText
                text: Commons.I18n.formatNumber(root.oledDimPct) + "%"
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.body
                font.bold: root.oledDimPct < 100
              }

              Rectangle {
                width: column.stepBtnWidth
                height: column.controlHeight
                radius: Style.cornerRadius
                color: dimPlusMa.containsMouse ? column.hoverFill : "transparent"
                border.width: 1
                border.color: column.subtleBorder
                Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "+"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.body }
                MouseArea {
                  id: dimPlusMa
                  anchors.fill: parent
                  hoverEnabled: true
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.runAction(["set-oled-dim", String(Math.min(100, root.oledDimPct + 10))])
                }
              }
            }
          }

          // OLED Target Mode (dim inactive windows)
          Row {
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.oledTarget")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Rectangle {
              width: column.controlWidth
              height: column.controlHeight
              radius: Style.cornerRadius
              color: root.oledTargetMode ? column.activeTabFill : (tgtMa.containsMouse ? column.hoverFill : "transparent")
              border.width: 1
              border.color: root.oledTargetMode ? Commons.Color.accent : column.subtleBorder

              Text {
                anchors.centerIn: parent
                textFormat: Text.PlainText
                text: root.oledTargetMode ? strings.t("value.on") : strings.t("value.off")
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.body
                font.bold: root.oledTargetMode
              }

              MouseArea {
                id: tgtMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.runAction(["toggle-oled-target"])
              }
            }
          }

          // Refresh Rate pills (e.g. 60Hz | 240Hz)
          Row {
            visible: root.oledAvailableHz.length > 0
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.refreshRate")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Repeater {
                model: root.oledAvailableHz

                Rectangle {
                  required property int modelData
                  width: (column.controlWidth - Style.space(4) * Math.max(0, root.oledAvailableHz.length - 1)) / Math.max(1, root.oledAvailableHz.length)
                  height: column.controlHeight
                  radius: Style.cornerRadius
                  color: root.oledRefreshHz === modelData ? column.activeTabFill : (hzMa.containsMouse ? column.hoverFill : "transparent")
                  border.width: 1
                  border.color: root.oledRefreshHz === modelData ? Commons.Color.accent : column.subtleBorder

                  Text {
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: Commons.I18n.formatNumber(modelData) + "Hz"
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    font.bold: root.oledRefreshHz === modelData
                  }

                  MouseArea {
                    id: hzMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runAction(["set-refresh-rate", String(modelData)])
                  }
                }
              }
            }
          }

          // Top Bar Burn-in Protection (Glassy | Hidden | Opaque)
          Row {
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.barStyle")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.body
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Repeater {
                model: [
                  { id: "glassy", label: strings.t("value.glassy") },
                  { id: "none", label: strings.t("value.none") },
                  { id: "opaque", label: strings.t("value.opaque") }
                ]

                Rectangle {
                  required property var modelData
                  readonly property bool isSel: root.barBackground === modelData.id
                  width: (column.controlWidth - Style.space(8)) / 3
                  height: column.controlHeight
                  radius: Style.cornerRadius
                  color: isSel ? column.activeTabFill : (barBgMa.containsMouse ? column.hoverFill : "transparent")
                  border.width: 1
                  border.color: isSel ? Commons.Color.accent : column.subtleBorder

                  Text {
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: modelData.label
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    font.bold: parent.isSel
                  }

                  MouseArea {
                    id: barBgMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: {
                      root.barBackground = modelData.id
                      root.bar.run("omarchy bar background " + modelData.id)
                    }
                  }
                }
              }
            }
          }

          // Instant DPMS Panel Off button
          Rectangle {
            width: parent.width
            height: Style.space(28)
            radius: Style.cornerRadius
            color: dpmsMa.containsMouse ? column.activeTabFill : column.hoverFill
            border.width: 1
            border.color: Commons.Color.accent

            Text {
              anchors.centerIn: parent
              textFormat: Text.PlainText
              text: strings.t("action.screenOff")
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              font.bold: true
            }

            MouseArea {
              id: dpmsMa
              anchors.fill: parent
              hoverEnabled: true
              cursorShape: Qt.PointingHandCursor
              onClicked: {
                root.close()
                root.runAction(["oled-screen-off"])
              }
            }
          }

          Text {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.WordWrap
            textFormat: Text.PlainText
            text: strings.t("hint.oledCare")
            color: Commons.Color.popups.text
            opacity: 0.65
            font.family: Style.font.family
            font.pixelSize: Style.font.caption
          }
        }

        // ==================== TAB 5: INFO (CPU-Z STYLE) ====================
        Column {
          visible: root.daemonOnline && root.activeTabId === "info"
          width: parent.width
          spacing: Style.space(5)

          // Temp Unit selector: °C | °F
          Row {
            width: parent.width
            spacing: column.colGap

            Text {
              width: column.labelWidth
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("label.tempUnit")
              color: Commons.Color.popups.text
              opacity: 0.82
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
            }

            Row {
              width: column.controlWidth
              spacing: Style.space(4)

              Repeater {
                model: [
                  { id: "c", label: "°C" },
                  { id: "f", label: "°F" }
                ]

                Rectangle {
                  required property var modelData
                  readonly property bool isSel: root.tempUnit === modelData.id
                  width: (column.controlWidth - Style.space(4)) / 2
                  height: Style.space(22)
                  radius: Style.cornerRadius
                  color: isSel ? column.activeTabFill : (tuMa.containsMouse ? column.hoverFill : "transparent")
                  border.width: 1
                  border.color: isSel ? Commons.Color.accent : column.subtleBorder

                  Text {
                    anchors.centerIn: parent
                    textFormat: Text.PlainText
                    text: modelData.label
                    color: Commons.Color.popups.text
                    font.family: Style.font.family
                    font.pixelSize: Style.font.caption
                    font.bold: parent.isSel
                  }

                  MouseArea {
                    id: tuMa
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.PointingHandCursor
                    onClicked: root.runAction(["set-temp-unit", modelData.id])
                  }
                }
              }
            }
          }

          readonly property var infoRows: {
            var s = root.sysInfo || ({})
            var rows = []
            if (s.cpu_model) rows.push({ label: strings.t("info.cpu"), value: String(s.cpu_model) })
            if (s.cpu_cores && s.cpu_threads) {
              rows.push({
                label: strings.t("info.cores"),
                value: Commons.I18n.formatNumber(Number(s.cpu_cores)) + "C / " + Commons.I18n.formatNumber(Number(s.cpu_threads)) + "T"
              })
            }
            if (s.cpu_freq_mhz) {
              var curGhz = Commons.I18n.formatNumber(Number(s.cpu_freq_mhz) / 1000.0, 2)
              var maxStr = s.cpu_max_mhz ? (" / " + Commons.I18n.formatNumber(Number(s.cpu_max_mhz) / 1000.0, 2) + " GHz") : " GHz"
              rows.push({ label: strings.t("info.clock"), value: curGhz + maxStr })
            }
            if (s.cpu_governor) rows.push({ label: strings.t("info.governor"), value: String(s.cpu_governor) })
            if (s.mem_total_mb) {
              var usedGb = Commons.I18n.formatNumber(Number(s.mem_used_mb || 0) / 1024.0, 1)
              var totGb = Commons.I18n.formatNumber(Number(s.mem_total_mb) / 1024.0, 1)
              rows.push({ label: strings.t("info.memory"), value: usedGb + " / " + totGb + " GB" })
            }
            if (s.gpu_name) {
              var gpuStr = String(s.gpu_name)
              if (s.gpu_clock_mhz) gpuStr += " · " + Commons.I18n.formatNumber(Number(s.gpu_clock_mhz)) + " MHz"
              rows.push({ label: strings.t("info.gpu"), value: gpuStr })
            }
            if (s.gpu_vram_total_mb) {
              var vu = Commons.I18n.formatNumber(Number(s.gpu_vram_used_mb || 0))
              var vt = Commons.I18n.formatNumber(Number(s.gpu_vram_total_mb))
              rows.push({ label: strings.t("info.vram"), value: vu + " / " + vt + " MB" })
            }
            if (s.board_name) rows.push({ label: strings.t("info.board"), value: String(s.board_name) })
            if (s.bios_version) {
              var biosStr = String(s.bios_version)
              if (s.bios_date) biosStr += " (" + String(s.bios_date) + ")"
              rows.push({ label: strings.t("info.bios"), value: biosStr })
            }
            if (s.kernel) rows.push({ label: strings.t("info.kernel"), value: String(s.kernel) })
            if (s.bat_health_pct !== null && s.bat_health_pct !== undefined) {
              var bh = Commons.I18n.formatNumber(Number(s.bat_health_pct)) + "%"
              if (s.bat_cycles) bh += " · " + Commons.I18n.formatNumber(Number(s.bat_cycles)) + " cycles"
              rows.push({ label: strings.t("info.batteryHealth"), value: bh })
            }
            if (s.bat_power_mw !== null && s.bat_power_mw !== undefined && Number(s.bat_power_mw) > 0) {
              rows.push({
                label: strings.t("info.powerDraw"),
                value: Commons.I18n.formatNumber(Number(s.bat_power_mw) / 1000.0, 1) + " W"
              })
            }
            if (s.net_iface) {
              var netStr = s.net_ssid
                ? (String(s.net_ssid) + " (" + String(s.net_iface) + (s.net_driver ? (" · " + String(s.net_driver)) : "") + ")")
                : (String(s.net_iface) + (s.net_driver ? (" (" + String(s.net_driver) + ")") : ""))
              rows.push({ label: strings.t("info.network"), value: netStr })
            }
            if (s.net_ip || s.net_link) {
              var ipParts = []
              if (s.net_ip) ipParts.push(String(s.net_ip))
              if (s.net_link) ipParts.push(String(s.net_link))
              rows.push({ label: strings.t("info.ipLink"), value: ipParts.join(" · ") })
            }
            return rows
          }

          Repeater {
            model: parent.infoRows

            Rectangle {
              required property var modelData
              width: parent.width
              height: Style.space(22)
              radius: Style.space(4)
              color: Qt.rgba(Commons.Color.popups.text.r, Commons.Color.popups.text.g, Commons.Color.popups.text.b, 0.05)

              Row {
                anchors.fill: parent
                anchors.leftMargin: Style.space(8)
                anchors.rightMargin: Style.space(8)
                spacing: Style.space(8)

                Text {
                  width: Math.round(parent.width * 0.30)
                  anchors.verticalCenter: parent.verticalCenter
                  textFormat: Text.PlainText
                  text: modelData.label
                  color: Commons.Color.popups.text
                  opacity: 0.72
                  font.family: Style.font.family
                  font.pixelSize: Style.font.caption
                }

                Text {
                  width: Math.round(parent.width * 0.70) - Style.space(8)
                  anchors.verticalCenter: parent.verticalCenter
                  horizontalAlignment: Text.AlignRight
                  elide: Text.ElideRight
                  textFormat: Text.PlainText
                  text: modelData.value
                  color: Commons.Color.popups.text
                  font.family: Style.font.family
                  font.pixelSize: Style.font.caption
                  font.bold: true
                }
              }
            }
          }
        }
      }

      // ================= PROFILES MANAGER VIEW =================
      Column {
        visible: root.managingProfiles
        width: parent.width
        spacing: Style.space(8)

        Row {
          width: parent.width
          spacing: Style.space(8)

          Rectangle {
            width: Style.space(64)
            height: Style.space(24)
            radius: Style.cornerRadius
            color: backMa.containsMouse ? column.hoverFill : "transparent"
            border.width: 1
            border.color: column.subtleBorder
            Text {
              anchors.centerIn: parent
              textFormat: Text.PlainText
              text: strings.t("editor.back")
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
            }
            MouseArea {
              id: backMa
              anchors.fill: parent
              hoverEnabled: true
              cursorShape: Qt.PointingHandCursor
              onClicked: root.managingProfiles = false
            }
          }

          Text {
            width: parent.width - Style.space(136)
            anchors.verticalCenter: parent.verticalCenter
            textFormat: Text.PlainText
            text: strings.t("profiles.title")
            color: Commons.Color.popups.text
            font.family: Style.font.family
            font.pixelSize: Style.font.subtitle
            font.bold: true
          }

          Rectangle {
            width: Style.space(56)
            height: Style.space(24)
            radius: Style.cornerRadius
            color: newMa.containsMouse ? column.hoverFill : column.activeTabFill
            border.width: 1
            border.color: Commons.Color.accent
            Text {
              anchors.centerIn: parent
              textFormat: Text.PlainText
              text: strings.t("profiles.new")
              color: Commons.Color.popups.text
              font.family: Style.font.family
              font.pixelSize: Style.font.caption
              font.bold: true
            }
            MouseArea {
              id: newMa
              anchors.fill: parent
              hoverEnabled: true
              cursorShape: Qt.PointingHandCursor
              onClicked: {
                root.close()
                root.bar.run("omarchy-rog-prompt create")
              }
            }
          }
        }

        Repeater {
          model: root.profiles

          Row {
            required property string modelData
            width: parent.width
            spacing: Style.space(4)

            Rectangle {
              width: modelData === "default" ? parent.width : parent.width - Style.space(56)
              height: Style.space(26)
              radius: Style.cornerRadius
              color: root.activeProfile === modelData ? column.activeTabFill : (pItemMa.containsMouse ? column.hoverFill : "transparent")
              border.width: 1
              border.color: root.activeProfile === modelData ? Commons.Color.accent : column.subtleBorder
              Text {
                anchors.verticalCenter: parent.verticalCenter
                anchors.left: parent.left
                anchors.leftMargin: Style.space(8)
                width: parent.width - Style.space(16)
                elide: Text.ElideRight
                textFormat: Text.PlainText
                text: modelData
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.body
                font.bold: root.activeProfile === modelData
              }
              MouseArea {
                id: pItemMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.runAction(["set-profile", modelData])
              }
            }

            Rectangle {
              visible: modelData !== "default"
              width: Style.space(24)
              height: Style.space(26)
              radius: Style.cornerRadius
              color: renMa.containsMouse ? column.hoverFill : "transparent"
              border.width: 1
              border.color: column.subtleBorder
              Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "✎"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.caption }
              MouseArea {
                id: renMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                  var safeName = modelData.replace(/'/g, "")
                  root.close()
                  root.bar.run("omarchy-rog-prompt rename '" + safeName + "'")
                }
              }
            }

            Rectangle {
              visible: modelData !== "default"
              width: Style.space(24)
              height: Style.space(26)
              radius: Style.cornerRadius
              color: delMa.containsMouse ? column.hoverFill : "transparent"
              border.width: 1
              border.color: column.subtleBorder
              Text { anchors.centerIn: parent; textFormat: Text.PlainText; text: "✕"; color: Commons.Color.popups.text; font.family: Style.font.family; font.pixelSize: Style.font.caption }
              MouseArea {
                id: delMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: root.runAction(["delete-profile", modelData])
              }
            }
          }
        }

        // Quick Add from Open App
        Text {
          visible: root.openWindows.length > 0
          width: parent.width
          textFormat: Text.PlainText
          text: strings.t("profiles.openApps")
          color: Commons.Color.popups.text
          opacity: 0.72
          font.family: Style.font.family
          font.pixelSize: Style.font.caption
        }

        Flow {
          visible: root.openWindows.length > 0
          width: parent.width
          spacing: Style.space(4)

          Repeater {
            model: root.openWindows

            Rectangle {
              required property string modelData
              width: Math.min(parent.width, winTxt.implicitWidth + Style.space(14))
              height: Style.space(22)
              radius: Style.cornerRadius
              color: winMa.containsMouse ? column.hoverFill : "transparent"
              border.width: 1
              border.color: column.subtleBorder

              Text {
                id: winTxt
                anchors.centerIn: parent
                width: Math.min(implicitWidth, column.width - Style.space(14))
                elide: Text.ElideRight
                textFormat: Text.PlainText
                text: "+ " + modelData
                color: Commons.Color.popups.text
                font.family: Style.font.family
                font.pixelSize: Style.font.caption
              }

              MouseArea {
                id: winMa
                anchors.fill: parent
                hoverEnabled: true
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                  var safeCls = modelData.replace(/'/g, "")
                  root.close()
                  root.bar.run("omarchy-rog-prompt create '" + safeCls + "'")
                }
              }
            }
          }
        }
      }
    }
  }
}
