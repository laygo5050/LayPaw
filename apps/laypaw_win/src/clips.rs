//! Matted animated clip bank & seamless hub-loop state machine for photo-to-video pets.

use std::fs;
use std::path::Path;

use crate::asset::{extract_json_field, parse_f32, ImageLayer};
use crate::motion::{blit_sprite_bgra, decode_png_rgba};
use crate::physics::{PetSim, PetState};
use crate::renderer::{draw_particle, PetRenderer};

#[derive(Clone, Debug)]
pub struct ClipSeq {
    pub frames: Vec<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct ClipBank {
    pub fps: f32,
    pub idle: ClipSeq,
    pub actions: Vec<ClipSeq>,
    pub pet: Option<ClipSeq>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Idle,
    Action(usize),
    Pet,
}

pub struct ClipPlayer {
    pub kind: ClipKind,
    pub elapsed: f32,
    idle_loops_remaining: u32,
    seed: u32,
    was_petted: bool,
    cache: Option<(ClipKind, usize, ImageLayer)>,
}

fn lcg_next(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    *seed
}

fn extract_json_string_array(json: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let Some(pos) = json.find(&needle) else {
        return Vec::new();
    };
    let rest = &json[pos + needle.len()..];
    let Some(lb) = rest.find('[') else {
        return Vec::new();
    };
    let after = &rest[lb + 1..];
    let Some(rb) = after.find(']') else {
        return Vec::new();
    };
    let body = &after[..rb];
    let mut items = Vec::new();
    let mut cur = body;
    while let Some(q1) = cur.find('"') {
        let tail = &cur[q1 + 1..];
        let Some(q2) = tail.find('"') else {
            break;
        };
        let s = tail[..q2].trim();
        if !s.is_empty() {
            items.push(s.to_string());
        }
        cur = &tail[q2 + 1..];
    }
    items
}

fn load_clip_seq(clips_root: &Path, name: &str) -> Result<ClipSeq, String> {
    let dir = clips_root.join(name);
    if !dir.is_dir() {
        return Err(format!("Clip folder missing: {}", dir.display()));
    }
    let mut paths: Vec<_> = fs::read_dir(&dir)
        .map_err(|e| format!("Failed reading {}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("png"))
                    .unwrap_or(false)
        })
        .collect();
    paths.sort();
    if paths.is_empty() {
        return Err(format!("No PNG frames found in {}", dir.display()));
    }
    let mut frames = Vec::with_capacity(paths.len());
    for p in paths {
        let bytes = fs::read(&p).map_err(|e| format!("Failed reading {}: {e}", p.display()))?;
        frames.push(bytes);
    }
    Ok(ClipSeq { frames })
}

impl ClipBank {
    pub fn try_load(pet_dir: &Path) -> Result<Option<Self>, String> {
        let manifest_path = pet_dir.join("clips.json");
        if !manifest_path.is_file() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&manifest_path)
            .map_err(|e| format!("Failed reading {}: {e}", manifest_path.display()))?;
        let clips_root = pet_dir.join("clips");
        let fps = parse_f32(&raw, "fps", 12.0).clamp(1.0, 60.0);
        let idle_name = extract_json_field(&raw, "idle")
            .ok_or_else(|| "clips.json missing 'idle' clip name".to_string())?;
        let idle = load_clip_seq(&clips_root, idle_name)?;
        let pet = match extract_json_field(&raw, "pet") {
            Some(p_name) if !p_name.is_empty() => Some(load_clip_seq(&clips_root, p_name)?),
            _ => None,
        };
        let mut actions = Vec::new();
        for act_name in extract_json_string_array(&raw, "actions") {
            actions.push(load_clip_seq(&clips_root, &act_name)?);
        }
        Ok(Some(Self {
            fps,
            idle,
            actions,
            pet,
        }))
    }
}

impl ClipPlayer {
    pub fn new(seed: u32) -> Self {
        Self {
            kind: ClipKind::Idle,
            elapsed: 0.0,
            idle_loops_remaining: 1,
            seed: seed | 1,
            was_petted: false,
            cache: None,
        }
    }

    pub fn reset(&mut self) {
        self.kind = ClipKind::Idle;
        self.elapsed = 0.0;
        self.idle_loops_remaining = 1;
        self.was_petted = false;
        self.cache = None;
    }

    pub fn step(&mut self, bank: &ClipBank, dt: f32, autonomous: bool, sim: &PetSim) {
        let is_petted = sim.state == PetState::Petted || sim.pet_blend > 0.35;
        if is_petted && !self.was_petted && bank.pet.is_some() && self.kind != ClipKind::Pet {
            self.kind = ClipKind::Pet;
            self.elapsed = 0.0;
        }
        self.was_petted = is_petted;

        let step_dt = dt.clamp(0.0, 0.25);
        self.elapsed += step_dt;

        let seq_len = self.sequence_for(bank).frames.len().max(1);
        let dur = (seq_len as f32) / bank.fps;

        if self.elapsed < dur {
            return;
        }

        match self.kind {
            ClipKind::Idle => {
                let completed = (self.elapsed / dur).floor() as u32;
                self.elapsed %= dur;
                if autonomous && !bank.actions.is_empty() && sim.state == PetState::Idle {
                    if self.idle_loops_remaining <= completed {
                        let pick = (lcg_next(&mut self.seed) as usize) % bank.actions.len();
                        self.kind = ClipKind::Action(pick);
                        self.elapsed = 0.0;
                        self.idle_loops_remaining = 1 + (lcg_next(&mut self.seed) % 2);
                    } else {
                        self.idle_loops_remaining -= completed;
                    }
                }
            }
            ClipKind::Action(_) => {
                self.kind = ClipKind::Idle;
                self.elapsed = 0.0;
            }
            ClipKind::Pet => {
                if is_petted {
                    self.elapsed %= dur;
                } else {
                    self.kind = ClipKind::Idle;
                    self.elapsed = 0.0;
                }
            }
        }
    }

    fn sequence_for<'a>(&self, bank: &'a ClipBank) -> &'a ClipSeq {
        match self.kind {
            ClipKind::Idle => &bank.idle,
            ClipKind::Action(idx) => bank.actions.get(idx).unwrap_or(&bank.idle),
            ClipKind::Pet => bank.pet.as_ref().unwrap_or(&bank.idle),
        }
    }

    fn current_layer(&mut self, bank: &ClipBank) -> Result<&ImageLayer, String> {
        let seq = self.sequence_for(bank);
        let idx = ((self.elapsed * bank.fps).floor() as usize).min(seq.frames.len() - 1);
        let hit = self
            .cache
            .as_ref()
            .map(|(k, i, _)| *k == self.kind && *i == idx)
            .unwrap_or(false);
        if !hit {
            let decoded = decode_png_rgba(&seq.frames[idx])?;
            self.cache = Some((self.kind, idx, decoded));
        }
        Ok(&self.cache.as_ref().unwrap().2)
    }

    pub fn render(&mut self, bank: &ClipBank, renderer: &mut PetRenderer, sim: &PetSim) {
        let size = (renderer.buffer.len() as f64 / 4.0).sqrt() as usize;
        if let Ok(sprite) = self.current_layer(bank) {
            let stretch = (1.0 + sim.squash * 0.45).clamp(0.88, 1.12);
            blit_sprite_bgra(
                &mut renderer.buffer,
                size,
                sprite,
                false,
                0.96,
                0.97,
                sim.drag_angle,
                stretch,
                0.0,
            );
        }
        for p in &sim.particles {
            draw_particle(&mut renderer.buffer, size, p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny_png(rgba: [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            let data = [
                rgba[0], rgba[1], rgba[2], rgba[3], rgba[0], rgba[1], rgba[2], rgba[3], rgba[0],
                rgba[1], rgba[2], rgba[3], rgba[0], rgba[1], rgba[2], rgba[3],
            ];
            writer.write_image_data(&data).unwrap();
        }
        out
    }

    fn make_bank() -> ClipBank {
        ClipBank {
            fps: 10.0,
            idle: ClipSeq {
                frames: vec![tiny_png([100, 100, 100, 255]); 4],
            },
            actions: vec![ClipSeq {
                frames: vec![tiny_png([200, 150, 150, 255]); 4],
            }],
            pet: Some(ClipSeq {
                frames: vec![tiny_png([220, 180, 120, 255]); 4],
            }),
        }
    }

    #[test]
    fn extract_array_and_hub_transitions_work() {
        let items = extract_json_string_array(
            r#"{"fps": 12, "idle": "a", "actions": ["yawn", "look"]}"#,
            "actions",
        );
        assert_eq!(items, vec!["yawn", "look"]);

        let bank = make_bank();
        let mut player = ClipPlayer::new(42);
        let mut sim = PetSim::new();

        // Two 0.22s steps (>= 0.40s for 4 frames @ 10fps) complete 1st idle loop -> triggers action
        player.step(&bank, 0.22, true, &sim);
        player.step(&bank, 0.22, true, &sim);
        assert_eq!(player.kind, ClipKind::Action(0));
        assert_eq!(player.elapsed, 0.0);

        // Action finishes -> returns smoothly to Idle frame 0
        player.step(&bank, 0.22, true, &sim);
        player.step(&bank, 0.22, true, &sim);
        assert_eq!(player.kind, ClipKind::Idle);

        // Petting immediately switches to Pet clip, then returns to Idle once petting ends
        sim.trigger_pet(1.0);
        sim.step(0.05);
        player.step(&bank, 0.05, true, &sim);
        assert_eq!(player.kind, ClipKind::Pet);

        sim.state = PetState::Idle;
        sim.pet_blend = 0.0;
        player.step(&bank, 0.22, true, &sim);
        player.step(&bank, 0.22, true, &sim);
        assert_eq!(player.kind, ClipKind::Idle);
    }

    #[test]
    fn renders_premultiplied_clip_frame() {
        let bank = make_bank();
        let mut player = ClipPlayer::new(7);
        let mut renderer = PetRenderer::new(192);
        let sim = PetSim::new();
        player.render(&bank, &mut renderer, &sim);
        assert!(renderer.alpha_at(96, 96) > 200);
        assert!(renderer
            .buffer
            .chunks_exact(4)
            .all(|px| px[..3].iter().all(|&v| v <= px[3])));
    }
}
