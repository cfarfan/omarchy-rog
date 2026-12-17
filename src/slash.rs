//! Direct USB HID driver for ASUS ROG Zephyrus Slash Lighting (lid LED strip).
//! Ported from asusctl (rog-slash/src/usb.rs & rog-slash/src/data.rs).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;

const PACKET_SIZE: usize = 32;
const REPORT_ID_193B: u8 = 0x5E;
const REPORT_ID_19B6: u8 = 0x5D;

unsafe extern "C" {
    fn ioctl(fd: i32, request: usize, ...) -> i32;
}

const fn hidiocsfeature(len: usize) -> usize {
    (3usize << 30) | (len << 16) | ((b'H' as usize) << 8) | 0x06
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashType {
    Gu605_2024,
    Gu605_2025,
    Ga403_2024,
    Ga403_2025,
    Ga605_2024,
    Ga605_2025,
    G614_2025,
    Unsupported,
}

impl SlashType {
    pub fn detect() -> Self {
        let board = fs::read_to_string("/sys/class/dmi/id/board_name")
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        if board.contains("G614F") {
            Self::G614_2025
        } else if ["GA403W", "GA403UH", "GA403UM", "GA403UP", "GA403GM"]
            .iter()
            .any(|s| board.contains(s))
        {
            Self::Ga403_2025
        } else if board.contains("GA403") {
            Self::Ga403_2024
        } else if board.contains("GA605K") {
            Self::Ga605_2025
        } else if board.contains("GA605") {
            Self::Ga605_2024
        } else if board.contains("GU605C") {
            Self::Gu605_2025
        } else if board.contains("GU605") {
            Self::Gu605_2024
        } else {
            Self::Unsupported
        }
    }

    pub const fn pid_hex(self) -> &'static str {
        match self {
            Self::Gu605_2024 | Self::Ga403_2024 => "0000193B",
            Self::Gu605_2025
            | Self::Ga403_2025
            | Self::Ga605_2024
            | Self::Ga605_2025
            | Self::G614_2025 => "000019B6",
            Self::Unsupported => "",
        }
    }

    pub const fn report_id(self) -> u8 {
        match self {
            Self::Gu605_2024 | Self::Ga403_2024 => REPORT_ID_193B,
            _ => REPORT_ID_19B6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashMode {
    Static = 0x06,
    Bounce = 0x10,
    Slash = 0x12,
    Loading = 0x13,
    Flow = 0x19,
    Transmission = 0x1A,
    BitStream = 0x1D,
    Phantom = 0x24,
    Flux = 0x25,
    Spectrum = 0x26,
    Hazard = 0x32,
    Interfacing = 0x33,
    Ramp = 0x34,
    GameOver = 0x42,
    Start = 0x43,
    Buzzer = 0x44,
}

impl SlashMode {
    pub const ALL: &'static [SlashMode] = &[
        SlashMode::Static,
        SlashMode::Bounce,
        SlashMode::Slash,
        SlashMode::Loading,
        SlashMode::Flow,
        SlashMode::Transmission,
        SlashMode::BitStream,
        SlashMode::Phantom,
        SlashMode::Flux,
        SlashMode::Spectrum,
        SlashMode::Hazard,
        SlashMode::Interfacing,
        SlashMode::Ramp,
        SlashMode::GameOver,
        SlashMode::Start,
        SlashMode::Buzzer,
    ];

    pub fn from_str_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "static" => Some(Self::Static),
            "bounce" => Some(Self::Bounce),
            "slash" => Some(Self::Slash),
            "loading" => Some(Self::Loading),
            "flow" => Some(Self::Flow),
            "transmission" => Some(Self::Transmission),
            "bitstream" | "bit_stream" => Some(Self::BitStream),
            "phantom" => Some(Self::Phantom),
            "flux" => Some(Self::Flux),
            "spectrum" => Some(Self::Spectrum),
            "hazard" => Some(Self::Hazard),
            "interfacing" => Some(Self::Interfacing),
            "ramp" => Some(Self::Ramp),
            "gameover" | "game_over" => Some(Self::GameOver),
            "start" => Some(Self::Start),
            "buzzer" => Some(Self::Buzzer),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "Static",
            Self::Bounce => "Bounce",
            Self::Slash => "Slash",
            Self::Loading => "Loading",
            Self::Flow => "Flow",
            Self::Transmission => "Transmission",
            Self::BitStream => "BitStream",
            Self::Phantom => "Phantom",
            Self::Flux => "Flux",
            Self::Spectrum => "Spectrum",
            Self::Hazard => "Hazard",
            Self::Interfacing => "Interfacing",
            Self::Ramp => "Ramp",
            Self::GameOver => "GameOver",
            Self::Start => "Start",
            Self::Buzzer => "Buzzer",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&m| m == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashState {
    pub available: bool,
    pub enabled: bool,
    pub mode: SlashMode,
    pub brightness: u8,
    pub interval: u8,
}

impl Default for SlashState {
    fn default() -> Self {
        Self {
            available: false,
            enabled: true,
            mode: SlashMode::Flow,
            brightness: 128,
            interval: 2,
        }
    }
}

pub fn find_slash_hidraw() -> Option<(PathBuf, SlashType)> {
    let slash_type = SlashType::detect();
    if slash_type == SlashType::Unsupported {
        return None;
    }
    let target_pid = slash_type.pid_hex();

    let mut entries: Vec<PathBuf> = fs::read_dir("/sys/class/hidraw")
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();

    for entry in entries {
        let uevent = fs::read_to_string(entry.join("device/uevent")).unwrap_or_default();
        let upper = uevent.to_ascii_uppercase();
        if upper.contains("00000B05:") && upper.contains(target_pid) {
            if let Some(name) = entry.file_name().and_then(|n| n.to_str()) {
                return Some((PathBuf::from("/dev").join(name), slash_type));
            }
        }
    }
    None
}

fn write_slash_packet(file: &mut File, data: &[u8]) -> Result<(), String> {
    let mut pkt = [0u8; PACKET_SIZE];
    let n = data.len().min(PACKET_SIZE);
    pkt[..n].copy_from_slice(&data[..n]);

    let req = hidiocsfeature(PACKET_SIZE);
    let ret = unsafe { ioctl(file.as_raw_fd(), req, pkt.as_mut_ptr()) };
    if ret >= 0 {
        return Ok(());
    }
    file.write_all(&pkt)
        .map_err(|e| format!("Slash HID write failed: {e}"))
}

pub fn apply_slash(
    enabled: bool,
    mode: SlashMode,
    brightness: u8,
    interval: u8,
    needs_init: bool,
) -> Result<(), String> {
    let (path, slash_type) =
        find_slash_hidraw().ok_or_else(|| "ASUS Slash Lighting HID device not found".to_string())?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;

    let rid = slash_type.report_id();

    if needs_init {
        let init1 = [rid, 0xD7, 0x00, 0x00, 0x01, 0xAC];
        let init2 = [rid, 0xD2, 0x02, 0x01, 0x08, 0xAB];
        write_slash_packet(&mut file, &init1)?;
        write_slash_packet(&mut file, &init2)?;
    }

    let enable_pkt = [rid, 0xD8, 0x02, 0x00, 0x01, if enabled { 0x00 } else { 0x80 }];
    write_slash_packet(&mut file, &enable_pkt)?;

    if enabled {
        let mode_pkt1 = [rid, 0xD2, 0x03, 0x00, 0x0C];
        let mode_pkt2 = [
            rid,
            0xD3,
            0x04,
            0x00,
            0x0C,
            0x01,
            mode as u8,
            0x02,
            0x19,
            0x03,
            0x13,
            0x04,
            0x11,
            0x05,
            0x12,
            0x06,
            0x13,
        ];
        write_slash_packet(&mut file, &mode_pkt1)?;
        write_slash_packet(&mut file, &mode_pkt2)?;
    }

    let options_pkt = [
        rid,
        0xD3,
        0x03,
        0x01,
        0x08,
        0xAB,
        0xFF,
        0x01,
        u8::from(enabled),
        0x06,
        brightness,
        0xFF,
        interval.min(5),
    ];
    write_slash_packet(&mut file, &options_pkt)?;

    let save_pkt = [rid, 0xD4, 0x00, 0x00, 0x01, 0xAB];
    write_slash_packet(&mut file, &save_pkt)?;

    Ok(())
}
