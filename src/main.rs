mod aura;
mod config;
mod hyprland;
mod ipc;
mod json;
mod oled;
mod slash;
mod sysfs;
mod sysinfo;

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::Child;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use aura::{AuraMode, AuraSpeed, AuraState, apply_aura, find_aura_hidraw, normalize_hex};
use config::{AppConfig, AppProfile};
use ipc::{
    DaemonStatus, IpcRequest, IpcResponse, run_watch_client, send_request_raw, socket_path,
};
use oled::OledState;
use slash::{SlashMode, SlashState, apply_slash, find_slash_hidraw};
use sysfs::{FanCurve, HardwareSnapshot};
use sysinfo::SystemInfo;

struct DaemonState {
    config: AppConfig,
    popup_seq: u64,
    active_profile: String,
    manual_profile: Option<String>,
    active_window_class: String,
    aura: AuraState,
    slash: SlashState,
    slash_initialized: bool,
    oled: OledState,
    hyprsunset_child: Option<Child>,
    hw: HardwareSnapshot,
    sysinfo: SystemInfo,
    watchers: Vec<UnixStream>,
    last_sensor_poll: Instant,
}

impl DaemonState {
    fn new(config: AppConfig) -> Self {
        let (aura_mode, aura_c1, aura_c2, aura_speed) = config.default.parsed_aura();
        let (slash_en, slash_mode, slash_br, slash_int) = config.default.parsed_slash();
        let aura = AuraState {
            available: find_aura_hidraw().is_some(),
            mode: aura_mode,
            color1: aura_c1,
            color2: aura_c2,
            speed: aura_speed,
        };
        let slash = SlashState {
            available: find_slash_hidraw().is_some(),
            enabled: slash_en,
            mode: slash_mode,
            brightness: slash_br,
            interval: slash_int,
        };
        let (oled_available, panel_model) = oled::detect_oled_panel();
        let mut oled = OledState {
            available: oled_available,
            panel_model,
            dim_pct: config.default.oled_dim_pct.unwrap_or(100).clamp(30, 100),
            target_mode: config.default.oled_target_mode.unwrap_or(false),
            ..Default::default()
        };
        if oled.available {
            if let Some(info) = oled::query_edp_monitor() {
                oled.monitor_name = info.name;
                oled.refresh_hz = info.refresh_hz;
                oled.available_hz = info.available_hz;
            }
        }
        let hw = sysfs::read_hardware_snapshot(true);
        let dgpu_off = hw.armoury.get("dgpu_disable").map(|a| a.value != 0).unwrap_or(false);
        let sysinfo = sysinfo::collect(!dgpu_off);

        let mut st = Self {
            config,
            popup_seq: 0,
            active_profile: "default".into(),
            manual_profile: None,
            active_window_class: String::new(),
            aura,
            slash,
            slash_initialized: false,
            oled,
            hyprsunset_child: None,
            hw,
            sysinfo,
            watchers: Vec::new(),
            last_sensor_poll: Instant::now(),
        };
        st.apply_active_profile();
        st
    }

    fn refresh_hw(&mut self, poll_gpu: bool) {
        self.aura.available = find_aura_hidraw().is_some();
        self.slash.available = find_slash_hidraw().is_some();
        if self.oled.available {
            if let Some(info) = oled::query_edp_monitor() {
                self.oled.monitor_name = info.name;
                self.oled.refresh_hz = info.refresh_hz;
                self.oled.available_hz = info.available_hz;
            }
        }
        let prev_gpu_temp = self.hw.gpu_temp_c;
        self.hw = sysfs::read_hardware_snapshot(poll_gpu);
        if !poll_gpu {
            self.hw.gpu_temp_c = prev_gpu_temp;
        }
        let dgpu_off = self
            .hw
            .armoury
            .get("dgpu_disable")
            .map(|a| a.value != 0)
            .unwrap_or(false);
        self.sysinfo = sysinfo::collect(poll_gpu && !dgpu_off);
        self.last_sensor_poll = Instant::now();
    }

    fn status(&self) -> DaemonStatus {
        let temp_unit = self
            .config
            .default
            .temp_unit
            .as_deref()
            .filter(|u| *u == "f")
            .unwrap_or("c")
            .to_string();
        DaemonStatus {
            popup_seq: self.popup_seq,
            temp_unit,
            active_profile: self.active_profile.clone(),
            manual_profile: self.manual_profile.is_some(),
            active_window_class: self.active_window_class.clone(),
            profiles: self.config.profile_names(),
            open_windows: hyprland::list_open_window_classes(),
            hw: self.hw.clone(),
            aura: self.aura.clone(),
            slash: self.slash.clone(),
            oled: self.oled.clone(),
            sysinfo: self.sysinfo.clone(),
        }
    }

    fn broadcast(&mut self) {
        if self.watchers.is_empty() {
            return;
        }
        let resp = IpcResponse {
            ok: true,
            error: None,
            status: Some(self.status()),
        };
        let payload = format!("{}\n", resp.to_json());
        self.watchers
            .retain_mut(|stream| stream.write_all(payload.as_bytes()).is_ok());
    }

    fn add_watcher(&mut self, mut stream: UnixStream) {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
        let resp = IpcResponse {
            ok: true,
            error: None,
            status: Some(self.status()),
        };
        if writeln!(stream, "{}", resp.to_json()).is_ok() {
            self.watchers.push(stream);
        }
    }

    fn apply_active_profile(&mut self) {
        let eff = self.config.effective_settings(&self.active_profile);

        if let Some(ref perf) = eff.platform_profile {
            let _ = sysfs::set_platform_profile(perf);
        }
        if let Some(limit) = eff.charge_limit {
            let _ = sysfs::set_charge_limit(limit);
        }
        if let Some(br) = eff.kbd_brightness {
            let _ = sysfs::set_kbd_brightness(br);
        }
        if let Some(v) = eff.ppt_pl1_spl {
            let _ = sysfs::set_armoury_attr("ppt_pl1_spl", v);
        }
        if let Some(v) = eff.ppt_pl2_sppt {
            let _ = sysfs::set_armoury_attr("ppt_pl2_sppt", v);
        }
        if let Some(v) = eff.nv_dynamic_boost {
            let _ = sysfs::set_armoury_attr("nv_dynamic_boost", v);
        }
        if let Some(v) = eff.nv_temp_target {
            let _ = sysfs::set_armoury_attr("nv_temp_target", v);
        }
        if let Some(v) = eff.panel_overdrive {
            let _ = sysfs::set_armoury_attr("panel_overdrive", i32::from(v));
        }
        if let Some(v) = eff.boot_sound {
            let _ = sysfs::set_armoury_attr("boot_sound", i32::from(v));
        }

        // Apply custom fan curves AFTER platform_profile (kernel resets fan curves on profile change)
        if let Some(enabled) = eff.cpu_fan_custom {
            let _ = sysfs::set_fan_curve(1, enabled, eff.parsed_cpu_curve());
        }
        if let Some(enabled) = eff.gpu_fan_custom {
            let _ = sysfs::set_fan_curve(2, enabled, eff.parsed_gpu_curve());
        }

        // Aura RGB
        let (mode, c1, c2, speed) = eff.parsed_aura();
        self.aura.mode = mode;
        self.aura.color1 = c1.clone();
        self.aura.color2 = c2.clone();
        self.aura.speed = speed;
        if self.aura.available {
            let _ = apply_aura(mode, &c1, &c2, speed);
        }

        // Slash Lighting
        let (sl_en, sl_mode, sl_br, sl_int) = eff.parsed_slash();
        self.slash.enabled = sl_en;
        self.slash.mode = sl_mode;
        self.slash.brightness = sl_br;
        self.slash.interval = sl_int;
        if self.slash.available {
            if apply_slash(sl_en, sl_mode, sl_br, sl_int, !self.slash_initialized).is_ok() {
                self.slash_initialized = true;
            }
        }

        // OLED Care settings (only applied on OLED panels)
        if self.oled.available {
            if let Some(dim) = eff.oled_dim_pct {
                if let Ok(applied) = oled::apply_flicker_free_dim(dim, &mut self.hyprsunset_child) {
                    self.oled.dim_pct = applied;
                }
            }
            if let Some(target) = eff.oled_target_mode {
                if oled::set_target_mode(target).is_ok() {
                    self.oled.target_mode = target;
                }
            }
            if let Some(hz) = eff.oled_refresh_hz {
                if let Ok(applied_hz) = oled::set_refresh_rate(hz) {
                    self.oled.refresh_hz = applied_hz;
                }
            }
        }

        self.refresh_hw(false);
    }

    fn on_window_changed(&mut self, class: String) {
        if self.active_window_class == class {
            return;
        }
        self.active_window_class = class.clone();
        if self.manual_profile.is_some() {
            self.broadcast();
            return;
        }
        let target = self
            .config
            .match_window_class(&class)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "default".into());
        if target != self.active_profile {
            self.active_profile = target;
            self.apply_active_profile();
        }
        self.broadcast();
    }

    fn handle_request(&mut self, req: IpcRequest) -> IpcResponse {
        let mut changed = false;
        let result: Result<(), String> = match req {
            IpcRequest::Status => {
                self.refresh_hw(true);
                Ok(())
            }
            IpcRequest::Watch => Ok(()),
            IpcRequest::Reload => {
                self.config = AppConfig::load_or_create();
                self.apply_active_profile();
                changed = true;
                Ok(())
            }
            IpcRequest::TogglePopup => {
                self.popup_seq = self.popup_seq.wrapping_add(1);
                self.refresh_hw(true);
                changed = true;
                Ok(())
            }
            IpcRequest::SetPerf { mode } => {
                let res = sysfs::set_platform_profile(&mode);
                if res.is_ok() {
                    let norm = sysfs::get_platform_profile().0;
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.platform_profile = Some(norm);
                    }
                    let _ = self.config.save();
                    // Re-apply custom fan curves if configured for this profile
                    let eff = self.config.effective_settings(&self.active_profile);
                    if eff.cpu_fan_custom == Some(true) {
                        let _ = sysfs::set_fan_curve(1, true, eff.parsed_cpu_curve());
                    }
                    if eff.gpu_fan_custom == Some(true) {
                        let _ = sysfs::set_fan_curve(2, true, eff.parsed_gpu_curve());
                    }
                    self.refresh_hw(false);
                    changed = true;
                }
                res
            }
            IpcRequest::NextPerf => {
                let (cur, choices) = sysfs::get_platform_profile();
                let next = if choices.is_empty() {
                    "balanced".to_string()
                } else {
                    let idx = choices.iter().position(|c| c == &cur).unwrap_or(0);
                    choices[(idx + 1) % choices.len()].clone()
                };
                let res = sysfs::set_platform_profile(&next);
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.platform_profile = Some(next);
                    }
                    let _ = self.config.save();
                    self.refresh_hw(false);
                    changed = true;
                }
                res
            }
            IpcRequest::SetChargeLimit { limit } => {
                let res = sysfs::set_charge_limit(limit);
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.charge_limit = Some(limit.clamp(40, 100));
                    }
                    let _ = self.config.save();
                    self.refresh_hw(false);
                    changed = true;
                }
                res
            }
            IpcRequest::SetKbdBrightness { level } => {
                let res = sysfs::set_kbd_brightness(level);
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.kbd_brightness = Some(level.min(self.hw.kbd_max_brightness));
                    }
                    let _ = self.config.save();
                    self.refresh_hw(false);
                    changed = true;
                }
                res
            }
            IpcRequest::StepKbdBrightness { delta } => {
                let cur = sysfs::get_kbd_brightness().0.unwrap_or(0) as i16;
                let max = self.hw.kbd_max_brightness as i16;
                let next = (cur + delta as i16).clamp(0, max) as u8;
                let res = sysfs::set_kbd_brightness(next);
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.kbd_brightness = Some(next);
                    }
                    let _ = self.config.save();
                    self.refresh_hw(false);
                    changed = true;
                }
                res
            }
            IpcRequest::SetAura {
                mode,
                color1,
                color2,
                speed,
            } => {
                if let Some(m) = mode {
                    if let Some(parsed) = AuraMode::from_str_name(&m) {
                        self.aura.mode = parsed;
                    } else {
                        return IpcResponse {
                            ok: false,
                            error: Some(format!("Unknown Aura mode '{m}'")),
                            status: None,
                        };
                    }
                }
                if let Some(c1) = color1 {
                    if let Some(norm) = normalize_hex(&c1) {
                        self.aura.color1 = norm;
                    }
                }
                if let Some(c2) = color2 {
                    if let Some(norm) = normalize_hex(&c2) {
                        self.aura.color2 = norm;
                    }
                }
                if let Some(sp) = speed {
                    if let Some(parsed) = AuraSpeed::from_str_name(&sp) {
                        self.aura.speed = parsed;
                    }
                }
                let res = apply_aura(
                    self.aura.mode,
                    &self.aura.color1,
                    &self.aura.color2,
                    self.aura.speed,
                );
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.aura_mode = Some(self.aura.mode.as_str().into());
                        s.aura_color1 = Some(self.aura.color1.clone());
                        s.aura_color2 = Some(self.aura.color2.clone());
                        s.aura_speed = Some(self.aura.speed.as_str().into());
                    }
                    let _ = self.config.save();
                    changed = true;
                }
                res
            }
            IpcRequest::NextAura => {
                self.aura.mode = self.aura.mode.next();
                let res = apply_aura(
                    self.aura.mode,
                    &self.aura.color1,
                    &self.aura.color2,
                    self.aura.speed,
                );
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.aura_mode = Some(self.aura.mode.as_str().into());
                    }
                    let _ = self.config.save();
                    changed = true;
                }
                res
            }
            IpcRequest::PrevAura => {
                self.aura.mode = self.aura.mode.prev();
                let res = apply_aura(
                    self.aura.mode,
                    &self.aura.color1,
                    &self.aura.color2,
                    self.aura.speed,
                );
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.aura_mode = Some(self.aura.mode.as_str().into());
                    }
                    let _ = self.config.save();
                    changed = true;
                }
                res
            }
            IpcRequest::SetSlash {
                enabled,
                mode,
                brightness,
                interval,
            } => {
                if let Some(en) = enabled {
                    self.slash.enabled = en;
                }
                if let Some(m) = mode {
                    if let Some(parsed) = SlashMode::from_str_name(&m) {
                        self.slash.mode = parsed;
                    } else {
                        return IpcResponse {
                            ok: false,
                            error: Some(format!("Unknown Slash mode '{m}'")),
                            status: None,
                        };
                    }
                }
                if let Some(b) = brightness {
                    self.slash.brightness = b;
                }
                if let Some(i) = interval {
                    self.slash.interval = i.min(5);
                }
                let res = apply_slash(
                    self.slash.enabled,
                    self.slash.mode,
                    self.slash.brightness,
                    self.slash.interval,
                    !self.slash_initialized,
                );
                if res.is_ok() {
                    self.slash_initialized = true;
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.slash_enabled = Some(self.slash.enabled);
                        s.slash_mode = Some(self.slash.mode.as_str().into());
                        s.slash_brightness = Some(self.slash.brightness);
                        s.slash_interval = Some(self.slash.interval);
                    }
                    let _ = self.config.save();
                    changed = true;
                }
                res
            }
            IpcRequest::ToggleSlash => {
                self.slash.enabled = !self.slash.enabled;
                let res = apply_slash(
                    self.slash.enabled,
                    self.slash.mode,
                    self.slash.brightness,
                    self.slash.interval,
                    !self.slash_initialized,
                );
                if res.is_ok() {
                    self.slash_initialized = true;
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.slash_enabled = Some(self.slash.enabled);
                    }
                    let _ = self.config.save();
                    changed = true;
                }
                res
            }
            IpcRequest::NextSlash => {
                self.slash.mode = self.slash.mode.next();
                self.slash.enabled = true;
                let res = apply_slash(
                    true,
                    self.slash.mode,
                    self.slash.brightness,
                    self.slash.interval,
                    !self.slash_initialized,
                );
                if res.is_ok() {
                    self.slash_initialized = true;
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        s.slash_enabled = Some(true);
                        s.slash_mode = Some(self.slash.mode.as_str().into());
                    }
                    let _ = self.config.save();
                    changed = true;
                }
                res
            }
            IpcRequest::SetArmoury { attr, value } => {
                let res = sysfs::set_armoury_attr(&attr, value);
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        match attr.as_str() {
                            "ppt_pl1_spl" => s.ppt_pl1_spl = Some(value),
                            "ppt_pl2_sppt" => s.ppt_pl2_sppt = Some(value),
                            "nv_dynamic_boost" => s.nv_dynamic_boost = Some(value),
                            "nv_temp_target" => s.nv_temp_target = Some(value),
                            "panel_overdrive" => s.panel_overdrive = Some(value != 0),
                            "boot_sound" => s.boot_sound = Some(value != 0),
                            _ => {}
                        }
                    }
                    let _ = self.config.save();
                    self.refresh_hw(false);
                    changed = true;
                }
                res
            }
            IpcRequest::SetFanCurve {
                fan,
                enabled,
                points,
            } => {
                let channel = match fan.to_ascii_lowercase().as_str() {
                    "cpu" | "1" => 1u8,
                    "gpu" | "2" => 2u8,
                    other => {
                        return IpcResponse {
                            ok: false,
                            error: Some(format!("Unknown fan '{other}' (use cpu or gpu)")),
                            status: None,
                        };
                    }
                };
                let parsed_pts = match points.as_deref() {
                    Some(p) if !p.is_empty() => FanCurve::preset(p).or_else(|| FanCurve::parse_points(p)),
                    _ => None,
                };
                let res = sysfs::set_fan_curve(channel, enabled, parsed_pts);
                if res.is_ok() {
                    if let Some(s) = self.config.settings_mut(&self.active_profile) {
                        if channel == 1 {
                            s.cpu_fan_custom = Some(enabled);
                            if let Some(pts) = parsed_pts {
                                s.cpu_fan_curve = Some(FanCurve::format_points(&pts));
                            }
                        } else {
                            s.gpu_fan_custom = Some(enabled);
                            if let Some(pts) = parsed_pts {
                                s.gpu_fan_curve = Some(FanCurve::format_points(&pts));
                            }
                        }
                    }
                    let _ = self.config.save();
                    self.refresh_hw(false);
                    changed = true;
                }
                res
            }
            IpcRequest::SetProfile { name } => {
                if name.eq_ignore_ascii_case("auto") {
                    self.manual_profile = None;
                    let target = self
                        .config
                        .match_window_class(&self.active_window_class)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| "default".into());
                    self.active_profile = target;
                    self.apply_active_profile();
                    changed = true;
                    Ok(())
                } else if name.eq_ignore_ascii_case("default")
                    || self
                        .config
                        .profiles
                        .iter()
                        .any(|p| p.name.eq_ignore_ascii_case(&name))
                {
                    let canonical = if name.eq_ignore_ascii_case("default") {
                        "default".to_string()
                    } else {
                        self.config
                            .profiles
                            .iter()
                            .find(|p| p.name.eq_ignore_ascii_case(&name))
                            .map(|p| p.name.clone())
                            .unwrap_or(name)
                    };
                    self.manual_profile = Some(canonical.clone());
                    self.active_profile = canonical;
                    self.apply_active_profile();
                    changed = true;
                    Ok(())
                } else {
                    Err(format!("Profile '{name}' not found"))
                }
            }
            IpcRequest::CreateProfile { name, class_regex } => {
                let clean = name.trim().to_string();
                if clean.is_empty() || clean.eq_ignore_ascii_case("default") || clean.eq_ignore_ascii_case("auto") {
                    Err("Invalid profile name".into())
                } else if self
                    .config
                    .profiles
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case(&clean))
                {
                    Err(format!("Profile '{clean}' already exists"))
                } else {
                    self.config.profiles.push(AppProfile {
                        name: clean.clone(),
                        class_pattern: class_regex,
                        settings: self.config.effective_settings(&self.active_profile),
                    });
                    let _ = self.config.save();
                    self.manual_profile = Some(clean.clone());
                    self.active_profile = clean;
                    changed = true;
                    Ok(())
                }
            }
            IpcRequest::RenameProfile { old_name, new_name } => {
                let clean = new_name.trim().to_string();
                if clean.is_empty() || old_name.eq_ignore_ascii_case("default") {
                    Err("Cannot rename default profile or use empty name".into())
                } else if let Some(p) = self
                    .config
                    .profiles
                    .iter_mut()
                    .find(|p| p.name.eq_ignore_ascii_case(&old_name))
                {
                    p.name = clean.clone();
                    if self.active_profile.eq_ignore_ascii_case(&old_name) {
                        self.active_profile = clean.clone();
                    }
                    if self
                        .manual_profile
                        .as_deref()
                        .map(|m| m.eq_ignore_ascii_case(&old_name))
                        .unwrap_or(false)
                    {
                        self.manual_profile = Some(clean);
                    }
                    let _ = self.config.save();
                    changed = true;
                    Ok(())
                } else {
                    Err(format!("Profile '{old_name}' not found"))
                }
            }
            IpcRequest::DeleteProfile { name } => {
                if name.eq_ignore_ascii_case("default") {
                    Err("Cannot delete default profile".into())
                } else {
                    let before = self.config.profiles.len();
                    self.config
                        .profiles
                        .retain(|p| !p.name.eq_ignore_ascii_case(&name));
                    if self.config.profiles.len() == before {
                        Err(format!("Profile '{name}' not found"))
                    } else {
                        if self.active_profile.eq_ignore_ascii_case(&name) {
                            self.manual_profile = None;
                            self.active_profile = "default".into();
                            self.apply_active_profile();
                        }
                        let _ = self.config.save();
                        changed = true;
                        Ok(())
                    }
                }
            }
            IpcRequest::SetOledDim { pct } => {
                if !self.oled.available {
                    Err("OLED panel not detected".into())
                } else {
                    match oled::apply_flicker_free_dim(pct, &mut self.hyprsunset_child) {
                        Ok(applied) => {
                            self.oled.dim_pct = applied;
                            if let Some(s) = self.config.settings_mut(&self.active_profile) {
                                s.oled_dim_pct = Some(applied);
                            }
                            let _ = self.config.save();
                            changed = true;
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
            }
            IpcRequest::ToggleOledTarget => {
                if !self.oled.available {
                    Err("OLED panel not detected".into())
                } else {
                    let next = !self.oled.target_mode;
                    let res = oled::set_target_mode(next);
                    if res.is_ok() {
                        self.oled.target_mode = next;
                        if let Some(s) = self.config.settings_mut(&self.active_profile) {
                            s.oled_target_mode = Some(next);
                        }
                        let _ = self.config.save();
                        changed = true;
                    }
                    res
                }
            }
            IpcRequest::SetRefreshRate { hz } => {
                if !self.oled.available {
                    Err("OLED panel not detected".into())
                } else {
                    match oled::set_refresh_rate(hz) {
                        Ok(applied) => {
                            self.oled.refresh_hz = applied;
                            if let Some(s) = self.config.settings_mut(&self.active_profile) {
                                s.oled_refresh_hz = Some(applied);
                            }
                            let _ = self.config.save();
                            changed = true;
                            Ok(())
                        }
                        Err(e) => Err(e),
                    }
                }
            }
            IpcRequest::OledScreenOff => {
                if !self.oled.available {
                    Err("OLED panel not detected".into())
                } else {
                    oled::turn_screen_off(&self.oled.monitor_name)
                }
            }
            IpcRequest::SetTempUnit { unit } => {
                let norm = match unit.trim().to_ascii_lowercase().as_str() {
                    "f" | "fahrenheit" => "f",
                    "c" | "celsius" => "c",
                    other => return IpcResponse {
                        ok: false,
                        error: Some(format!("Unknown temp unit '{other}' (use c or f)")),
                        status: None,
                    },
                };
                self.config.default.temp_unit = Some(norm.to_string());
                let _ = self.config.save();
                changed = true;
                Ok(())
            }
        };

        if changed {
            self.broadcast();
        }

        match result {
            Ok(()) => IpcResponse {
                ok: true,
                error: None,
                status: Some(self.status()),
            },
            Err(e) => IpcResponse {
                ok: false,
                error: Some(e),
                status: None,
            },
        }
    }
}

fn run_daemon() -> Result<(), String> {
    let sock_path = socket_path();
    let _ = fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path)
        .map_err(|e| format!("Failed to bind {}: {e}", sock_path.display()))?;

    let config = AppConfig::load_or_create();
    let state = Arc::new(Mutex::new(DaemonState::new(config)));

    // Hyprland active-window listener
    let (win_tx, win_rx) = mpsc::channel();
    hyprland::spawn_window_listener(win_tx);
    {
        let state = Arc::clone(&state);
        thread::spawn(move || {
            for ev in win_rx {
                if let Ok(mut st) = state.lock() {
                    st.on_window_changed(ev.class);
                }
            }
        });
    }

    // Periodic lightweight telemetry poll (only broadcasts when watchers are connected)
    {
        let state = Arc::clone(&state);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(3));
            if let Ok(mut st) = state.lock() {
                if !st.watchers.is_empty() && st.last_sensor_poll.elapsed() >= Duration::from_secs(3)
                {
                    st.refresh_hw(true);
                    st.broadcast();
                }
            }
        });
    }

    eprintln!(
        "omarchy-rog daemon listening on {}",
        sock_path.display()
    );

    for stream in listener.incoming().flatten() {
        let state = Arc::clone(&state);
        thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                return;
            }
            let stream = reader.into_inner();
            let req = match IpcRequest::from_json(line.trim()) {
                Ok(r) => r,
                Err(e) => {
                    let resp = IpcResponse {
                        ok: false,
                        error: Some(e),
                        status: None,
                    };
                    let mut s = stream;
                    let _ = writeln!(s, "{}", resp.to_json());
                    return;
                }
            };

            if matches!(req, IpcRequest::Watch) {
                if let Ok(mut st) = state.lock() {
                    st.add_watcher(stream);
                }
                return;
            }

            let resp = match state.lock() {
                Ok(mut st) => st.handle_request(req),
                Err(_) => IpcResponse {
                    ok: false,
                    error: Some("Daemon lock poisoned".into()),
                    status: None,
                },
            };
            let mut s = stream;
            let _ = writeln!(s, "{}", resp.to_json());
        });
    }

    Ok(())
}

fn print_usage() {
    eprintln!(
        "Usage: omarchy-rog <command> [args]

Commands:
  daemon                                      Run background daemon
  status                                      Print live hardware & profile state as JSON
  watch                                       Stream live JSON updates
  reload                                      Reload ~/.config/omarchy-rog/config.toml
  toggle-popup                                Toggle the Omarchy bar popup (bind to ROG key)
  set-perf <quiet|balanced|performance>       Set thermal/power profile
  next-perf                                   Cycle thermal/power profile
  set-charge-limit <40..100>                  Set battery charge end threshold
  set-kbd-brightness <0..3>                   Set keyboard backlight brightness
  step-kbd-brightness <+1|-1>                 Step keyboard backlight brightness
  set-aura <mode> [color1] [color2] [speed]   Set Aura RGB (static|breathe|cycle|rainbow|strobe)
  next-aura | prev-aura                       Cycle Aura RGB mode
  set-slash <on|off> [mode] [bright] [int]    Set Slash Lighting (lid LED strip)
  toggle-slash | next-slash                   Toggle or cycle Slash Lighting mode
  set-armoury <attr> <value>                  Set ASUS Armoury firmware attribute
  set-fan-curve <cpu|gpu> <auto|custom> [pts] Set auto or custom 8-point fan curve (or preset)
  set-profile <name|auto>                     Switch profile or return to auto window matching
  create-profile <name> [regex]               Create a per-app profile
  rename-profile <old> <new>                  Rename a profile
  delete-profile <name>                       Delete a profile
  set-oled-dim <30..100>                      Set OLED flicker-free software dimming %
  toggle-oled-target                          Toggle OLED Target Mode (dim inactive windows)
  set-refresh-rate <hz>                       Set internal OLED panel refresh rate
  oled-screen-off                             Turn OLED panel off immediately (DPMS off)
  set-temp-unit <c|f>                         Set temperature display unit (Celsius or Fahrenheit)"
    );
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(|s| s.as_str()) else {
        print_usage();
        std::process::exit(1);
    };

    if cmd == "daemon" {
        if let Err(e) = run_daemon() {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
        return;
    }

    if cmd == "watch" {
        if let Err(e) = run_watch_client() {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
        return;
    }

    let notify = args.iter().any(|a| a == "--notify");
    let pos_args: Vec<String> = args
        .iter()
        .filter(|a| a.as_str() != "--notify")
        .cloned()
        .collect();

    let req = match cmd {
        "status" => IpcRequest::Status,
        "reload" => IpcRequest::Reload,
        "toggle-popup" => IpcRequest::TogglePopup,
        "set-perf" => IpcRequest::SetPerf {
            mode: pos_args.get(1).cloned().unwrap_or_default(),
        },
        "next-perf" => IpcRequest::NextPerf,
        "set-charge-limit" => IpcRequest::SetChargeLimit {
            limit: pos_args.get(1).and_then(|s| s.parse().ok()).unwrap_or(80),
        },
        "set-kbd-brightness" => IpcRequest::SetKbdBrightness {
            level: pos_args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1),
        },
        "step-kbd-brightness" => IpcRequest::StepKbdBrightness {
            delta: pos_args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1),
        },
        "set-aura" => {
            let mode = pos_args.get(1).cloned().filter(|s| s != "-");
            let color1 = pos_args.get(2).cloned().filter(|s| s != "-");
            let color2 = pos_args.get(3).cloned().filter(|s| s != "-");
            let speed = pos_args.get(4).cloned().filter(|s| s != "-");
            IpcRequest::SetAura {
                mode,
                color1,
                color2,
                speed,
            }
        }
        "next-aura" => IpcRequest::NextAura,
        "prev-aura" => IpcRequest::PrevAura,
        "set-slash" => {
            let enabled = pos_args.get(1).and_then(|s| match s.as_str() {
                "on" | "true" | "1" => Some(true),
                "off" | "false" | "0" => Some(false),
                _ => None,
            });
            let mode = pos_args.get(2).cloned().filter(|s| s != "-");
            let brightness = pos_args.get(3).and_then(|s| s.parse().ok());
            let interval = pos_args.get(4).and_then(|s| s.parse().ok());
            IpcRequest::SetSlash {
                enabled,
                mode,
                brightness,
                interval,
            }
        }
        "toggle-slash" => IpcRequest::ToggleSlash,
        "next-slash" => IpcRequest::NextSlash,
        "set-armoury" => {
            let Some(attr) = pos_args.get(1).cloned() else {
                print_usage();
                std::process::exit(1);
            };
            let Some(value) = pos_args.get(2).and_then(|s| s.parse().ok()) else {
                print_usage();
                std::process::exit(1);
            };
            IpcRequest::SetArmoury { attr, value }
        }
        "set-fan-curve" => {
            let fan = pos_args.get(1).cloned().unwrap_or_else(|| "cpu".into());
            let enabled = pos_args
                .get(2)
                .map(|s| matches!(s.as_str(), "custom" | "on" | "true" | "1"))
                .unwrap_or(false);
            let points = pos_args.get(3).cloned();
            IpcRequest::SetFanCurve {
                fan,
                enabled,
                points,
            }
        }
        "set-profile" => IpcRequest::SetProfile {
            name: pos_args.get(1).cloned().unwrap_or_else(|| "auto".into()),
        },
        "create-profile" => IpcRequest::CreateProfile {
            name: pos_args.get(1).cloned().unwrap_or_default(),
            class_regex: pos_args.get(2).cloned().unwrap_or_default(),
        },
        "rename-profile" => IpcRequest::RenameProfile {
            old_name: pos_args.get(1).cloned().unwrap_or_default(),
            new_name: pos_args.get(2).cloned().unwrap_or_default(),
        },
        "delete-profile" => IpcRequest::DeleteProfile {
            name: pos_args.get(1).cloned().unwrap_or_default(),
        },
        "set-oled-dim" => IpcRequest::SetOledDim {
            pct: pos_args.get(1).and_then(|s| s.parse().ok()).unwrap_or(100),
        },
        "toggle-oled-target" => IpcRequest::ToggleOledTarget,
        "set-refresh-rate" => IpcRequest::SetRefreshRate {
            hz: pos_args.get(1).and_then(|s| s.parse().ok()).unwrap_or(60),
        },
        "oled-screen-off" => IpcRequest::OledScreenOff,
        "set-temp-unit" => IpcRequest::SetTempUnit {
            unit: pos_args.get(1).cloned().unwrap_or_else(|| "c".into()),
        },
        "-h" | "--help" | "help" => {
            print_usage();
            return;
        }
        other => {
            eprintln!("Unknown command: {other}");
            print_usage();
            std::process::exit(1);
        }
    };

    match send_request_raw(&req) {
        Ok(resp) => {
            if notify {
                send_desktop_notification(cmd, &resp);
            }
            println!("{resp}");
        }
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
    }
}

fn send_desktop_notification(cmd: &str, resp_json: &str) {
    let (title, body) = match cmd {
        "next-perf" | "set-perf" => {
            let val = json::get_str(resp_json, "platform_profile").unwrap_or_default();
            ("ASUS ROG Profile", val)
        }
        "next-aura" | "prev-aura" | "set-aura" => {
            let val = json::get_str(resp_json, "mode").unwrap_or_default();
            ("ASUS Aura RGB", val)
        }
        "toggle-slash" | "next-slash" | "set-slash" => {
            let enabled = json::get_bool(resp_json, "enabled").unwrap_or(false);
            let val = if enabled { "On" } else { "Off" };
            ("ASUS Slash Lighting", val.to_string())
        }
        _ => return,
    };
    if !body.is_empty() {
        let _ = std::process::Command::new("notify-send")
            .args(["-t", "2000", title, &body])
            .status();
    }
}
