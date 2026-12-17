//! Zero-dependency TOML config loader/saver for ~/.config/omarchy-rog/config.toml.

use std::env;
use std::fs;
use std::path::PathBuf;

use crate::aura::{AuraMode, AuraSpeed};
use crate::slash::SlashMode;
use crate::sysfs::{FanCurve, FanPoint};

#[derive(Debug, Clone, Default)]
pub struct ProfileSettings {
    pub platform_profile: Option<String>,
    pub charge_limit: Option<u8>,
    pub kbd_brightness: Option<u8>,
    pub aura_mode: Option<String>,
    pub aura_color1: Option<String>,
    pub aura_color2: Option<String>,
    pub aura_speed: Option<String>,
    pub slash_enabled: Option<bool>,
    pub slash_mode: Option<String>,
    pub slash_brightness: Option<u8>,
    pub slash_interval: Option<u8>,
    pub ppt_pl1_spl: Option<i32>,
    pub ppt_pl2_sppt: Option<i32>,
    pub nv_dynamic_boost: Option<i32>,
    pub nv_temp_target: Option<i32>,
    pub panel_overdrive: Option<bool>,
    pub boot_sound: Option<bool>,
    pub cpu_fan_custom: Option<bool>,
    pub cpu_fan_curve: Option<String>,
    pub gpu_fan_custom: Option<bool>,
    pub gpu_fan_curve: Option<String>,
    pub oled_dim_pct: Option<u8>,
    pub oled_target_mode: Option<bool>,
    pub oled_refresh_hz: Option<u32>,
    pub temp_unit: Option<String>,
}

impl ProfileSettings {
    pub fn merged_with(&self, overlay: &ProfileSettings) -> ProfileSettings {
        ProfileSettings {
            platform_profile: overlay.platform_profile.clone().or_else(|| self.platform_profile.clone()),
            charge_limit: overlay.charge_limit.or(self.charge_limit),
            kbd_brightness: overlay.kbd_brightness.or(self.kbd_brightness),
            aura_mode: overlay.aura_mode.clone().or_else(|| self.aura_mode.clone()),
            aura_color1: overlay.aura_color1.clone().or_else(|| self.aura_color1.clone()),
            aura_color2: overlay.aura_color2.clone().or_else(|| self.aura_color2.clone()),
            aura_speed: overlay.aura_speed.clone().or_else(|| self.aura_speed.clone()),
            slash_enabled: overlay.slash_enabled.or(self.slash_enabled),
            slash_mode: overlay.slash_mode.clone().or_else(|| self.slash_mode.clone()),
            slash_brightness: overlay.slash_brightness.or(self.slash_brightness),
            slash_interval: overlay.slash_interval.or(self.slash_interval),
            ppt_pl1_spl: overlay.ppt_pl1_spl.or(self.ppt_pl1_spl),
            ppt_pl2_sppt: overlay.ppt_pl2_sppt.or(self.ppt_pl2_sppt),
            nv_dynamic_boost: overlay.nv_dynamic_boost.or(self.nv_dynamic_boost),
            nv_temp_target: overlay.nv_temp_target.or(self.nv_temp_target),
            panel_overdrive: overlay.panel_overdrive.or(self.panel_overdrive),
            boot_sound: overlay.boot_sound.or(self.boot_sound),
            cpu_fan_custom: overlay.cpu_fan_custom.or(self.cpu_fan_custom),
            cpu_fan_curve: overlay.cpu_fan_curve.clone().or_else(|| self.cpu_fan_curve.clone()),
            gpu_fan_custom: overlay.gpu_fan_custom.or(self.gpu_fan_custom),
            gpu_fan_curve: overlay.gpu_fan_curve.clone().or_else(|| self.gpu_fan_curve.clone()),
            oled_dim_pct: overlay.oled_dim_pct.or(self.oled_dim_pct),
            oled_target_mode: overlay.oled_target_mode.or(self.oled_target_mode),
            oled_refresh_hz: overlay.oled_refresh_hz.or(self.oled_refresh_hz),
            temp_unit: overlay.temp_unit.clone().or_else(|| self.temp_unit.clone()),
        }
    }

    pub fn parsed_aura(&self) -> (AuraMode, String, String, AuraSpeed) {
        let mode = self
            .aura_mode
            .as_deref()
            .and_then(AuraMode::from_str_name)
            .unwrap_or(AuraMode::Static);
        let c1 = self
            .aura_color1
            .clone()
            .unwrap_or_else(|| "#FF2A2A".to_string());
        let c2 = self
            .aura_color2
            .clone()
            .unwrap_or_else(|| "#00D4FF".to_string());
        let speed = self
            .aura_speed
            .as_deref()
            .and_then(AuraSpeed::from_str_name)
            .unwrap_or(AuraSpeed::Normal);
        (mode, c1, c2, speed)
    }

    pub fn parsed_slash(&self) -> (bool, SlashMode, u8, u8) {
        let enabled = self.slash_enabled.unwrap_or(true);
        let mode = self
            .slash_mode
            .as_deref()
            .and_then(SlashMode::from_str_name)
            .unwrap_or(SlashMode::Flow);
        let brightness = self.slash_brightness.unwrap_or(128);
        let interval = self.slash_interval.unwrap_or(2).min(5);
        (enabled, mode, brightness, interval)
    }

    pub fn parsed_cpu_curve(&self) -> Option<[FanPoint; 8]> {
        self.cpu_fan_curve.as_deref().and_then(FanCurve::parse_points)
    }

    pub fn parsed_gpu_curve(&self) -> Option<[FanPoint; 8]> {
        self.gpu_fan_curve.as_deref().and_then(FanCurve::parse_points)
    }
}

#[derive(Debug, Clone)]
pub struct AppProfile {
    pub name: String,
    pub class_pattern: String,
    pub settings: ProfileSettings,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub default: ProfileSettings,
    pub profiles: Vec<AppProfile>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default: ProfileSettings {
                platform_profile: Some("balanced".into()),
                charge_limit: Some(80),
                kbd_brightness: Some(2),
                aura_mode: Some("static".into()),
                aura_color1: Some("#FF2A2A".into()),
                aura_color2: Some("#00D4FF".into()),
                aura_speed: Some("normal".into()),
                slash_enabled: Some(true),
                slash_mode: Some("Flow".into()),
                slash_brightness: Some(128),
                slash_interval: Some(2),
                ..Default::default()
            },
            profiles: vec![AppProfile {
                name: "Gaming".into(),
                class_pattern: "(?i)(steam_app_|gamescope|cs2|dota2|AoE2DE)".into(),
                settings: ProfileSettings {
                    platform_profile: Some("performance".into()),
                    panel_overdrive: Some(true),
                    aura_mode: Some("breathe".into()),
                    aura_color1: Some("#FF1E38".into()),
                    slash_mode: Some("Pulse".into()),
                    ..Default::default()
                },
            }],
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config")
        });
    base.join("omarchy-rog").join("config.toml")
}

impl AppConfig {
    pub fn load_or_create() -> Self {
        let path = config_path();
        if let Ok(text) = fs::read_to_string(&path) {
            return Self::parse(&text);
        }
        let cfg = Self::default();
        let _ = cfg.save();
        cfg
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir config dir: {e}"))?;
        }
        let content = self.to_toml();
        fs::write(&path, content).map_err(|e| format!("write {}: {e}", path.display()))
    }

    pub fn profile_names(&self) -> Vec<String> {
        let mut names = vec!["default".to_string()];
        for p in &self.profiles {
            names.push(p.name.clone());
        }
        names
    }

    pub fn settings_mut(&mut self, name: &str) -> Option<&mut ProfileSettings> {
        if name == "default" {
            Some(&mut self.default)
        } else {
            self.profiles
                .iter_mut()
                .find(|p| p.name.eq_ignore_ascii_case(name))
                .map(|p| &mut p.settings)
        }
    }

    pub fn effective_settings(&self, name: &str) -> ProfileSettings {
        if name == "default" {
            return self.default.clone();
        }
        if let Some(p) = self.profiles.iter().find(|p| p.name.eq_ignore_ascii_case(name)) {
            self.default.merged_with(&p.settings)
        } else {
            self.default.clone()
        }
    }

    pub fn match_window_class(&self, class: &str) -> Option<&AppProfile> {
        if class.is_empty() {
            return None;
        }
        self.profiles
            .iter()
            .find(|p| !p.class_pattern.is_empty() && pattern_matches(&p.class_pattern, class))
    }

    fn parse(text: &str) -> Self {
        let mut cfg = AppConfig {
            default: ProfileSettings::default(),
            profiles: Vec::new(),
        };

        enum Section {
            None,
            Default,
            Profile(usize),
        }
        let mut sec = Section::None;

        for raw_line in text.lines() {
            let line = strip_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line == "[default]" {
                sec = Section::Default;
                continue;
            }
            if line == "[[profile]]" {
                cfg.profiles.push(AppProfile {
                    name: format!("Profile{}", cfg.profiles.len() + 1),
                    class_pattern: String::new(),
                    settings: ProfileSettings::default(),
                });
                sec = Section::Profile(cfg.profiles.len() - 1);
                continue;
            }
            if line.starts_with('[') {
                sec = Section::None;
                continue;
            }

            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = unquote(v.trim());

            match sec {
                Section::Default => apply_kv(&mut cfg.default, key, &val),
                Section::Profile(idx) => {
                    if let Some(p) = cfg.profiles.get_mut(idx) {
                        match key {
                            "name" => p.name = val,
                            "class" => p.class_pattern = val,
                            _ => apply_kv(&mut p.settings, key, &val),
                        }
                    }
                }
                Section::None => {}
            }
        }
        cfg
    }

    fn to_toml(&self) -> String {
        let mut out = String::new();
        out.push_str("# omarchy-rog configuration\n\n[default]\n");
        write_settings_toml(&mut out, &self.default);
        for p in &self.profiles {
            out.push_str("\n[[profile]]\n");
            out.push_str(&format!("name = {}\n", quote(&p.name)));
            out.push_str(&format!("class = {}\n", quote(&p.class_pattern)));
            write_settings_toml(&mut out, &p.settings);
        }
        out
    }
}

fn apply_kv(s: &mut ProfileSettings, key: &str, val: &str) {
    match key {
        "platform_profile" => s.platform_profile = Some(val.to_string()),
        "charge_limit" => s.charge_limit = val.parse().ok(),
        "kbd_brightness" => s.kbd_brightness = val.parse().ok(),
        "aura_mode" => s.aura_mode = Some(val.to_string()),
        "aura_color1" => s.aura_color1 = Some(val.to_string()),
        "aura_color2" => s.aura_color2 = Some(val.to_string()),
        "aura_speed" => s.aura_speed = Some(val.to_string()),
        "slash_enabled" => s.slash_enabled = parse_bool(val),
        "slash_mode" => s.slash_mode = Some(val.to_string()),
        "slash_brightness" => s.slash_brightness = val.parse().ok(),
        "slash_interval" => s.slash_interval = val.parse().ok(),
        "ppt_pl1_spl" => s.ppt_pl1_spl = val.parse().ok(),
        "ppt_pl2_sppt" => s.ppt_pl2_sppt = val.parse().ok(),
        "nv_dynamic_boost" => s.nv_dynamic_boost = val.parse().ok(),
        "nv_temp_target" => s.nv_temp_target = val.parse().ok(),
        "panel_overdrive" => s.panel_overdrive = parse_bool(val),
        "boot_sound" => s.boot_sound = parse_bool(val),
        "cpu_fan_custom" => s.cpu_fan_custom = parse_bool(val),
        "cpu_fan_curve" => s.cpu_fan_curve = Some(val.to_string()),
        "gpu_fan_custom" => s.gpu_fan_custom = parse_bool(val),
        "gpu_fan_curve" => s.gpu_fan_curve = Some(val.to_string()),
        "oled_dim_pct" => s.oled_dim_pct = val.parse().ok(),
        "oled_target_mode" => s.oled_target_mode = parse_bool(val),
        "oled_refresh_hz" => s.oled_refresh_hz = val.parse().ok(),
        "temp_unit" => s.temp_unit = Some(val.to_ascii_lowercase()),
        _ => {}
    }
}

fn write_settings_toml(out: &mut String, s: &ProfileSettings) {
    if let Some(v) = &s.platform_profile {
        out.push_str(&format!("platform_profile = {}\n", quote(v)));
    }
    if let Some(v) = s.charge_limit {
        out.push_str(&format!("charge_limit = {v}\n"));
    }
    if let Some(v) = s.kbd_brightness {
        out.push_str(&format!("kbd_brightness = {v}\n"));
    }
    if let Some(v) = &s.aura_mode {
        out.push_str(&format!("aura_mode = {}\n", quote(v)));
    }
    if let Some(v) = &s.aura_color1 {
        out.push_str(&format!("aura_color1 = {}\n", quote(v)));
    }
    if let Some(v) = &s.aura_color2 {
        out.push_str(&format!("aura_color2 = {}\n", quote(v)));
    }
    if let Some(v) = &s.aura_speed {
        out.push_str(&format!("aura_speed = {}\n", quote(v)));
    }
    if let Some(v) = s.slash_enabled {
        out.push_str(&format!("slash_enabled = {v}\n"));
    }
    if let Some(v) = &s.slash_mode {
        out.push_str(&format!("slash_mode = {}\n", quote(v)));
    }
    if let Some(v) = s.slash_brightness {
        out.push_str(&format!("slash_brightness = {v}\n"));
    }
    if let Some(v) = s.slash_interval {
        out.push_str(&format!("slash_interval = {v}\n"));
    }
    if let Some(v) = s.ppt_pl1_spl {
        out.push_str(&format!("ppt_pl1_spl = {v}\n"));
    }
    if let Some(v) = s.ppt_pl2_sppt {
        out.push_str(&format!("ppt_pl2_sppt = {v}\n"));
    }
    if let Some(v) = s.nv_dynamic_boost {
        out.push_str(&format!("nv_dynamic_boost = {v}\n"));
    }
    if let Some(v) = s.nv_temp_target {
        out.push_str(&format!("nv_temp_target = {v}\n"));
    }
    if let Some(v) = s.panel_overdrive {
        out.push_str(&format!("panel_overdrive = {v}\n"));
    }
    if let Some(v) = s.boot_sound {
        out.push_str(&format!("boot_sound = {v}\n"));
    }
    if let Some(v) = s.cpu_fan_custom {
        out.push_str(&format!("cpu_fan_custom = {v}\n"));
    }
    if let Some(v) = &s.cpu_fan_curve {
        out.push_str(&format!("cpu_fan_curve = {}\n", quote(v)));
    }
    if let Some(v) = s.gpu_fan_custom {
        out.push_str(&format!("gpu_fan_custom = {v}\n"));
    }
    if let Some(v) = &s.gpu_fan_curve {
        out.push_str(&format!("gpu_fan_curve = {}\n", quote(v)));
    }
    if let Some(v) = s.oled_dim_pct {
        out.push_str(&format!("oled_dim_pct = {v}\n"));
    }
    if let Some(v) = s.oled_target_mode {
        out.push_str(&format!("oled_target_mode = {v}\n"));
    }
    if let Some(v) = s.oled_refresh_hz {
        out.push_str(&format!("oled_refresh_hz = {v}\n"));
    }
    if let Some(v) = &s.temp_unit {
        out.push_str(&format!("temp_unit = {}\n", quote(v)));
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..i],
            _ => {}
        }
    }
    line
}

fn unquote(s: &str) -> String {
    if let Some(inner) = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        inner.replace("\\\"", "\"").replace("\\\\", "\\")
    } else {
        s.to_string()
    }
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Lightweight pattern matcher supporting `(?i)`, `^`, `$`, `(...)`, and `|` alternation.
fn pattern_matches(pattern: &str, text: &str) -> bool {
    let (case_insensitive, pat) = if let Some(rest) = pattern.strip_prefix("(?i)") {
        (true, rest)
    } else {
        (false, pattern)
    };
    let pat = pat
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(pat);

    let hay = if case_insensitive {
        text.to_ascii_lowercase()
    } else {
        text.to_string()
    };

    for alt in pat.split('|') {
        let mut token = alt.trim();
        let anchored_start = token.starts_with('^');
        if anchored_start {
            token = &token[1..];
        }
        let anchored_end = token.ends_with('$');
        if anchored_end {
            token = &token[..token.len() - 1];
        }
        if token.is_empty() {
            continue;
        }
        let needle = if case_insensitive {
            token.to_ascii_lowercase()
        } else {
            token.to_string()
        };
        let matched = match (anchored_start, anchored_end) {
            (true, true) => hay == needle,
            (true, false) => hay.starts_with(&needle),
            (false, true) => hay.ends_with(&needle),
            (false, false) => hay.contains(&needle),
        };
        if matched {
            return true;
        }
    }
    false
}
