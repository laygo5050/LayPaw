//! Persistent portable configuration & multi-monitor work-area clamping.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppConfig {
    pub x: i32,
    pub y: i32,
    pub has_saved_pos: bool,
    pub size_px: i32,
    pub always_on_top: bool,
    pub paused: bool,
    pub autonomous: bool,
    pub active_pet: String,
    pub idle_sleep_secs: u32,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            x: 0,
            y: 0,
            has_saved_pos: false,
            size_px: 384,
            always_on_top: true,
            paused: false,
            autonomous: true,
            active_pet: "juzi".to_string(),
            idle_sleep_secs: 180,
        }
    }
}

impl AppConfig {
    pub fn clamp_size(size_px: i32) -> i32 {
        match size_px {
            ..=210 => 192,
            211..=288 => 256,
            289..=352 => 320,
            353..=416 => 384,
            417..=480 => 448,
            _ => 512,
        }
    }

    pub fn from_json_str(json: &str) -> Self {
        let mut cfg = Self::default();
        if !json.trim_start().starts_with('{') {
            return cfg;
        }
        if let Some(x) = parse_i32(json, "x") {
            cfg.x = x;
            cfg.has_saved_pos = true;
        }
        if let Some(y) = parse_i32(json, "y") {
            cfg.y = y;
            cfg.has_saved_pos = cfg.has_saved_pos && true;
        } else {
            cfg.has_saved_pos = false;
        }
        if let Some(s) = parse_i32(json, "size_px") {
            cfg.size_px = Self::clamp_size(s);
        }
        if let Some(top) = parse_bool(json, "always_on_top") {
            cfg.always_on_top = top;
        }
        cfg.autonomous = parse_bool(json, "autonomous").unwrap_or(true);
        if let Some(p) = parse_bool(json, "paused") {
            cfg.paused = p;
        }
        if let Some(pet) = parse_str(json, "active_pet") {
            if !pet.is_empty() {
                cfg.active_pet = pet;
            }
        }
        if let Some(idle_s) = parse_u32(json, "idle_sleep_secs") {
            cfg.idle_sleep_secs = idle_s.clamp(10, 86400);
        }
        cfg
    }

    pub fn to_json_string(&self) -> String {
        let safe_pet = self.active_pet.replace('"', "");
        format!(
            "{{\n  \"x\": {},\n  \"y\": {},\n  \"size_px\": {},\n  \"always_on_top\": {},\n  \"paused\": {},\n  \"autonomous\": {},\n  \"active_pet\": \"{}\",\n  \"idle_sleep_secs\": {}\n}}\n",
            self.x,
            self.y,
            self.size_px,
            self.always_on_top,
            self.paused,
            self.autonomous,
            safe_pet,
            self.idle_sleep_secs
        )
    }

    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(txt) => Self::from_json_str(&txt),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, self.to_json_string());
    }
}

pub fn default_config_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("laypaw_config.json");
        }
    }
    PathBuf::from("laypaw_config.json")
}

/// Clamp window top-left so at least `margin` pixels stay inside the work area (supports negative monitor coordinates!).
pub fn clamp_to_work_area(x: i32, y: i32, size_px: i32, work: WorkRect) -> (i32, i32) {
    let min_x = work.left - (size_px / 4);
    let max_x = (work.right - size_px + size_px / 4).max(min_x);
    let min_y = work.top - (size_px / 6);
    let max_y = (work.bottom - size_px + size_px / 8).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

/// Default dock position: bottom-right of primary work area sitting neatly above the taskbar.
pub fn default_dock_position(size_px: i32, work: WorkRect) -> (i32, i32) {
    let x = (work.right - size_px - 36).max(work.left);
    let y = (work.bottom - size_px + (size_px as f32 * 0.02) as i32).max(work.top);
    (x, y)
}

fn find_val<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    let val = rest[colon + 1..].trim_start();
    if let Some(stripped) = val.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(&stripped[..end])
    } else {
        let end = val
            .find(|c: char| c == ',' || c == '}' || c.is_whitespace())
            .unwrap_or(val.len());
        Some(&val[..end])
    }
}

fn parse_i32(json: &str, key: &str) -> Option<i32> {
    find_val(json, key)?.parse::<i32>().ok()
}

fn parse_u32(json: &str, key: &str) -> Option<u32> {
    find_val(json, key)?.parse::<u32>().ok()
}

fn parse_bool(json: &str, key: &str) -> Option<bool> {
    match find_val(json, key)? {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn parse_str(json: &str, key: &str) -> Option<String> {
    Some(find_val(json, key)?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_install_becomes_autonomous() {
        let c = AppConfig::from_json_str(r#"{"x":900,"y":165,"paused":false}"#);
        assert!(c.has_saved_pos && c.autonomous);
    }
    #[test]
    fn corrupt_config_falls_back_cleanly() {
        let cfg = AppConfig::from_json_str("not valid json {{{");
        assert_eq!(cfg, AppConfig::default());
    }

    #[test]
    fn roundtrip_and_negative_monitor_clamp() {
        let cfg = AppConfig {
            x: -1200,
            y: 300,
            has_saved_pos: true,
            size_px: 192,
            always_on_top: false,
            paused: true,
            autonomous: false,
            active_pet: "calico_cat".to_string(),
            idle_sleep_secs: 240,
        };
        let parsed = AppConfig::from_json_str(&cfg.to_json_string());
        assert_eq!(parsed, cfg);

        let clamped = AppConfig::from_json_str(r#"{"idle_sleep_secs":2}"#);
        assert_eq!(clamped.idle_sleep_secs, 10);

        let neg_work = WorkRect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let (cx, cy) = clamp_to_work_area(-2500, 1200, 192, neg_work);
        assert!(cx >= neg_work.left - 48 && cx < 0);
        assert!(cy <= neg_work.bottom);

        assert_eq!(AppConfig::default().size_px, 384);
        assert_eq!(AppConfig::clamp_size(512), 512);
    }
}
