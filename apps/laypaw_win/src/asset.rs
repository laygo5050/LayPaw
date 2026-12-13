//! Asset pack (.lpimg + rig.json) loader & multi-pet catalog for LayPaw 2.5D desktop pet.

use std::fs;
use std::path::{Path, PathBuf};

use crate::clips::ClipBank;

#[derive(Clone, Debug)]
pub struct ImageLayer {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA bytes (4 bytes per pixel, top-down row major).
    pub data: Vec<u8>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct RigSpec {
    pub version: u32,
    pub name: String,
    pub display_name: String,
    pub size: u32,
    pub head_pivot_x: f32,
    pub head_pivot_y: f32,
    pub tail_pivot_x: f32,
    pub tail_pivot_y: f32,
    pub tail_side_int: i32,
    pub bell_pivot_x: f32,
    pub bell_pivot_y: f32,
    pub paws_ground_y: f32,
    pub eye_l_x: f32,
    pub eye_l_y: f32,
    pub eye_r_x: f32,
    pub eye_r_y: f32,
    pub max_gaze_shift: f32,
}

#[derive(Clone, Debug)]
pub struct PetPack {
    pub pet_id: String,
    pub rig: RigSpec,
    pub idle: ImageLayer,
    pub pet: ImageLayer,
    pub letter: ImageLayer,
    pub idle_sclera: ImageLayer,
    pub eye_iris: ImageLayer,
    /// Raw 4-channel control masks: [B=blink, G=socket, R=head_weight, A=tail_weight]
    pub masks: ImageLayer,
    pub clips: Option<ClipBank>,
}

#[derive(Clone, Debug)]
pub struct PetEntry {
    pub pet_id: String,
    pub display_name: String,
    pub dir: PathBuf,
}

impl ImageLayer {
    pub fn from_lpimg(path: &Path) -> Result<Self, String> {
        let bytes =
            fs::read(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
        Self::read_layer(path, &bytes)
    }

    fn read_layer(path: &Path, bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 12 || &bytes[0..4] != b"LPI1" {
            return Err(format!("Invalid .lpimg header in {}", path.display()));
        }
        let width = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let height = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| format!("Image dimensions overflow in {}", path.display()))?;
        if width < 2 || width != height || width > 4096 || bytes.len() != 12 + expected {
            return Err(format!(
                "Truncated or oversized .lpimg {}: expected {} bytes, got {}",
                path.display(),
                12 + expected,
                bytes.len()
            ));
        }
        Ok(Self {
            width,
            height,
            data: bytes[12..].to_vec(),
        })
    }

    pub fn write_lpimg(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create dir {}: {e}", parent.display()))?;
        }
        let mut out = Vec::with_capacity(12 + self.data.len());
        out.extend_from_slice(b"LPI1");
        out.extend_from_slice(&self.width.to_le_bytes());
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.data);
        fs::write(path, out).map_err(|e| format!("Failed to write {}: {e}", path.display()))
    }
}

pub(crate) fn extract_json_field<'a>(json: &'a str, key: &str) -> Option<&'a str> {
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

pub(crate) fn parse_f32(json: &str, key: &str, default: f32) -> f32 {
    extract_json_field(json, key)
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

fn parse_u32(json: &str, key: &str, default: u32) -> u32 {
    extract_json_field(json, key)
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(default)
}

fn parse_i32(json: &str, key: &str, default: i32) -> i32 {
    extract_json_field(json, key)
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or(default)
}

impl RigSpec {
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        if !json.trim_start().starts_with('{') {
            return Err("rig.json is not a JSON object".to_string());
        }
        let name = extract_json_field(json, "name")
            .or_else(|| extract_json_field(json, "pet_id"))
            .unwrap_or("Juzi")
            .to_string();
        let display_name = extract_json_field(json, "display_name")
            .unwrap_or(&name)
            .to_string();
        let tail_side_int = match extract_json_field(json, "tail_side") {
            Some("left") => -1,
            Some("right") => 1,
            Some("none") => 0,
            _ => parse_i32(json, "tail_side_int", -1),
        };
        Ok(Self {
            version: parse_u32(json, "version", 1),
            name,
            display_name,
            size: parse_u32(json, "size", 512),
            head_pivot_x: parse_f32(json, "head_pivot_x", 0.54),
            head_pivot_y: parse_f32(json, "head_pivot_y", 0.56),
            tail_pivot_x: parse_f32(json, "tail_pivot_x", 0.22),
            tail_pivot_y: parse_f32(json, "tail_pivot_y", 0.72),
            tail_side_int,
            bell_pivot_x: parse_f32(json, "bell_pivot_x", 0.55),
            bell_pivot_y: parse_f32(json, "bell_pivot_y", 0.61),
            paws_ground_y: parse_f32(json, "paws_ground_y", 0.92),
            eye_l_x: parse_f32(json, "eye_l_x", 0.443),
            eye_l_y: parse_f32(json, "eye_l_y", 0.346),
            eye_r_x: parse_f32(json, "eye_r_x", 0.712),
            eye_r_y: parse_f32(json, "eye_r_y", 0.296),
            max_gaze_shift: parse_f32(json, "max_gaze_shift", 0.017),
        })
    }
}

pub fn resolve_assets_root() -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets"));
            candidates.push(
                dir.join("..")
                    .join("..")
                    .join("build")
                    .join("laypaw_win")
                    .join("assets"),
            );
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets"));
        candidates.push(cwd.join("build").join("laypaw_win").join("assets"));
        candidates.push(
            cwd.join("..")
                .join("..")
                .join("build")
                .join("laypaw_win")
                .join("assets"),
        );
    }

    for cand in &candidates {
        if cand.join("pets").is_dir() || cand.join("juzi").join("idle.lpimg").is_file() {
            return Ok(cand.clone());
        }
    }
    Err(format!(
        "Could not locate LayPaw assets root (checked: {})",
        candidates
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

pub fn resolve_import_script() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("tools").join("pet_pipeline").join("import_pet.py"));
            candidates.push(
                dir.join("..")
                    .join("..")
                    .join("tools")
                    .join("pet_pipeline")
                    .join("import_pet.py"),
            );
            candidates.push(
                dir.join("..")
                    .join("..")
                    .join("..")
                    .join("tools")
                    .join("pet_pipeline")
                    .join("import_pet.py"),
            );
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("tools").join("pet_pipeline").join("import_pet.py"));
        candidates.push(
            cwd.join("..")
                .join("..")
                .join("tools")
                .join("pet_pipeline")
                .join("import_pet.py"),
        );
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub fn list_pet_entries(assets_root: &Path) -> Vec<PetEntry> {
    let mut entries = Vec::new();
    let mut seen = Vec::new();

    let pets_dir = assets_root.join("pets");
    if let Ok(rd) = fs::read_dir(&pets_dir) {
        for item in rd.flatten() {
            let p = item.path();
            if p.is_dir() && p.join("idle.lpimg").is_file() && p.join("rig.json").is_file() {
                if let Some(id) = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string())
                {
                    if id.starts_with('.') {
                        continue;
                    }
                    let dname = fs::read_to_string(p.join("rig.json"))
                        .ok()
                        .and_then(|txt| RigSpec::from_json_str(&txt).ok())
                        .map(|r| r.display_name)
                        .unwrap_or_else(|| id.clone());
                    seen.push(id.clone());
                    entries.push(PetEntry {
                        pet_id: id,
                        display_name: dname,
                        dir: p,
                    });
                }
            }
        }
    }

    // Legacy fallback: assets/juzi
    let legacy_juzi = assets_root.join("juzi");
    if !seen.iter().any(|s| s == "juzi")
        && legacy_juzi.join("idle.lpimg").is_file()
        && legacy_juzi.join("rig.json").is_file()
    {
        entries.push(PetEntry {
            pet_id: "juzi".to_string(),
            display_name: "橘子 (默认)".to_string(),
            dir: legacy_juzi.clone(),
        });
    }

    if !entries.iter().any(|p| p.pet_id == "juzi") {
        entries.push(PetEntry {
            pet_id: "juzi".into(),
            display_name: "橘子".into(),
            dir: legacy_juzi.clone(),
        });
    }
    entries.sort_by(|a, b| a.pet_id.cmp(&b.pet_id));
    entries
}

pub fn resolve_pet_dir(assets_root: &Path, pet_id: &str) -> Result<PathBuf, String> {
    let p1 = assets_root.join("pets").join(pet_id);
    if p1.join("idle.lpimg").is_file() && p1.join("rig.json").is_file() {
        return Ok(p1);
    }
    let p2 = assets_root.join(pet_id);
    if p2.join("idle.lpimg").is_file() && p2.join("rig.json").is_file() {
        return Ok(p2);
    }
    Err(format!(
        "Pet pack '{}' not found under {}",
        pet_id,
        assets_root.display()
    ))
}

impl PetPack {
    pub fn bundled() -> Result<Self, String> {
        macro_rules! frame {
            ($f:literal) => {
                ImageLayer::read_layer(Path::new($f), include_bytes!(concat!("../pack/juzi/", $f)))?
            };
        }
        Ok(Self {
            pet_id: "juzi".into(),
            rig: RigSpec::from_json_str(include_str!("../pack/juzi/rig.json"))?,
            idle: frame!("idle.lpimg"),
            pet: frame!("pet.lpimg"),
            letter: frame!("letter.lpimg"),
            idle_sclera: frame!("idle_sclera.lpimg"),
            eye_iris: frame!("eye_iris.lpimg"),
            masks: frame!("masks.lpimg"),
            clips: None,
        })
    }

    pub fn load_by_id(assets_root: &Path, pet_id: &str) -> Result<Self, String> {
        // The eight side exposures match the bundled Juzi sitting rig. New pet
        // IDs continue to use their own packs and never borrow Juzi's side poses.
        if pet_id == "juzi" {
            return Self::bundled();
        }
        let dir = resolve_pet_dir(assets_root, pet_id)?;
        Self::load_from_dir(&dir, pet_id)
    }

    pub fn load_from_dir(dir: &Path, pet_id: &str) -> Result<Self, String> {
        let rig_raw = fs::read_to_string(dir.join("rig.json"))
            .map_err(|e| format!("Failed to read rig.json: {e}"))?;
        let rig = RigSpec::from_json_str(&rig_raw)?;
        let idle = ImageLayer::from_lpimg(&dir.join("idle.lpimg"))?;
        let pet = ImageLayer::from_lpimg(&dir.join("pet.lpimg"))?;
        let letter = ImageLayer::from_lpimg(&dir.join("letter.lpimg"))?;
        let idle_sclera = ImageLayer::from_lpimg(&dir.join("idle_sclera.lpimg"))?;
        let eye_iris = ImageLayer::from_lpimg(&dir.join("eye_iris.lpimg"))?;
        let masks = ImageLayer::from_lpimg(&dir.join("masks.lpimg"))?;

        for (name, layer) in [
            ("idle", &idle),
            ("pet", &pet),
            ("letter", &letter),
            ("idle_sclera", &idle_sclera),
            ("eye_iris", &eye_iris),
            ("masks", &masks),
        ] {
            if layer.width != idle.width || layer.height != idle.height {
                return Err(format!("Layer {name} dimensions do not match idle"));
            }
        }

        let clips = ClipBank::try_load(dir)?;

        Ok(Self {
            pet_id: pet_id.to_string(),
            rig,
            idle,
            pet,
            letter,
            idle_sclera,
            eye_iris,
            masks,
            clips,
        })
    }
}
