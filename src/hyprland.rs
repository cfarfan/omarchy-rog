use std::env;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use crate::json;

#[derive(Debug, Clone)]
pub struct WindowEvent {
    pub class: String,
    #[allow(dead_code)]
    pub title: String,
}

fn hyprland_event_socket() -> Option<PathBuf> {
    let sig = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let runtime = env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let path = PathBuf::from(runtime)
        .join("hypr")
        .join(sig)
        .join(".socket2.sock");
    if path.exists() {
        Some(path)
    } else {
        None
    }
}

pub fn spawn_window_listener(tx: Sender<WindowEvent>) {
    thread::spawn(move || loop {
        let Some(sock_path) = hyprland_event_socket() else {
            thread::sleep(Duration::from_secs(2));
            continue;
        };

        let Ok(stream) = UnixStream::connect(&sock_path) else {
            thread::sleep(Duration::from_secs(2));
            continue;
        };

        let reader = BufReader::new(stream);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(rest) = line.strip_prefix("activewindow>>") {
                let (class, title) = rest.split_once(',').unwrap_or((rest, ""));
                let _ = tx.send(WindowEvent {
                    class: class.to_string(),
                    title: title.to_string(),
                });
            }
        }

        thread::sleep(Duration::from_secs(1));
    });
}

pub fn list_open_window_classes() -> Vec<String> {
    let Ok(out) = Command::new("hyprctl").args(["clients", "-j"]).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut classes = json::extract_all_strings(&text, "class");
    classes.retain(|c| !c.trim().is_empty());
    classes.sort();
    classes.dedup();
    classes
}
