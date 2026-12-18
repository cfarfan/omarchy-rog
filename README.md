<div align="center">

# 🔥 omarchy-rog

**Native Rust ASUS ROG hardware daemon, Hyprland per-app profile switcher, and Omarchy shell bar plugin.**

*A lightweight, Wayland-native replacement for Armoury Crate, G-Helper, `asusd`, and `rog-control-center` on [Omarchy](https://omarchy.org/) (Arch Linux + Hyprland).*

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg?logo=rust)](Cargo.toml)
[![Wayland](https://img.shields.io/badge/Wayland-Hyprland-58E1FF.svg)](https://hypr.land/)
[![Omarchy](https://img.shields.io/badge/Omarchy-Shell%20Plugin-7D82D9.svg)](https://omarchy.org/)

</div>

---

## ✨ Why `omarchy-rog`?

ASUS does not ship **Armoury Crate** or **G-Helper** for Linux, and traditional Linux stacks require running a root D-Bus daemon (`asusd`) plus a heavy tiled GUI (`rog-control-center`) with no Hyprland per-app profile awareness.

`omarchy-rog` solves this with a single **~518 KB zero-dependency Rust binary** and a native **Quickshell/QML Omarchy bar widget**:

- **⚡ Direct kernel sysfs & USB HID** — talks straight to `asus-nb-wmi`, `asus-armoury`, `hwmon`, and `/dev/hidraw*` with real-time JSON push streaming (`omarchy-rog watch`) and zero external Rust crates.
- **🪟 Automatic per-app profiles on Hyprland** — switch thermal mode, Aura RGB, lid Slash Lighting, Armoury power limits, and custom fan curves automatically whenever window focus changes (e.g., *Gaming* vs. *Default*).
- **🎛️ 4-tab inline Omarchy bar popup** — live thermal mode + CPU temp in your bar, plus a compact theme-matching popup for **Power**, **Lights**, **Tuning**, **Fans** (with an interactive visual 8-bar fan curve chart), and full **Profile CRUD** — no giant tiled settings windows.
- **⌨️ Physical ROG & Fn keys out of the box** — pressing the physical **ROG key** (`XF86Launch1`) toggles the bar popup directly, `Fn+F4` cycles Aura RGB, `Fn+F5` cycles thermal profiles, and `Fn+F6` captures screenshots.
- **🌈 Built-in Aura LampArray unlock & Slash Lighting** — automatically unlocks Windows 11 HID LampArray host mode (`0x46`/`0x36`) on `0B05:19B6` keyboards and controls all 16 Zephyrus G16 lid Slash Lighting modes (`0B05:193B`).

---

## 🏗️ Architecture

```mermaid
flowchart LR
    SYS["Linux Kernel sysfs\n(asus-nb-wmi · asus-armoury · hwmon · BAT)"] <--> D["omarchy-rog daemon\n(Rust · systemd --user)"]
    HID["ASUS USB HID\n(0B05:19B6 Aura · 0B05:193B Slash)"] <--> D
    H["Hyprland IPC\n(.socket2.sock)"] -->|activewindow| D
    D <-->|Unix Socket JSON + watch| W["Omarchy Bar Widget\n(cfarfan.rog · QML)"]
    C["~/.config/omarchy-rog/config.toml"] --> D
```

---

## 🧩 Supported Hardware Features

| Subsystem | Interface | Capabilities |
| :--- | :--- | :--- |
| **Thermal Profiles** | `asus-nb-wmi` `platform-profile` | Live switching between `Quiet`, `Balanced`, and `Performance` |
| **Battery Care** | `BAT*/charge_control_end_threshold` | Live battery `%`, charging status, and charge limit (`40..100%`, presets `60%`/`80%`/`100%`) |
| **Keyboard Backlight** | `asus::kbd_backlight` | Hardware brightness levels (`0..3`) |
| **Aura RGB** | USB HID `0B05:19B6` (`0x5D`) | Built-in LampArray unlock (`0x46`/`0x36`), 5 modes (`Static`, `Breathe`, `Cycle`, `Rainbow`, `Strobe`), speed & color presets |
| **Lid Slash Lighting** | USB HID `0B05:193B` (`0x5E`) | On/Off toggle, all 16 Zephyrus Slash modes, brightness (`0..255`), and animation interval (`0..5`) |
| **Armoury Tuning** | `asus-armoury` firmware-attributes | CPU `PPT PL1` / `PL2` (W), NVIDIA `Dynamic Boost` (W) & `Temp Target` (°C), GPU `Eco` / `Standard` / `MUX Ultimate`, `Panel Overdrive`, `Boot Sound` |
| **Custom Fan Curves** | `asus_custom_fan_curve` `hwmon` | Live CPU & GPU fan RPM + temperatures, `Auto` vs `Custom` 8-point curves, 4 presets (`Silent`, `Balanced`, `Turbo`, `Max`), interactive bar chart |
| **OLED Care** *(auto-detected)* | eDP EDID + `hyprsunset` + Hyprland | Shown **only** on OLED panels (`ATNA*`/OLED EDID): Flicker-free software dimming (`30..100%`), Target Mode (dim inactive windows), `60Hz`/`240Hz` refresh toggle, bar burn-in style, and 1-click DPMS panel off |

> Tested live on the **ASUS ROG Zephyrus G16 (GU605MZ)** (Intel Core Ultra + NVIDIA GeForce RTX 4080 Laptop GPU).

---

## 🚀 Installation

### Prerequisites

- **Omarchy** (Arch Linux + Hyprland + `omarchy-shell`)
- **Rust toolchain** (`cargo` / `rustc`)
- **GTK4 + Libadwaita + PyGObject** (preinstalled on Omarchy, used only for the tiny non-resizable profile rename/create prompt)

### Quick Install

```bash
omarchy plugin add https://github.com/cfarfan/omarchy-rog.git --enable
~/.config/omarchy/plugins/cfarfan.rog/install.sh
```

The first command clones this repo as an Omarchy plugin and puts the widget on your bar. The widget
shows as offline until the second command builds and starts the daemon behind it.

> **Note:** Run `install.sh` as your regular user (do **not** prefix with `sudo`). It prompts for `sudo` internally only to install udev/tmpfiles rules, mask conflicting `asusd.service` (reversible via `sudo systemctl unmask asusd.service`), and apply the Zephyrus G16 OLED DPCD backlight fix if not already present.

### Install from a clone

For development, or to keep the source somewhere else:

```bash
git clone https://github.com/cfarfan/omarchy-rog.git
cd omarchy-rog
./install.sh
```

Here the installer copies the widget (`manifest.json`, `BarWidget.qml`, `i18n/`) into
`~/.config/omarchy/plugins/cfarfan.rog`, replacing what is there, so make plugin changes in the clone.

What `install.sh` does:
1. Compiles `omarchy-rog` in release mode and installs it to `~/.local/bin/omarchy-rog` (plus `omarchy-rog-prompt` for profile create/rename prompts).
2. From a clone, copies the Omarchy bar plugin to `~/.config/omarchy/plugins/cfarfan.rog`; either way validates it and places it in the right section of your bar.
3. Stops and masks `asusd.service` / `asus-shutdown.service` if present so it doesn't fight `omarchy-rog` (skip with `--skip-mask-asusd`).
4. Installs [60-omarchy-rog.rules](udev/60-omarchy-rog.rules) and [omarchy-rog.conf](tmpfiles/omarchy-rog.conf) for non-root HID & sysfs control (and cleans up legacy `99-asus-rog-aura-unlock.rules` since LampArray unlock is built in).
5. Configures Hyprland Fn-key bindings in `~/.config/hypr/bindings.lua` (`Fn+F4` Aura RGB, `Fn+F5` Thermal Profile, `Fn+F6` Screenshot/OCR, and the **ROG key** `XF86Launch1` to toggle the Omarchy bar popup). Skip with `--skip-fn-keys`.
6. Configures Intel OLED DPCD backlight (`/etc/modprobe.d/i915-backlight.conf`) on `GU605*` laptops if not already set (skip with `--skip-backlight`).
7. Installs and starts the `omarchy-rog.service` systemd user unit.

### Updating

```bash
omarchy plugin update cfarfan.rog
~/.config/omarchy/plugins/cfarfan.rog/install.sh
```

The first command pulls the new version; the second rebuilds the daemon and restarts it. From a
clone, `git pull --ff-only` and run `./install.sh` again instead. If the widget still looks like the
old version afterwards, run `omarchy-restart-shell`.

---

## 🎛️ Using the Bar Widget

Click the **ROG icon + mode + CPU temp** (`󰌢 B 52°`) in your Omarchy bar — or press the physical **ROG key** — to open the inline popup (right-click the bar icon to cycle thermal profiles):

- **Power tab**:
  - Live telemetry strip (`CPU RPM · GPU RPM · BAT %`) + header `CPU °C · GPU °C`
  - **Profile**: Left-click cycles profiles · Right-click returns to `auto` · **`⚙`** opens the inline **Profiles Manager** (switch, rename `✎`, delete `✕`, create `+ New`, or 1-click **Quick Add from Open App**)
  - **Thermal**: 1-click pills for **Quiet** / **Balanced** / **Perf**
  - **Charge Limit**: **60%** / **80%** / **100%**
  - **GPU Mode**: **Eco** (`dgpu_disable=1`) / **Std** / **MUX** (`gpu_mux_mode=0`, shows reboot indicator when pending)
- **Lights tab**:
  - **Kbd Backlight**: `Off` / `1` / `2` / `3`
  - **Aura Mode & Speed**: cycle modes (`Static`, `Breathe`, `Cycle`, `Rainbow`, `Strobe`), pick `Slow` / `Med` / `Fast`, and 8 curated RGB color swatches
  - **Slash Lid**: On/Off toggle, cycle all 16 Slash Lighting modes, and `−` / `+` brightness
- **Tuning tab**:
  - Stepper controls for **CPU PL1 (SPL)**, **CPU PL2 (SPPT)**, **GPU Boost**, and **GPU Temp Cap** (bounds discovered dynamically from `asus-armoury`)
  - Toggles for **Panel Overdrive** and **Boot Sound**
- **Fans tab**:
  - Switch between **CPU Fan** and **GPU Fan** (with live RPM)
  - Toggle **Auto** (ASUS firmware curve) vs **Custom**
  - Interactive **8-bar visual fan curve chart** (bars at or below your live temperature highlight in your theme's accent color; click any bar to set its speed directly)
  - In **Custom** mode: 1-click presets (**Silent**, **Balanced**, **Turbo**, **Max**) + 8-point `−` / `+` fine-tuning grid
- **OLED tab** *(automatically hidden on non-OLED laptops)*:
  - Displays detected OLED panel model from eDP EDID (e.g. `SDC ATNA60DL01-0`)
  - **Flicker-Free Dim**: `30..100%` software gamma dimming via `hyprsunset` to avoid low-brightness PWM flicker
  - **Target Mode**: dims inactive Hyprland windows (`decoration:dim_inactive`) to reduce static UI burn-in
  - **Refresh Rate**: 1-click `60Hz` ↔ `240Hz` toggle (also configurable per Hyprland profile!)
  - **Bar Burn-in**: 1-click `Glassy` / `Hidden` / `Opaque` top bar background
  - **Turn OLED Panel Off (DPMS)**: instant blackout so the panel's TCON can run hardware Pixel Refresh

---

## 💻 CLI Reference

| Command | Description |
| :--- | :--- |
| `omarchy-rog daemon` | Run the hardware + Hyprland IPC daemon |
| `omarchy-rog status` | Print live hardware, sensors, lighting, and profiles as JSON |
| `omarchy-rog watch` | Stream real-time JSON updates whenever state changes |
| `omarchy-rog toggle-popup` | Toggle the Omarchy bar popup (bound to the physical ROG key) |
| `omarchy-rog set-perf <quiet\|balanced\|performance>` | Set thermal/power profile |
| `omarchy-rog next-perf [--notify]` | Cycle thermal/power profile |
| `omarchy-rog set-charge-limit <40..100>` | Set battery charge end threshold |
| `omarchy-rog set-kbd-brightness <0..3>` | Set keyboard backlight level |
| `omarchy-rog step-kbd-brightness <+1\|-1>` | Step keyboard backlight level |
| `omarchy-rog set-aura <mode> [c1] [c2] [speed]` | Set Aura RGB (`static`, `breathe`, `cycle`, `rainbow`, `strobe`) |
| `omarchy-rog next-aura [--notify]` / `prev-aura` | Cycle Aura RGB modes |
| `omarchy-rog set-slash <on\|off> [mode] [bright] [int]` | Configure lid Slash Lighting |
| `omarchy-rog toggle-slash` / `next-slash` | Toggle or cycle Slash Lighting |
| `omarchy-rog set-armoury <attr> <val>` | Set Armoury attribute (`ppt_pl1_spl`, `ppt_pl2_sppt`, `nv_dynamic_boost`, `nv_temp_target`, `dgpu_disable`, `gpu_mux_mode`, `panel_overdrive`, `boot_sound`) |
| `omarchy-rog set-fan-curve <cpu\|gpu> <auto\|custom> [pts]` | Toggle auto/custom fan curve or apply preset (`silent`, `balanced`, `aggressive`, `max`) |
| `omarchy-rog set-profile <name\|auto>` | Pin a profile or return to Hyprland auto-switching |
| `omarchy-rog create-profile <name> [regex]` | Create a new per-app profile |
| `omarchy-rog rename-profile <old> <new>` | Rename an existing profile |
| `omarchy-rog delete-profile <name>` | Delete a profile |
| `omarchy-rog set-oled-dim <30..100>` | Set OLED flicker-free software dimming % |
| `omarchy-rog toggle-oled-target` | Toggle OLED Target Mode (dim inactive windows) |
| `omarchy-rog set-refresh-rate <hz>` | Switch internal OLED panel refresh rate (`60` / `240`) |
| `omarchy-rog oled-screen-off` | Turn OLED panel off immediately (DPMS off) |
| `omarchy-rog reload` | Reload `~/.config/omarchy-rog/config.toml` |

---

## ⚙️ Configuration

Auto-generated on first run at `~/.config/omarchy-rog/config.toml`:

```toml
[default]
platform_profile = "balanced"
charge_limit = 80
kbd_brightness = 2
aura_mode = "static"
aura_color1 = "#FF2A2A"
aura_color2 = "#00D4FF"
aura_speed = "normal"
slash_enabled = true
slash_mode = "Flow"
slash_brightness = 128
slash_interval = 2

[[profile]]
name = "Gaming"
class = "(?i)(steam_app_|gamescope|cs2|dota2|AoE2DE)"
platform_profile = "performance"
panel_overdrive = true
aura_mode = "breathe"
aura_color1 = "#FF1E38"
```

---

## 🛠️ Troubleshooting

- **Check daemon logs**:
  ```bash
  journalctl --user -u omarchy-rog -f
  ```
- **Verify sysfs & HID permissions**:
  ```bash
  ls -la /dev/hidraw* /sys/devices/platform/asus-nb-wmi/platform-profile/*/profile
  ```
  Your ASUS `/dev/hidraw*` nodes should show `crw-rw----+` (`60-omarchy-rog.rules`) and sysfs attributes should be group-writable by `wheel` (`omarchy-rog.conf`).
- **Re-enabling `asusd` if ever needed**:
  ```bash
  sudo systemctl unmask asusd.service asus-shutdown.service
  ```

---

## 🙏 Open-Source Credits

- [**G-Helper**](https://github.com/seerge/g-helper) — ASUS Aura RGB `0x5D` HID protocol reference (`app/USB/Aura.cs`).
- [**asusctl**](https://gitlab.com/asus-linux/asusctl) — Slash Lighting `0x5E` HID protocol (`rog-slash`) and Linux `asus-armoury` / `asus-nb-wmi` sysfs conventions.

## 📄 License

Distributed under the **MIT License**. See [LICENSE](LICENSE) for details.
