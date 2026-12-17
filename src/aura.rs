//! Direct USB HID driver for ASUS ROG Aura RGB keyboards (0B05:19B6 and similar).
//! Ported from G-Helper (app/USB/Aura.cs) and asusctl (rog-aura).
//! Includes built-in Windows 11 HID LampArray -> Autonomous mode unlock (0x46 / 0x36).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;

const AURA_REPORT_ID: u8 = 0x5D;
const AURA_PACKET_SIZE: usize = 64;

unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
}

const fn hidiocsfeature(len: usize) -> usize {
    (3usize << 30) | (len << 16) | ((b'H' as usize) << 8) | 0x06
}

fn send_feature_report(file: &File, data: &[u8]) -> std::io::Result<()> {
    let mut buf = data.to_vec();
    let req = hidiocsfeature(buf.len());
    let ret = unsafe { ioctl(file.as_raw_fd(), req, buf.as_mut_ptr()) };
    if ret < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuraMode {
    Static = 0,
    Breathe = 1,
    Cycle = 2,
    Rainbow = 3,
    Strobe = 10,
}

impl AuraMode {
    pub const ALL: &'static [AuraMode] = &[
        AuraMode::Static,
        AuraMode::Breathe,
        AuraMode::Cycle,
        AuraMode::Rainbow,
        AuraMode::Strobe,
    ];

    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "static" | "solid" => Some(Self::Static),
            "breathe" | "breathing" => Some(Self::Breathe),
            "cycle" | "colorcycle" | "color_cycle" => Some(Self::Cycle),
            "rainbow" | "rainbow-cycle" => Some(Self::Rainbow),
            "strobe" => Some(Self::Strobe),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Breathe => "breathe",
            Self::Cycle => "cycle",
            Self::Rainbow => "rainbow",
            Self::Strobe => "strobe",
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|m| m == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(&self) -> Self {
        let idx = Self::ALL.iter().position(|m| m == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuraSpeed {
    Slow,
    Normal,
    Fast,
}

impl AuraSpeed {
    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "slow" | "low" => Some(Self::Slow),
            "normal" | "med" | "medium" => Some(Self::Normal),
            "fast" | "high" => Some(Self::Fast),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Slow => "slow",
            Self::Normal => "normal",
            Self::Fast => "fast",
        }
    }

    /// Exact speed byte from G-Helper Aura.cs line 1046.
    pub fn to_byte(&self) -> u8 {
        match self {
            Self::Slow => 0xE1,
            Self::Normal => 0xEB,
            Self::Fast => 0xF5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraState {
    pub available: bool,
    pub mode: AuraMode,
    pub color1: String,
    pub color2: String,
    pub speed: AuraSpeed,
}

impl Default for AuraState {
    fn default() -> Self {
        Self {
            available: false,
            mode: AuraMode::Static,
            color1: "#FF2A2A".to_string(),
            color2: "#00D4FF".to_string(),
            speed: AuraSpeed::Normal,
        }
    }
}

pub fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn normalize_hex(s: &str) -> Option<String> {
    let (r, g, b) = parse_hex_color(s)?;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

/// Known ASUS Aura keyboard USB PIDs (VID 0B05).
const AURA_PIDS: &[&str] = &["000019B6", "00001866", "00001869", "00001854", "00001A30"];

pub fn find_aura_hidraw() -> Option<PathBuf> {
    let mut entries: Vec<PathBuf> = fs::read_dir("/sys/class/hidraw")
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();

    for entry in entries {
        let uevent = fs::read_to_string(entry.join("device/uevent")).unwrap_or_default();
        let upper = uevent.to_ascii_uppercase();
        if !upper.contains("00000B05:") {
            continue;
        }
        if AURA_PIDS.iter().any(|pid| upper.contains(pid)) {
            if let Some(name) = entry.file_name().and_then(|n| n.to_str()) {
                return Some(PathBuf::from("/dev").join(name));
            }
        }
    }
    None
}

/// Switch 0B05:19B6 out of Windows 11 HID LampArray host mode into Autonomous (Aura) mode.
pub fn unlock_lamparray(file: &File) {
    for report_id in [0x46u8, 0x36u8] {
        let _ = send_feature_report(file, &[report_id, 0x01]);
    }
}

fn write_aura_packet(file: &mut File, payload: &[u8]) -> Result<(), String> {
    let mut pkt = [0u8; AURA_PACKET_SIZE];
    let n = payload.len().min(AURA_PACKET_SIZE);
    pkt[..n].copy_from_slice(&payload[..n]);

    // Try HIDIOCSFEATURE first (standard for ASUS 0x5D feature reports on Linux),
    // falling back to direct hidraw write if the descriptor uses Output reports.
    if send_feature_report(file, &pkt).is_ok() {
        return Ok(());
    }
    file.write_all(&pkt)
        .map_err(|e| format!("Aura HID write failed: {e}"))
}

/// Apply Aura RGB mode, colors, and speed to the keyboard controller.
pub fn apply_aura(
    mode: AuraMode,
    color1: &str,
    color2: &str,
    speed: AuraSpeed,
) -> Result<(), String> {
    let path = find_aura_hidraw().ok_or_else(|| "ASUS Aura HID device not found".to_string())?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;

    unlock_lamparray(&file);

    let (r1, g1, b1) = parse_hex_color(color1).unwrap_or((255, 42, 42));
    let (r2, g2, b2) = parse_hex_color(color2).unwrap_or((0, 212, 255));
    let flag: u8 = if r1 == 0 && g1 == 0 && b1 == 0 {
        0xFF
    } else if mode == AuraMode::Breathe {
        0x01
    } else {
        0x00
    };

    // Ported from G-Helper Aura.cs AuraMessage() + MESSAGE_SET + MESSAGE_APPLY
    let msg: [u8; 17] = [
        AURA_REPORT_ID,
        0xB3,
        0x00, // Zone 0 = Keyboard
        mode as u8,
        r1,
        g1,
        b1,
        speed.to_byte(),
        0x00, // direction
        flag,
        r2,
        g2,
        b2,
        0x00,
        0x00,
        0x00,
        0x00,
    ];
    let msg_set: [u8; 5] = [AURA_REPORT_ID, 0xB5, 0x00, 0x00, 0x00];
    let msg_apply: [u8; 2] = [AURA_REPORT_ID, 0xB4];

    write_aura_packet(&mut file, &msg)?;
    write_aura_packet(&mut file, &msg_set)?;
    write_aura_packet(&mut file, &msg_apply)?;
    Ok(())
}
