//! Direct Linux sysfs driver for ASUS ROG laptops (asus-nb-wmi, asus-armoury,
//! platform-profile, hwmon sensors & custom 8-point fan curves, battery charge limit,
//! and keyboard backlight brightness).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct ArmouryAttr {
    pub name: String,
    pub value: i32,
    pub min: Option<i32>,
    pub max: Option<i32>,
    pub possible: Vec<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanPoint {
    pub temp: u8,
    pub pwm_pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FanCurve {
    pub enabled: bool,
    pub points: [FanPoint; 8],
}

impl FanCurve {
    pub fn preset(name: &str) -> Option<[FanPoint; 8]> {
        match name.trim().to_ascii_lowercase().as_str() {
            "silent" | "quiet" => Some([
                FanPoint { temp: 45, pwm_pct: 0 },
                FanPoint { temp: 55, pwm_pct: 5 },
                FanPoint { temp: 62, pwm_pct: 12 },
                FanPoint { temp: 68, pwm_pct: 22 },
                FanPoint { temp: 74, pwm_pct: 32 },
                FanPoint { temp: 80, pwm_pct: 45 },
                FanPoint { temp: 86, pwm_pct: 60 },
                FanPoint { temp: 92, pwm_pct: 75 },
            ]),
            "balanced" => Some([
                FanPoint { temp: 45, pwm_pct: 8 },
                FanPoint { temp: 55, pwm_pct: 15 },
                FanPoint { temp: 63, pwm_pct: 25 },
                FanPoint { temp: 70, pwm_pct: 38 },
                FanPoint { temp: 76, pwm_pct: 52 },
                FanPoint { temp: 82, pwm_pct: 68 },
                FanPoint { temp: 88, pwm_pct: 82 },
                FanPoint { temp: 93, pwm_pct: 95 },
            ]),
            "aggressive" | "performance" | "turbo" => Some([
                FanPoint { temp: 40, pwm_pct: 20 },
                FanPoint { temp: 50, pwm_pct: 32 },
                FanPoint { temp: 58, pwm_pct: 45 },
                FanPoint { temp: 65, pwm_pct: 60 },
                FanPoint { temp: 72, pwm_pct: 75 },
                FanPoint { temp: 78, pwm_pct: 88 },
                FanPoint { temp: 84, pwm_pct: 96 },
                FanPoint { temp: 90, pwm_pct: 100 },
            ]),
            "max" => Some([
                FanPoint { temp: 35, pwm_pct: 60 },
                FanPoint { temp: 45, pwm_pct: 75 },
                FanPoint { temp: 55, pwm_pct: 85 },
                FanPoint { temp: 62, pwm_pct: 92 },
                FanPoint { temp: 68, pwm_pct: 100 },
                FanPoint { temp: 74, pwm_pct: 100 },
                FanPoint { temp: 80, pwm_pct: 100 },
                FanPoint { temp: 85, pwm_pct: 100 },
            ]),
            _ => None,
        }
    }

    pub fn parse_points(s: &str) -> Option<[FanPoint; 8]> {
        let mut pts = [FanPoint { temp: 50, pwm_pct: 20 }; 8];
        let parts: Vec<&str> = s.split(',').map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        if parts.len() != 8 {
            return None;
        }
        for (i, part) in parts.iter().enumerate() {
            let (t, p) = part.split_once(':')?;
            let temp = t.trim().trim_end_matches('c').trim_end_matches('C').parse::<u8>().ok()?;
            let pwm_pct = p.trim().trim_end_matches('%').parse::<u8>().ok()?.min(100);
            pts[i] = FanPoint { temp, pwm_pct };
        }
        Some(pts)
    }

    pub fn format_points(points: &[FanPoint; 8]) -> String {
        points
            .iter()
            .map(|p| format!("{}:{}", p.temp, p.pwm_pct))
            .collect::<Vec<_>>()
            .join(",")
    }
}

#[derive(Debug, Clone)]
pub struct HardwareSnapshot {
    pub product_name: String,
    pub platform_profile: String,
    pub platform_choices: Vec<String>,
    pub battery_pct: Option<u8>,
    pub battery_status: String,
    pub charge_limit: Option<u8>,
    pub kbd_brightness: Option<u8>,
    pub kbd_max_brightness: u8,
    pub cpu_temp_c: Option<i32>,
    pub gpu_temp_c: Option<i32>,
    pub cpu_fan_rpm: Option<u32>,
    pub gpu_fan_rpm: Option<u32>,
    pub armoury: BTreeMap<String, ArmouryAttr>,
    pub pending_reboot: bool,
    pub cpu_fan_curve: Option<FanCurve>,
    pub gpu_fan_curve: Option<FanCurve>,
}

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn read_i32(path: &Path) -> Option<i32> {
    read_trim(path)?.parse::<i32>().ok()
}

fn write_sysfs(path: &Path, val: &str) -> Result<(), String> {
    fs::write(path, val).map_err(|e| format!("Failed writing '{val}' to {}: {e}", path.display()))
}

pub fn product_name() -> String {
    let raw = read_trim(Path::new("/sys/class/dmi/id/product_name"))
        .unwrap_or_else(|| "ASUS ROG".to_string());
    raw.split('_').next().unwrap_or(&raw).to_string()
}

fn find_platform_profile_dir() -> Option<PathBuf> {
    let base = Path::new("/sys/devices/platform/asus-nb-wmi/platform-profile");
    if let Ok(rd) = fs::read_dir(base) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.join("profile").exists() {
                return Some(p);
            }
        }
    }
    let acpi = Path::new("/sys/firmware/acpi/platform_profile");
    if acpi.exists() {
        return Some(PathBuf::from("/sys/firmware/acpi"));
    }
    None
}

pub fn get_platform_profile() -> (String, Vec<String>) {
    let Some(dir) = find_platform_profile_dir() else {
        return ("balanced".into(), vec!["quiet".into(), "balanced".into(), "performance".into()]);
    };
    let (prof_path, choices_path) = if dir.join("profile").exists() {
        (dir.join("profile"), dir.join("choices"))
    } else {
        (dir.join("platform_profile"), dir.join("platform_profile_choices"))
    };
    let current = read_trim(&prof_path).unwrap_or_else(|| "balanced".into());
    let choices: Vec<String> = read_trim(&choices_path)
        .unwrap_or_else(|| "quiet balanced performance".into())
        .split_whitespace()
        .map(String::from)
        .collect();
    (current, choices)
}

pub fn set_platform_profile(name: &str) -> Result<(), String> {
    let norm = match name.trim().to_ascii_lowercase().as_str() {
        "quiet" | "silent" => "quiet",
        "balanced" | "normal" => "balanced",
        "performance" | "turbo" | "perf" => "performance",
        other => return Err(format!("Unknown platform profile '{other}'")),
    };
    let dir = find_platform_profile_dir()
        .ok_or_else(|| "ASUS platform_profile sysfs not found".to_string())?;
    let prof_path = if dir.join("profile").exists() {
        dir.join("profile")
    } else {
        dir.join("platform_profile")
    };
    write_sysfs(&prof_path, norm)
}

fn find_battery_dir() -> Option<PathBuf> {
    let rd = fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("BAT") {
            return Some(entry.path());
        }
    }
    None
}

pub fn get_battery_info() -> (Option<u8>, String, Option<u8>) {
    let Some(dir) = find_battery_dir() else {
        return (None, String::new(), None);
    };
    let cap = read_i32(&dir.join("capacity")).map(|v| v.clamp(0, 100) as u8);
    let status = read_trim(&dir.join("status")).unwrap_or_default();
    let limit = read_i32(&dir.join("charge_control_end_threshold")).map(|v| v.clamp(0, 100) as u8);
    (cap, status, limit)
}

pub fn set_charge_limit(limit: u8) -> Result<(), String> {
    let clamped = limit.clamp(40, 100);
    let dir = find_battery_dir().ok_or_else(|| "Battery sysfs not found".to_string())?;
    let path = dir.join("charge_control_end_threshold");
    if !path.exists() {
        return Err("charge_control_end_threshold not supported".to_string());
    }
    write_sysfs(&path, &clamped.to_string())
}

const KBD_LED_DIR: &str = "/sys/class/leds/asus::kbd_backlight";

pub fn get_kbd_brightness() -> (Option<u8>, u8) {
    let dir = Path::new(KBD_LED_DIR);
    let cur = read_i32(&dir.join("brightness")).map(|v| v.clamp(0, 255) as u8);
    let max = read_i32(&dir.join("max_brightness")).unwrap_or(3).clamp(1, 255) as u8;
    (cur, max)
}

pub fn set_kbd_brightness(level: u8) -> Result<(), String> {
    let dir = Path::new(KBD_LED_DIR);
    let max = read_i32(&dir.join("max_brightness")).unwrap_or(3).clamp(1, 255) as u8;
    let clamped = level.min(max);
    write_sysfs(&dir.join("brightness"), &clamped.to_string())
}

const ARMOURY_DIR: &str = "/sys/class/firmware-attributes/asus-armoury/attributes";

pub fn read_armoury_attrs() -> (BTreeMap<String, ArmouryAttr>, bool) {
    let mut map = BTreeMap::new();
    let mut pending_reboot = false;
    let base = Path::new(ARMOURY_DIR);
    let Ok(rd) = fs::read_dir(base) else {
        return (map, pending_reboot);
    };

    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if name == "pending_reboot" {
            pending_reboot = read_i32(&path).unwrap_or(0) != 0;
            continue;
        }
        if !path.is_dir() {
            continue;
        }
        let Some(value) = read_i32(&path.join("current_value")) else {
            continue;
        };
        let min = read_i32(&path.join("min_value"));
        let max = read_i32(&path.join("max_value"));
        let possible: Vec<i32> = read_trim(&path.join("possible_values"))
            .unwrap_or_default()
            .split(';')
            .filter_map(|s| s.trim().parse::<i32>().ok())
            .collect();
        map.insert(
            name.clone(),
            ArmouryAttr {
                name,
                value,
                min,
                max,
                possible,
            },
        );
    }
    (map, pending_reboot)
}

pub fn set_armoury_attr(attr: &str, value: i32) -> Result<(), String> {
    if !attr.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("Invalid armoury attribute '{attr}'"));
    }
    let dir = Path::new(ARMOURY_DIR).join(attr);
    let path = dir.join("current_value");
    if !path.exists() {
        return Err(format!("Armoury attribute '{attr}' not available"));
    }
    let mut val = value;
    if let Some(min) = read_i32(&dir.join("min_value")) {
        val = val.max(min);
    }
    if let Some(max) = read_i32(&dir.join("max_value")) {
        val = val.min(max);
    }
    write_sysfs(&path, &val.to_string())
}

fn find_hwmon_by_name(target: &str) -> Option<PathBuf> {
    let rd = fs::read_dir("/sys/class/hwmon").ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if read_trim(&p.join("name")).as_deref() == Some(target) {
            return Some(p);
        }
    }
    None
}

pub fn read_fan_rpms() -> (Option<u32>, Option<u32>) {
    let Some(dir) = find_hwmon_by_name("asus") else {
        return (None, None);
    };
    let f1 = read_i32(&dir.join("fan1_input")).map(|v| v.max(0) as u32);
    let f2 = read_i32(&dir.join("fan2_input")).map(|v| v.max(0) as u32);
    (f1, f2)
}

pub fn read_cpu_temp() -> Option<i32> {
    for name in ["coretemp", "k10temp", "zenpower", "acpitz"] {
        if let Some(dir) = find_hwmon_by_name(name) {
            if let Some(mc) = read_i32(&dir.join("temp1_input")) {
                return Some(mc / 1000);
            }
        }
    }
    None
}

pub fn read_gpu_temp(dgpu_disabled: bool) -> Option<i32> {
    if dgpu_disabled {
        return None;
    }
    let out = Command::new("nvidia-smi")
        .args(["--query-gpu=temperature.gpu", "--format=csv,noheader,nounits"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let first = s.lines().next()?.trim();
    first.parse::<f32>().ok().map(|v| v.round() as i32)
}

fn read_single_fan_curve(dir: &Path, channel: u8) -> Option<FanCurve> {
    let enable = read_i32(&dir.join(format!("pwm{channel}_enable")))?;
    let mut points = [FanPoint { temp: 50, pwm_pct: 20 }; 8];
    for i in 1..=8 {
        let temp = read_i32(&dir.join(format!("pwm{channel}_auto_point{i}_temp")))?
            .clamp(0, 120) as u8;
        let pwm = read_i32(&dir.join(format!("pwm{channel}_auto_point{i}_pwm")))?
            .clamp(0, 255);
        let pct = ((pwm * 100 + 127) / 255).clamp(0, 100) as u8;
        points[i - 1] = FanPoint { temp, pwm_pct: pct };
    }
    Some(FanCurve {
        enabled: enable == 1,
        points,
    })
}

pub fn read_fan_curves() -> (Option<FanCurve>, Option<FanCurve>) {
    let Some(dir) = find_hwmon_by_name("asus_custom_fan_curve") else {
        return (None, None);
    };
    (
        read_single_fan_curve(&dir, 1),
        read_single_fan_curve(&dir, 2),
    )
}

pub fn set_fan_curve(channel: u8, enabled: bool, points: Option<[FanPoint; 8]>) -> Result<(), String> {
    let dir = find_hwmon_by_name("asus_custom_fan_curve")
        .ok_or_else(|| "asus_custom_fan_curve hwmon not found".to_string())?;
    if let Some(pts) = points {
        for (idx, pt) in pts.iter().enumerate() {
            let n = idx + 1;
            let raw_pwm = ((pt.pwm_pct.min(100) as u32) * 255 / 100) as u8;
            write_sysfs(
                &dir.join(format!("pwm{channel}_auto_point{n}_temp")),
                &pt.temp.clamp(20, 105).to_string(),
            )?;
            write_sysfs(
                &dir.join(format!("pwm{channel}_auto_point{n}_pwm")),
                &raw_pwm.to_string(),
            )?;
        }
    }
    // 1 = custom fan curve active, 2 = auto/default ASUS curve
    write_sysfs(
        &dir.join(format!("pwm{channel}_enable")),
        if enabled { "1" } else { "2" },
    )
}

pub fn read_hardware_snapshot(poll_gpu_temp: bool) -> HardwareSnapshot {
    let (platform_profile, platform_choices) = get_platform_profile();
    let (battery_pct, battery_status, charge_limit) = get_battery_info();
    let (kbd_brightness, kbd_max_brightness) = get_kbd_brightness();
    let (armoury, pending_reboot) = read_armoury_attrs();
    let dgpu_disabled = armoury.get("dgpu_disable").map(|a| a.value != 0).unwrap_or(false);
    let (cpu_fan_rpm, gpu_fan_rpm) = read_fan_rpms();
    let cpu_temp_c = read_cpu_temp();
    let gpu_temp_c = if poll_gpu_temp {
        read_gpu_temp(dgpu_disabled)
    } else {
        None
    };
    let (cpu_fan_curve, gpu_fan_curve) = read_fan_curves();

    HardwareSnapshot {
        product_name: product_name(),
        platform_profile,
        platform_choices,
        battery_pct,
        battery_status,
        charge_limit,
        kbd_brightness,
        kbd_max_brightness,
        cpu_temp_c,
        gpu_temp_c,
        cpu_fan_rpm,
        gpu_fan_rpm,
        armoury,
        pending_reboot,
        cpu_fan_curve,
        gpu_fan_curve,
    }
}
