//! Unix socket JSON IPC protocol for omarchy-rog daemon, CLI, and Quickshell plugin.

use std::env;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use crate::aura::AuraState;
use crate::json;
use crate::oled::OledState;
use crate::slash::SlashState;
use crate::sysfs::{FanCurve, HardwareSnapshot};
use crate::sysinfo::SystemInfo;

pub fn socket_path() -> PathBuf {
    let runtime = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(runtime).join("omarchy-rog.sock")
}

#[derive(Debug)]
pub enum IpcRequest {
    Status,
    Watch,
    Reload,
    TogglePopup,
    SetPerf { mode: String },
    NextPerf,
    SetChargeLimit { limit: u8 },
    SetKbdBrightness { level: u8 },
    StepKbdBrightness { delta: i8 },
    SetAura {
        mode: Option<String>,
        color1: Option<String>,
        color2: Option<String>,
        speed: Option<String>,
    },
    NextAura,
    PrevAura,
    SetSlash {
        enabled: Option<bool>,
        mode: Option<String>,
        brightness: Option<u8>,
        interval: Option<u8>,
    },
    ToggleSlash,
    NextSlash,
    SetArmoury { attr: String, value: i32 },
    SetFanCurve {
        fan: String,
        enabled: bool,
        points: Option<String>,
    },
    SetProfile { name: String },
    CreateProfile { name: String, class_regex: String },
    RenameProfile { old_name: String, new_name: String },
    DeleteProfile { name: String },
    SetOledDim { pct: u8 },
    ToggleOledTarget,
    SetRefreshRate { hz: u32 },
    OledScreenOff,
    SetTempUnit { unit: String },
}

impl IpcRequest {
    pub fn to_json(&self) -> String {
        match self {
            Self::Status => r#"{"cmd":"status"}"#.into(),
            Self::Watch => r#"{"cmd":"watch"}"#.into(),
            Self::Reload => r#"{"cmd":"reload"}"#.into(),
            Self::TogglePopup => r#"{"cmd":"toggle_popup"}"#.into(),
            Self::SetPerf { mode } => {
                format!(r#"{{"cmd":"set_perf","mode":{}}}"#, json::escape_str(mode))
            }
            Self::NextPerf => r#"{"cmd":"next_perf"}"#.into(),
            Self::SetChargeLimit { limit } => {
                format!(r#"{{"cmd":"set_charge_limit","limit":{limit}}}"#)
            }
            Self::SetKbdBrightness { level } => {
                format!(r#"{{"cmd":"set_kbd_brightness","level":{level}}}"#)
            }
            Self::StepKbdBrightness { delta } => {
                format!(r#"{{"cmd":"step_kbd_brightness","delta":{delta}}}"#)
            }
            Self::SetAura {
                mode,
                color1,
                color2,
                speed,
            } => {
                let mut parts = vec![r#""cmd":"set_aura""#.to_string()];
                if let Some(m) = mode {
                    parts.push(format!(r#""mode":{}"#, json::escape_str(m)));
                }
                if let Some(c) = color1 {
                    parts.push(format!(r#""color1":{}"#, json::escape_str(c)));
                }
                if let Some(c) = color2 {
                    parts.push(format!(r#""color2":{}"#, json::escape_str(c)));
                }
                if let Some(s) = speed {
                    parts.push(format!(r#""speed":{}"#, json::escape_str(s)));
                }
                format!("{{{}}}", parts.join(","))
            }
            Self::NextAura => r#"{"cmd":"next_aura"}"#.into(),
            Self::PrevAura => r#"{"cmd":"prev_aura"}"#.into(),
            Self::SetSlash {
                enabled,
                mode,
                brightness,
                interval,
            } => {
                let mut parts = vec![r#""cmd":"set_slash""#.to_string()];
                if let Some(e) = enabled {
                    parts.push(format!(r#""enabled":{e}"#));
                }
                if let Some(m) = mode {
                    parts.push(format!(r#""mode":{}"#, json::escape_str(m)));
                }
                if let Some(b) = brightness {
                    parts.push(format!(r#""brightness":{b}"#));
                }
                if let Some(i) = interval {
                    parts.push(format!(r#""interval":{i}"#));
                }
                format!("{{{}}}", parts.join(","))
            }
            Self::ToggleSlash => r#"{"cmd":"toggle_slash"}"#.into(),
            Self::NextSlash => r#"{"cmd":"next_slash"}"#.into(),
            Self::SetArmoury { attr, value } => format!(
                r#"{{"cmd":"set_armoury","attr":{},"value":{value}}}"#,
                json::escape_str(attr)
            ),
            Self::SetFanCurve {
                fan,
                enabled,
                points,
            } => {
                let mut parts = vec![
                    r#""cmd":"set_fan_curve""#.to_string(),
                    format!(r#""fan":{}"#, json::escape_str(fan)),
                    format!(r#""enabled":{enabled}"#),
                ];
                if let Some(pts) = points {
                    parts.push(format!(r#""points":{}"#, json::escape_str(pts)));
                }
                format!("{{{}}}", parts.join(","))
            }
            Self::SetProfile { name } => {
                format!(r#"{{"cmd":"set_profile","name":{}}}"#, json::escape_str(name))
            }
            Self::CreateProfile { name, class_regex } => format!(
                r#"{{"cmd":"create_profile","name":{},"class_regex":{}}}"#,
                json::escape_str(name),
                json::escape_str(class_regex)
            ),
            Self::RenameProfile { old_name, new_name } => format!(
                r#"{{"cmd":"rename_profile","old_name":{},"new_name":{}}}"#,
                json::escape_str(old_name),
                json::escape_str(new_name)
            ),
            Self::DeleteProfile { name } => format!(
                r#"{{"cmd":"delete_profile","name":{}}}"#,
                json::escape_str(name)
            ),
            Self::SetOledDim { pct } => format!(r#"{{"cmd":"set_oled_dim","pct":{pct}}}"#),
            Self::ToggleOledTarget => r#"{"cmd":"toggle_oled_target"}"#.into(),
            Self::SetRefreshRate { hz } => format!(r#"{{"cmd":"set_refresh_rate","hz":{hz}}}"#),
            Self::OledScreenOff => r#"{"cmd":"oled_screen_off"}"#.into(),
            Self::SetTempUnit { unit } => {
                format!(r#"{{"cmd":"set_temp_unit","unit":{}}}"#, json::escape_str(unit))
            }
        }
    }

    pub fn from_json(s: &str) -> Result<Self, String> {
        let cmd = json::get_str(s, "cmd").ok_or_else(|| "Missing cmd".to_string())?;
        match cmd.as_str() {
            "status" => Ok(Self::Status),
            "watch" => Ok(Self::Watch),
            "reload" => Ok(Self::Reload),
            "toggle_popup" => Ok(Self::TogglePopup),
            "set_perf" => Ok(Self::SetPerf {
                mode: json::get_str(s, "mode").ok_or("Missing mode")?,
            }),
            "next_perf" => Ok(Self::NextPerf),
            "set_charge_limit" => Ok(Self::SetChargeLimit {
                limit: json::get_i64(s, "limit").ok_or("Missing limit")? as u8,
            }),
            "set_kbd_brightness" => Ok(Self::SetKbdBrightness {
                level: json::get_i64(s, "level").ok_or("Missing level")? as u8,
            }),
            "step_kbd_brightness" => Ok(Self::StepKbdBrightness {
                delta: json::get_i64(s, "delta").ok_or("Missing delta")? as i8,
            }),
            "set_aura" => Ok(Self::SetAura {
                mode: json::get_str(s, "mode"),
                color1: json::get_str(s, "color1"),
                color2: json::get_str(s, "color2"),
                speed: json::get_str(s, "speed"),
            }),
            "next_aura" => Ok(Self::NextAura),
            "prev_aura" => Ok(Self::PrevAura),
            "set_slash" => Ok(Self::SetSlash {
                enabled: json::get_bool(s, "enabled"),
                mode: json::get_str(s, "mode"),
                brightness: json::get_i64(s, "brightness").map(|v| v.clamp(0, 255) as u8),
                interval: json::get_i64(s, "interval").map(|v| v.clamp(0, 5) as u8),
            }),
            "toggle_slash" => Ok(Self::ToggleSlash),
            "next_slash" => Ok(Self::NextSlash),
            "set_armoury" => Ok(Self::SetArmoury {
                attr: json::get_str(s, "attr").ok_or("Missing attr")?,
                value: json::get_i64(s, "value").ok_or("Missing value")? as i32,
            }),
            "set_fan_curve" => Ok(Self::SetFanCurve {
                fan: json::get_str(s, "fan").ok_or("Missing fan")?,
                enabled: json::get_bool(s, "enabled").ok_or("Missing enabled")?,
                points: json::get_str(s, "points"),
            }),
            "set_profile" => Ok(Self::SetProfile {
                name: json::get_str(s, "name").ok_or("Missing name")?,
            }),
            "create_profile" => Ok(Self::CreateProfile {
                name: json::get_str(s, "name").ok_or("Missing name")?,
                class_regex: json::get_str(s, "class_regex").unwrap_or_default(),
            }),
            "rename_profile" => Ok(Self::RenameProfile {
                old_name: json::get_str(s, "old_name").ok_or("Missing old_name")?,
                new_name: json::get_str(s, "new_name").ok_or("Missing new_name")?,
            }),
            "delete_profile" => Ok(Self::DeleteProfile {
                name: json::get_str(s, "name").ok_or("Missing name")?,
            }),
            "set_oled_dim" => Ok(Self::SetOledDim {
                pct: json::get_i64(s, "pct").ok_or("Missing pct")?.clamp(30, 100) as u8,
            }),
            "toggle_oled_target" => Ok(Self::ToggleOledTarget),
            "set_refresh_rate" => Ok(Self::SetRefreshRate {
                hz: json::get_i64(s, "hz").ok_or("Missing hz")?.clamp(30, 480) as u32,
            }),
            "oled_screen_off" => Ok(Self::OledScreenOff),
            "set_temp_unit" => Ok(Self::SetTempUnit {
                unit: json::get_str(s, "unit").ok_or("Missing unit")?,
            }),
            other => Err(format!("Unknown cmd '{other}'")),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DaemonStatus {
    pub popup_seq: u64,
    pub active_profile: String,
    pub temp_unit: String,
    pub manual_profile: bool,
    pub active_window_class: String,
    pub profiles: Vec<String>,
    pub open_windows: Vec<String>,
    pub hw: HardwareSnapshot,
    pub aura: AuraState,
    pub slash: SlashState,
    pub oled: OledState,
    pub sysinfo: SystemInfo,
}

fn fan_curve_json(curve: &Option<FanCurve>) -> String {
    let Some(c) = curve else {
        return "null".to_string();
    };
    let pts: Vec<String> = c
        .points
        .iter()
        .map(|p| format!(r#"{{"temp":{},"pwm":{}}}"#, p.temp, p.pwm_pct))
        .collect();
    format!(r#"{{"enabled":{},"points":[{}]}}"#, c.enabled, pts.join(","))
}

impl DaemonStatus {
    pub fn to_json(&self) -> String {
        let profiles_json: Vec<String> = self.profiles.iter().map(|s| json::escape_str(s)).collect();
        let windows_json: Vec<String> = self
            .open_windows
            .iter()
            .map(|s| json::escape_str(s))
            .collect();
        let choices_json: Vec<String> = self
            .hw
            .platform_choices
            .iter()
            .map(|s| json::escape_str(s))
            .collect();

        let armoury_entries: Vec<String> = self
            .hw
            .armoury
            .values()
            .map(|a| {
                let poss: Vec<String> = a.possible.iter().map(|v| v.to_string()).collect();
                format!(
                    r#"{}:{{"value":{},"min":{},"max":{},"possible":[{}]}}"#,
                    json::escape_str(&a.name),
                    a.value,
                    json::opt_i32(a.min),
                    json::opt_i32(a.max),
                    poss.join(",")
                )
            })
            .collect();

        let oled_hz_json: Vec<String> = self
            .oled
            .available_hz
            .iter()
            .map(|h| h.to_string())
            .collect();

        format!(
            concat!(
                r#"{{"popup_seq":{},"temp_unit":{},"active_profile":{},"manual_profile":{},"active_window_class":{},"profiles":[{}],"open_windows":[{}],"#,
                r#""product_name":{},"platform_profile":{},"platform_choices":[{}],"#,
                r#""battery_pct":{},"battery_status":{},"charge_limit":{},"#,
                r#""kbd_brightness":{},"kbd_max_brightness":{},"#,
                r#""cpu_temp_c":{},"gpu_temp_c":{},"cpu_fan_rpm":{},"gpu_fan_rpm":{},"#,
                r#""pending_reboot":{},"armoury":{{{}}},"#,
                r#""cpu_fan_curve":{},"gpu_fan_curve":{},"#,
                r#""aura":{{"available":{},"mode":{},"color1":{},"color2":{},"speed":{}}},"#,
                r#""slash":{{"available":{},"enabled":{},"mode":{},"brightness":{},"interval":{}}},"#,
                r#""oled":{{"available":{},"panel_model":{},"monitor_name":{},"refresh_hz":{},"available_hz":[{}],"dim_pct":{},"target_mode":{}}},"#,
                r#""sysinfo":{}}}"#
            ),
            self.popup_seq,
            json::escape_str(&self.temp_unit),
            json::escape_str(&self.active_profile),
            self.manual_profile,
            json::escape_str(&self.active_window_class),
            profiles_json.join(","),
            windows_json.join(","),
            json::escape_str(&self.hw.product_name),
            json::escape_str(&self.hw.platform_profile),
            choices_json.join(","),
            json::opt_u8(self.hw.battery_pct),
            json::escape_str(&self.hw.battery_status),
            json::opt_u8(self.hw.charge_limit),
            json::opt_u8(self.hw.kbd_brightness),
            self.hw.kbd_max_brightness,
            json::opt_i32(self.hw.cpu_temp_c),
            json::opt_i32(self.hw.gpu_temp_c),
            json::opt_u32(self.hw.cpu_fan_rpm),
            json::opt_u32(self.hw.gpu_fan_rpm),
            self.hw.pending_reboot,
            armoury_entries.join(","),
            fan_curve_json(&self.hw.cpu_fan_curve),
            fan_curve_json(&self.hw.gpu_fan_curve),
            self.aura.available,
            json::escape_str(self.aura.mode.as_str()),
            json::escape_str(&self.aura.color1),
            json::escape_str(&self.aura.color2),
            json::escape_str(self.aura.speed.as_str()),
            self.slash.available,
            self.slash.enabled,
            json::escape_str(self.slash.mode.as_str()),
            self.slash.brightness,
            self.slash.interval,
            self.oled.available,
            json::escape_str(&self.oled.panel_model),
            json::escape_str(&self.oled.monitor_name),
            self.oled.refresh_hz,
            oled_hz_json.join(","),
            self.oled.dim_pct,
            self.oled.target_mode,
            self.sysinfo.to_json(),
        )
    }
}

pub struct IpcResponse {
    pub ok: bool,
    pub error: Option<String>,
    pub status: Option<DaemonStatus>,
}

impl IpcResponse {
    pub fn to_json(&self) -> String {
        let err = match &self.error {
            Some(e) => json::escape_str(e),
            None => "null".into(),
        };
        let status = match &self.status {
            Some(s) => s.to_json(),
            None => "null".into(),
        };
        format!(r#"{{"ok":{},"error":{},"status":{}}}"#, self.ok, err, status)
    }
}

pub fn send_request_raw(req: &IpcRequest) -> Result<String, String> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path).map_err(|e| {
        format!(
            "Cannot connect to omarchy-rog daemon at {}: {e}",
            path.display()
        )
    })?;
    let line = req.to_json();
    writeln!(stream, "{line}").map_err(|e| format!("IPC write failed: {e}"))?;
    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    reader
        .read_line(&mut resp)
        .map_err(|e| format!("IPC read failed: {e}"))?;
    Ok(resp.trim().to_string())
}

pub fn run_watch_client() -> Result<(), String> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path).map_err(|e| {
        format!(
            "Cannot connect to omarchy-rog daemon at {}: {e}",
            path.display()
        )
    })?;
    writeln!(stream, "{}", IpcRequest::Watch.to_json())
        .map_err(|e| format!("IPC write failed: {e}"))?;
    let reader = BufReader::new(stream);
    let mut stdout = std::io::stdout();
    for line in reader.lines() {
        let line = line.map_err(|e| format!("Watch read failed: {e}"))?;
        if !line.trim().is_empty() {
            let _ = writeln!(stdout, "{line}");
            let _ = stdout.flush();
        }
    }
    Ok(())
}
