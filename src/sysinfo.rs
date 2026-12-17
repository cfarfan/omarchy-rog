//! Zero-dependency CPU-Z style hardware & system telemetry collector
//! (CPU model/cores/clocks/governor, RAM usage, GPU name/VRAM/clock,
//! motherboard/BIOS/kernel, and battery health/power draw).

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::json;

#[derive(Debug, Clone, Default)]
pub struct SystemInfo {
    pub cpu_model: String,
    pub cpu_cores: u32,
    pub cpu_threads: u32,
    pub cpu_freq_mhz: u32,
    pub cpu_max_mhz: u32,
    pub cpu_governor: String,
    pub mem_used_mb: u64,
    pub mem_total_mb: u64,
    pub gpu_name: String,
    pub gpu_vram_used_mb: Option<u64>,
    pub gpu_vram_total_mb: Option<u64>,
    pub gpu_clock_mhz: Option<u32>,
    pub board_name: String,
    pub bios_version: String,
    pub bios_date: String,
    pub kernel: String,
    pub bat_health_pct: Option<u8>,
    pub bat_cycles: Option<u32>,
    pub bat_power_mw: Option<u32>,
    pub net_iface: String,
    pub net_driver: String,
    pub net_ip: String,
    pub net_ssid: String,
    pub net_link: String,
}

impl SystemInfo {
    pub fn to_json(&self) -> String {
        format!(
            concat!(
                r#"{{"cpu_model":{},"cpu_cores":{},"cpu_threads":{},"cpu_freq_mhz":{},"cpu_max_mhz":{},"cpu_governor":{},"#,
                r#""mem_used_mb":{},"mem_total_mb":{},"#,
                r#""gpu_name":{},"gpu_vram_used_mb":{},"gpu_vram_total_mb":{},"gpu_clock_mhz":{},"#,
                r#""board_name":{},"bios_version":{},"bios_date":{},"kernel":{},"#,
                r#""bat_health_pct":{},"bat_cycles":{},"bat_power_mw":{},"#,
                r#""net_iface":{},"net_driver":{},"net_ip":{},"net_ssid":{},"net_link":{}}}"#
            ),
            json::escape_str(&self.cpu_model),
            self.cpu_cores,
            self.cpu_threads,
            self.cpu_freq_mhz,
            self.cpu_max_mhz,
            json::escape_str(&self.cpu_governor),
            self.mem_used_mb,
            self.mem_total_mb,
            json::escape_str(&self.gpu_name),
            opt_u64(self.gpu_vram_used_mb),
            opt_u64(self.gpu_vram_total_mb),
            json::opt_u32(self.gpu_clock_mhz),
            json::escape_str(&self.board_name),
            json::escape_str(&self.bios_version),
            json::escape_str(&self.bios_date),
            json::escape_str(&self.kernel),
            json::opt_u8(self.bat_health_pct),
            json::opt_u32(self.bat_cycles),
            json::opt_u32(self.bat_power_mw),
            json::escape_str(&self.net_iface),
            json::escape_str(&self.net_driver),
            json::escape_str(&self.net_ip),
            json::escape_str(&self.net_ssid),
            json::escape_str(&self.net_link),
        )
    }
}

fn opt_u64(v: Option<u64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "null".to_string(),
    }
}

fn read_trim(path: &str) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn read_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse::<u64>().ok()
}

fn clean_cpu_model(raw: &str) -> String {
    raw.replace("(R)", "")
        .replace("(TM)", "")
        .replace("(tm)", "")
        .replace("CPU ", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn collect_cpu() -> (String, u32, u32, u32, u32, String) {
    let mut model = String::new();
    let mut threads = 0u32;
    let mut core_ids: HashSet<(u32, u32)> = HashSet::new();
    let mut cur_phys = 0u32;
    let mut fallback_cores = 0u32;

    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if let Some((k, v)) = line.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "processor" => threads += 1,
                    "model name" if model.is_empty() => model = clean_cpu_model(val),
                    "physical id" => cur_phys = val.parse().unwrap_or(0),
                    "core id" => {
                        if let Ok(cid) = val.parse::<u32>() {
                            core_ids.insert((cur_phys, cid));
                        }
                    }
                    "cpu cores" if fallback_cores == 0 => {
                        fallback_cores = val.parse().unwrap_or(0);
                    }
                    _ => {}
                }
            }
        }
    }

    let cores = if !core_ids.is_empty() {
        core_ids.len() as u32
    } else if fallback_cores > 0 {
        fallback_cores
    } else {
        threads
    };

    // Average current frequency & max boost frequency across CPUs
    let mut sum_khz = 0u64;
    let mut count = 0u64;
    let mut max_khz = 0u64;
    if let Ok(rd) = fs::read_dir("/sys/devices/system/cpu") {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("cpu") || !name[3..].chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let cpufreq = entry.path().join("cpufreq");
            if let Some(cur) = read_u64(&cpufreq.join("scaling_cur_freq")) {
                sum_khz += cur;
                count += 1;
            }
            if let Some(mx) = read_u64(&cpufreq.join("cpuinfo_max_freq")) {
                max_khz = max_khz.max(mx);
            }
        }
    }

    let freq_mhz = if count > 0 {
        ((sum_khz / count) / 1000) as u32
    } else {
        0
    };
    let max_mhz = (max_khz / 1000) as u32;
    let governor = read_trim("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor");

    (model, cores, threads, freq_mhz, max_mhz, governor)
}

fn collect_memory() -> (u64, u64) {
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    if let Ok(text) = fs::read_to_string("/proc/meminfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            }
        }
    }
    let used_kb = total_kb.saturating_sub(avail_kb);
    (used_kb / 1024, total_kb / 1024)
}

fn collect_gpu(poll_nvidia: bool) -> (String, Option<u64>, Option<u64>, Option<u32>) {
    if poll_nvidia {
        if let Ok(out) = Command::new("nvidia-smi")
            .args([
                "--query-gpu=name,memory.used,memory.total,clocks.gr",
                "--format=csv,noheader,nounits",
            ])
            .output()
        {
            if out.status.success() {
                let line = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
                if parts.len() >= 4 && !parts[0].is_empty() {
                    let name = parts[0]
                        .replace("NVIDIA GeForce ", "")
                        .replace(" Laptop GPU", " Laptop");
                    let used = parts[1].parse::<u64>().ok();
                    let total = parts[2].parse::<u64>().ok();
                    let clk = parts[3].parse::<u32>().ok();
                    return (name, used, total, clk);
                }
            }
        }
    }

    // Fallback: inspect DRM cards (AMD / Intel integrated)
    if let Ok(rd) = fs::read_dir("/sys/class/drm") {
        let mut drivers = Vec::new();
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let dev = entry.path().join("device");
            let uevent = fs::read_to_string(dev.join("uevent")).unwrap_or_default();
            for line in uevent.lines() {
                if let Some(drv) = line.strip_prefix("DRIVER=") {
                    let label = match drv {
                        "amdgpu" => "AMD Radeon (amdgpu)",
                        "i915" | "xe" => "Intel Graphics",
                        "nvidia" => "NVIDIA GPU",
                        other => other,
                    };
                    if !drivers.contains(&label.to_string()) {
                        drivers.push(label.to_string());
                    }
                }
            }
            // AMD VRAM if exposed via sysfs
            if let (Some(used), Some(total)) = (
                read_u64(&dev.join("mem_info_vram_used")),
                read_u64(&dev.join("mem_info_vram_total")),
            ) {
                let name = drivers.last().cloned().unwrap_or_else(|| "AMD GPU".into());
                return (name, Some(used / (1024 * 1024)), Some(total / (1024 * 1024)), None);
            }
        }
        if !drivers.is_empty() {
            return (drivers.join(" + "), None, None, None);
        }
    }

    (String::new(), None, None, None)
}

fn collect_battery_health() -> (Option<u8>, Option<u32>, Option<u32>) {
    let Ok(rd) = fs::read_dir("/sys/class/power_supply") else {
        return (None, None, None);
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("BAT") {
            continue;
        }
        let dir = entry.path();
        let health = match (
            read_u64(&dir.join("energy_full")),
            read_u64(&dir.join("energy_full_design")),
        ) {
            (Some(full), Some(design)) if design > 0 => {
                Some(((full * 100 + design / 2) / design).min(100) as u8)
            }
            _ => match (
                read_u64(&dir.join("charge_full")),
                read_u64(&dir.join("charge_full_design")),
            ) {
                (Some(full), Some(design)) if design > 0 => {
                    Some(((full * 100 + design / 2) / design).min(100) as u8)
                }
                _ => None,
            },
        };
        let cycles = read_u64(&dir.join("cycle_count"))
            .filter(|&c| c > 0)
            .map(|c| c as u32);
        let power_mw = if let Some(uw) = read_u64(&dir.join("power_now")) {
            Some((uw / 1000) as u32)
        } else if let (Some(ua), Some(uv)) = (
            read_u64(&dir.join("current_now")),
            read_u64(&dir.join("voltage_now")),
        ) {
            // uA * uV / 1e9 = mW
            Some(((ua as u128 * uv as u128) / 1_000_000_000u128) as u32)
        } else {
            None
        };
        return (health, cycles, power_mw);
    }
    (None, None, None)
}

fn collect_network() -> (String, String, String, String, String) {
    let mut iface = String::new();
    let mut ip = String::new();

    if let Ok(out) = Command::new("ip")
        .args(["-4", "-o", "addr", "show", "scope", "global"])
        .output()
    {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 4 && parts[2] == "inet" {
                    let candidate = parts[1].to_string();
                    // Skip virtual/container bridges if a physical NIC exists
                    let is_virt = candidate.starts_with("docker")
                        || candidate.starts_with("br-")
                        || candidate.starts_with("veth")
                        || candidate.starts_with("virbr")
                        || candidate.starts_with("tailscale");
                    let addr = parts[3].split('/').next().unwrap_or("").to_string();
                    if iface.is_empty() || !is_virt {
                        iface = candidate;
                        ip = addr;
                        if !is_virt {
                            break;
                        }
                    }
                }
            }
        }
    }

    // Fallback: first non-loopback `up` interface from /sys/class/net
    if iface.is_empty() {
        if let Ok(rd) = fs::read_dir("/sys/class/net") {
            let mut names: Vec<String> = rd
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n != "lo")
                .collect();
            names.sort();
            for n in names {
                let state = read_trim(&format!("/sys/class/net/{n}/operstate"));
                if state == "up" {
                    iface = n;
                    break;
                }
            }
        }
    }

    if iface.is_empty() {
        return (String::new(), String::new(), String::new(), String::new(), String::new());
    }

    let uevent = fs::read_to_string(format!("/sys/class/net/{iface}/device/uevent"))
        .unwrap_or_default();
    let driver = uevent
        .lines()
        .find_map(|l| l.strip_prefix("DRIVER="))
        .unwrap_or("")
        .to_string();

    let mut ssid = String::new();
    let mut signal = String::new();
    let mut bitrate = String::new();

    if let Ok(out) = Command::new("iw").args(["dev", &iface, "link"]).output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let t = line.trim();
                if let Some(v) = t.strip_prefix("SSID:") {
                    ssid = v.trim().to_string();
                } else if let Some(v) = t.strip_prefix("signal:") {
                    signal = v.trim().to_string();
                } else if let Some(v) = t.strip_prefix("tx bitrate:") {
                    if let Some(mbps) = v.split_whitespace().next().and_then(|n| n.parse::<f64>().ok()) {
                        bitrate = format!("{} Mbps", mbps.round() as u32);
                    }
                }
            }
        }
    }

    let mut link_parts = Vec::new();
    if !signal.is_empty() {
        link_parts.push(signal);
    }
    if !bitrate.is_empty() {
        link_parts.push(bitrate);
    } else if ssid.is_empty() {
        // Wired Ethernet speed from sysfs
        let spd = read_trim(&format!("/sys/class/net/{iface}/speed"));
        if let Ok(mbps) = spd.parse::<i32>() {
            if mbps > 0 {
                link_parts.push(format!("{mbps} Mbps"));
            }
        }
    }
    let link = link_parts.join(" · ");

    (iface, driver, ip, ssid, link)
}

pub fn collect(poll_nvidia: bool) -> SystemInfo {
    let (cpu_model, cpu_cores, cpu_threads, cpu_freq_mhz, cpu_max_mhz, cpu_governor) =
        collect_cpu();
    let (mem_used_mb, mem_total_mb) = collect_memory();
    let (gpu_name, gpu_vram_used_mb, gpu_vram_total_mb, gpu_clock_mhz) = collect_gpu(poll_nvidia);
    let (bat_health_pct, bat_cycles, bat_power_mw) = collect_battery_health();
    let (net_iface, net_driver, net_ip, net_ssid, net_link) = collect_network();

    SystemInfo {
        cpu_model,
        cpu_cores,
        cpu_threads,
        cpu_freq_mhz,
        cpu_max_mhz,
        cpu_governor,
        mem_used_mb,
        mem_total_mb,
        gpu_name,
        gpu_vram_used_mb,
        gpu_vram_total_mb,
        gpu_clock_mhz,
        board_name: read_trim("/sys/class/dmi/id/board_name"),
        bios_version: read_trim("/sys/class/dmi/id/bios_version"),
        bios_date: read_trim("/sys/class/dmi/id/bios_date"),
        kernel: read_trim("/proc/sys/kernel/osrelease"),
        bat_health_pct,
        bat_cycles,
        bat_power_mw,
        net_iface,
        net_driver,
        net_ip,
        net_ssid,
        net_link,
    }
}
