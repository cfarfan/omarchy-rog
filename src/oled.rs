//! OLED display detection (via eDP EDID & DMI) and OLED Care controls for Hyprland:
//! - Flicker-free software dimming via hyprsunset gamma
//! - Target Mode (dim inactive windows via Hyprland decoration:dim_inactive)
//! - Refresh rate switching (e.g. 60Hz <-> 240Hz)
//! - Instant DPMS panel off (zero-burn-in blackout / TCON pixel refresh)

use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::json;

#[derive(Debug, Clone)]
pub struct OledState {
    pub available: bool,
    pub panel_model: String,
    pub monitor_name: String,
    pub refresh_hz: u32,
    pub available_hz: Vec<u32>,
    pub dim_pct: u8,
    pub target_mode: bool,
}

impl Default for OledState {
    fn default() -> Self {
        Self {
            available: false,
            panel_model: String::new(),
            monitor_name: String::new(),
            refresh_hz: 0,
            available_hz: Vec::new(),
            dim_pct: 100,
            target_mode: false,
        }
    }
}

/// Detect whether the internal eDP panel is an OLED display by parsing its raw EDID
/// (Samsung `ATNA*` AMOLED panels, explicit `OLED`/`AMOLED` descriptors) with DMI fallback
/// for known ASUS ROG OLED boards.
pub fn detect_oled_panel() -> (bool, String) {
    let mut best_model = String::new();

    if let Ok(rd) = fs::read_dir("/sys/class/drm") {
        let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();

        for path in paths {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if !name.contains("-eDP-") {
                continue;
            }
            let Ok(edid) = fs::read(path.join("edid")) else {
                continue;
            };
            if edid.len() < 128 {
                continue;
            }

            let mfg_raw = u16::from_be_bytes([edid[8], edid[9]]);
            let mfg = format!(
                "{}{}{}",
                (((mfg_raw >> 10) & 0x1F) as u8 + 64) as char,
                (((mfg_raw >> 5) & 0x1F) as u8 + 64) as char,
                ((mfg_raw & 0x1F) as u8 + 64) as char,
            );

            let mut strings = Vec::new();
            for off in [54usize, 72, 90, 108] {
                let blk = &edid[off..off + 18];
                if blk[0] == 0 && blk[1] == 0 && blk[2] == 0 && matches!(blk[3], 0xFC | 0xFE | 0xFF)
                {
                    let s: String = blk[5..]
                        .iter()
                        .take_while(|&&b| b != 0x0A && b != 0x00)
                        .filter(|&&b| (0x20..=0x7E).contains(&b))
                        .map(|&b| b as char)
                        .collect();
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        strings.push(trimmed.to_string());
                    }
                }
            }

            let joined = strings.join(" ");
            let upper = joined.to_ascii_uppercase();
            let model_str = if let Some(last) = strings.last() {
                format!("{mfg} {last}")
            } else {
                mfg.clone()
            };

            if upper.contains("ATNA") || upper.contains("OLED") || upper.contains("AMOLED") {
                return (true, model_str);
            }
            if best_model.is_empty() {
                best_model = model_str;
            }
        }
    }

    // Fallback: known ASUS ROG/ProArt OLED-only board families
    let board = fs::read_to_string("/sys/class/dmi/id/board_name")
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let known_oled_boards = ["GU605", "GA403", "GA605", "HN7306", "H7606"];
    if known_oled_boards.iter().any(|b| board.contains(b)) {
        let label = if best_model.is_empty() {
            "ASUS ROG OLED".to_string()
        } else {
            best_model
        };
        return (true, label);
    }

    (false, best_model)
}

#[derive(Debug, Clone)]
pub struct EdpMonitorInfo {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub scale: String,
    pub available_hz: Vec<u32>,
}

/// Parse internal eDP monitor info from `hyprctl monitors -j` without external JSON crates.
pub fn query_edp_monitor() -> Option<EdpMonitorInfo> {
    let out = Command::new("hyprctl").args(["monitors", "-j"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);

    // Split top-level monitor objects (column-0 `{` in `hyprctl monitors -j` output)
    for chunk in text.split("\n{") {
        let Some(name) = json::get_str(chunk, "name") else {
            continue;
        };
        if !name.starts_with("eDP") {
            continue;
        }
        let width = json::get_i64(chunk, "width").unwrap_or(2560).max(1) as u32;
        let height = json::get_i64(chunk, "height").unwrap_or(1600).max(1) as u32;
        let refresh_hz = extract_float(chunk, "refreshRate")
            .map(|f| f.round() as u32)
            .unwrap_or(60);
        let scale = extract_float(chunk, "scale")
            .map(|f| format!("{f:.2}").trim_end_matches('0').trim_end_matches('.').to_string())
            .unwrap_or_else(|| "1".to_string());

        let mut available_hz = Vec::new();
        let res_prefix = format!("{width}x{height}@");
        let mut pos = 0;
        while let Some(idx) = chunk[pos..].find(&res_prefix) {
            let start = pos + idx + res_prefix.len();
            let tail = &chunk[start..];
            let end = tail
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(0);
            if end > 0 {
                if let Ok(hz) = tail[..end].parse::<f64>() {
                    let r = hz.round() as u32;
                    if r >= 30 && !available_hz.contains(&r) {
                        available_hz.push(r);
                    }
                }
            }
            pos = start;
        }
        available_hz.sort_unstable();
        if available_hz.is_empty() {
            available_hz.push(refresh_hz);
        }

        return Some(EdpMonitorInfo {
            name,
            width,
            height,
            refresh_hz,
            scale,
            available_hz,
        });
    }
    None
}

fn extract_float(json_chunk: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\"");
    let idx = json_chunk.find(&needle)?;
    let rest = json_chunk[idx + needle.len()..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
        .unwrap_or(rest.len());
    rest[..end].parse::<f64>().ok()
}

fn hyprctl_ok(args: &[&str]) -> bool {
    let Ok(out) = Command::new("hyprctl").args(args).output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let trimmed = text.trim();
    trimmed == "ok" || trimmed.is_empty()
}

pub fn set_refresh_rate(hz: u32) -> Result<u32, String> {
    let info = query_edp_monitor()
        .ok_or_else(|| "Internal eDP monitor not found in Hyprland".to_string())?;
    let target = if info.available_hz.contains(&hz) {
        hz
    } else {
        *info
            .available_hz
            .iter()
            .min_by_key(|&&v| v.abs_diff(hz))
            .unwrap_or(&hz)
    };
    let lua = format!(
        r#"hl.monitor({{ output = "{}", mode = "{}x{}@{}", position = "auto", scale = {} }})"#,
        info.name, info.width, info.height, target, info.scale
    );
    if hyprctl_ok(&["eval", &lua]) {
        return Ok(target);
    }
    let spec = format!(
        "{},{}x{}@{},auto,{}",
        info.name, info.width, info.height, target, info.scale
    );
    if hyprctl_ok(&["keyword", "monitor", &spec]) {
        return Ok(target);
    }
    Err(format!("Failed to set monitor refresh rate to {target}Hz"))
}

pub fn set_target_mode(enabled: bool) -> Result<(), String> {
    let lua = if enabled {
        "hl.config({ decoration = { dim_inactive = true, dim_strength = 0.28 } })"
    } else {
        "hl.config({ decoration = { dim_inactive = false } })"
    };
    if hyprctl_ok(&["eval", lua]) {
        return Ok(());
    }
    let val = if enabled { "true" } else { "false" };
    if hyprctl_ok(&["keyword", "decoration:dim_inactive", val]) {
        if enabled {
            let _ = hyprctl_ok(&["keyword", "decoration:dim_strength", "0.28"]);
        }
        return Ok(());
    }
    Err("Failed to toggle OLED Target Mode".into())
}

pub fn turn_screen_off(monitor_name: &str) -> Result<(), String> {
    let lua = if monitor_name.is_empty() {
        r#"hl.dsp.dpms("off")"#.to_string()
    } else {
        format!(r#"hl.dsp.dpms("off", "{monitor_name}")"#)
    };
    if hyprctl_ok(&["eval", &lua]) {
        return Ok(());
    }
    let mut args = vec!["dispatch", "dpms", "off"];
    if !monitor_name.is_empty() {
        args.push(monitor_name);
    }
    if hyprctl_ok(&args) {
        return Ok(());
    }
    Err("Failed to turn off display (DPMS off)".into())
}

/// Apply flicker-free software dimming via `hyprsunset` gamma (30..=100%).
/// Uses an existing `hyprsunset` instance via `hyprctl hyprsunset gamma` if running;
/// otherwise manages a lightweight `hyprsunset -i -g <pct>` child process.
pub fn apply_flicker_free_dim(pct: u8, managed_child: &mut Option<Child>) -> Result<u8, String> {
    let clamped = pct.clamp(30, 100);

    // If an external or existing hyprsunset IPC is listening, update it directly
    if let Ok(st) = Command::new("hyprctl")
        .args(["hyprsunset", "gamma", &clamped.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        if st.success() {
            if clamped == 100 {
                if let Some(mut child) = managed_child.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            return Ok(clamped);
        }
    }

    // Stop any previously spawned child before restarting or disabling
    if let Some(mut child) = managed_child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }

    if clamped == 100 {
        return Ok(100);
    }

    let child = Command::new("hyprsunset")
        .args(["-i", "-g", &clamped.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to start hyprsunset: {e}"))?;
    *managed_child = Some(child);
    Ok(clamped)
}
