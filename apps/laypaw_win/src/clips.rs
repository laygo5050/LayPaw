//! Streaming matted clip bank, crossfade blender, and autonomous roaming state machine.

use std::fs;
use std::path::{Path, PathBuf};

use crate::asset::{extract_json_field, parse_f32, ImageLayer};
use crate::config::WorkRect;
use crate::motion::{blit_sprite_bgra, decode_png_rgba};
use crate::physics::{PetSim, PetState};
use crate::renderer::{draw_particle, PetRenderer};
use crate::travel::Trip;

const FADE_SECS: f32 = 0.10;

#[derive(Clone, Debug)]
pub enum ClipFrames {
    Files(Vec<PathBuf>),
    #[cfg(test)]
    Bytes(Vec<Vec<u8>>),
}

impl ClipFrames {
    pub fn len(&self) -> usize {
        match self {
            Self::Files(v) => v.len(),
            #[cfg(test)]
            Self::Bytes(v) => v.len(),
        }
    }

    pub fn decode_frame(&self, idx: usize) -> Result<ImageLayer, String> {
        match self {
            Self::Files(v) => {
                let bytes = fs::read(&v[idx])
                    .map_err(|e| format!("Failed reading {}: {e}", v[idx].display()))?;
                decode_png_rgba(&bytes)
            }
            #[cfg(test)]
            Self::Bytes(v) => decode_png_rgba(&v[idx]),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClipSeq {
    pub frames: ClipFrames,
}

#[derive(Clone, Debug)]
pub struct ClipBank {
    pub fps: f32,
    pub idle: ClipSeq,
    pub actions: Vec<ClipSeq>,
    pub nap: Option<ClipSeq>,
    pub walk: Option<ClipSeq>,
    pub pet: Option<ClipSeq>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Idle,
    Action(usize),
    Nap,
    Walk,
    Pet,
}

impl ClipKind {
    fn is_walk(self) -> bool {
        matches!(self, Self::Walk)
    }
}

pub struct ClipPlayer {
    pub kind: ClipKind,
    pub elapsed: f32,
    pub facing_left: bool,
    idle_loops_remaining: u32,
    seed: u32,
    was_petted: bool,
    bag: Vec<ClipKind>,
    trip: Option<Trip>,
    cache: Option<(ClipKind, usize, ImageLayer)>,
    fade_from: Option<(ImageLayer, bool)>,
    fade_age: f32,
    scratch: Vec<u8>,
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
    let mut paths: Vec<PathBuf> = fs::read_dir(&dir)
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
    Ok(ClipSeq {
        frames: ClipFrames::Files(paths),
    })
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
        let fps = parse_f32(&raw, "fps", 10.0).clamp(1.0, 60.0);
        let idle_name = extract_json_field(&raw, "idle")
            .ok_or_else(|| "clips.json missing 'idle' clip name".to_string())?;
        let idle = load_clip_seq(&clips_root, idle_name)?;
        let opt_seq = |field: &str| -> Result<Option<ClipSeq>, String> {
            match extract_json_field(&raw, field) {
                Some(name) if !name.is_empty() => Ok(Some(load_clip_seq(&clips_root, name)?)),
                _ => Ok(None),
            }
        };
        let nap = opt_seq("nap")?;
        let walk = opt_seq("walk")?;
        let pet = opt_seq("pet")?;
        let mut actions = Vec::new();
        for act_name in extract_json_string_array(&raw, "actions") {
            actions.push(load_clip_seq(&clips_root, &act_name)?);
        }
        Ok(Some(Self {
            fps,
            idle,
            actions,
            nap,
            walk,
            pet,
        }))
    }
}

impl ClipPlayer {
    pub fn new(seed: u32) -> Self {
        Self {
            kind: ClipKind::Idle,
            elapsed: 0.0,
            facing_left: false,
            idle_loops_remaining: 1,
            seed: seed | 1,
            was_petted: false,
            bag: Vec::new(),
            trip: None,
            cache: None,
            fade_from: None,
            fade_age: FADE_SECS,
            scratch: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        self.kind = ClipKind::Idle;
        self.elapsed = 0.0;
        self.facing_left = false;
        self.idle_loops_remaining = 1;
        self.was_petted = false;
        self.bag.clear();
        self.trip = None;
        self.cache = None;
        self.fade_from = None;
        self.fade_age = FADE_SECS;
    }

    fn transition_to(&mut self, next: ClipKind, bank: &ClipBank) {
        if self.kind == next {
            return;
        }
        if self.kind.is_walk() != next.is_walk() {
            // Switch directly between sitting and walking groups without ghosting crossfade.
            self.fade_from = None;
            self.fade_age = FADE_SECS;
        } else if let Ok(prev) = self.ensure_cached(bank) {
            self.fade_from = Some((prev, self.facing_left));
            self.fade_age = 0.0;
        } else {
            self.fade_from = None;
            self.fade_age = FADE_SECS;
        }
        self.kind = next;
        self.elapsed = 0.0;
        if next != ClipKind::Walk {
            self.facing_left = false;
            self.trip = None;
        }
    }

    fn next_autonomous_behavior(&mut self, bank: &ClipBank) -> ClipKind {
        if self.bag.is_empty() {
            for i in 0..bank.actions.len() {
                self.bag.push(ClipKind::Action(i));
            }
            if bank.nap.is_some() {
                self.bag.push(ClipKind::Nap);
            }
            if bank.walk.is_some() {
                self.bag.push(ClipKind::Walk);
                self.bag.push(ClipKind::Walk);
            }
            // Fisher-Yates shuffle with deterministic LCG
            let len = self.bag.len();
            for i in (1..len).rev() {
                let j = (lcg_next(&mut self.seed) as usize) % (i + 1);
                self.bag.swap(i, j);
            }
        }
        self.bag.pop().unwrap_or(ClipKind::Idle)
    }

    pub fn step(
        &mut self,
        bank: &ClipBank,
        dt: f32,
        autonomous: bool,
        mut x: i32,
        size: i32,
        area: WorkRect,
        sim: &PetSim,
    ) -> i32 {
        let is_petted = sim.state == PetState::Petted || sim.pet_blend > 0.35;
        if is_petted && !self.was_petted && bank.pet.is_some() && self.kind != ClipKind::Pet {
            self.transition_to(ClipKind::Pet, bank);
        }
        self.was_petted = is_petted;

        if sim.state == PetState::Dragging || sim.state == PetState::Sleep {
            self.trip = None;
            if self.kind == ClipKind::Walk {
                self.transition_to(ClipKind::Idle, bank);
            }
        }

        let step_dt = dt.clamp(0.0, 0.25);
        self.elapsed += step_dt;
        if self.fade_from.is_some() {
            self.fade_age += step_dt;
            if self.fade_age >= FADE_SECS {
                self.fade_from = None;
            }
        }

        if self.kind == ClipKind::Walk {
            if !autonomous || sim.state != PetState::Idle {
                self.transition_to(ClipKind::Idle, bank);
            } else if let Some(mut trip) = self.trip.take() {
                let stride = trip.advance(step_dt);
                x = stride.x;
                self.facing_left = stride.left;
                if stride.done {
                    self.transition_to(ClipKind::Idle, bank);
                    return x;
                }
                self.trip = Some(trip);
            } else {
                self.transition_to(ClipKind::Idle, bank);
            }
        }

        let seq_len = self.sequence_for(bank).frames.len().max(1);
        let dur = (seq_len as f32) / bank.fps;
        if self.elapsed < dur {
            return x;
        }

        match self.kind {
            ClipKind::Idle => {
                let completed = (self.elapsed / dur).floor() as u32;
                self.elapsed %= dur;
                if autonomous && sim.state == PetState::Idle {
                    if self.idle_loops_remaining <= completed {
                        let pick = self.next_autonomous_behavior(bank);
                        if pick == ClipKind::Walk {
                            let prefer_left = (lcg_next(&mut self.seed) & 1) == 0;
                            let bodies = 1.2 + ((lcg_next(&mut self.seed) % 100) as f32) * 0.015;
                            if let Some(mut trip) =
                                Trip::plan(x, size, area, prefer_left, bodies, 0.24)
                            {
                                let start_left = trip.advance(0.0).left;
                                self.trip = Some(trip);
                                self.transition_to(ClipKind::Walk, bank);
                                self.facing_left = start_left;
                            } else if !bank.actions.is_empty() {
                                let idx =
                                    (lcg_next(&mut self.seed) as usize) % bank.actions.len();
                                self.transition_to(ClipKind::Action(idx), bank);
                            }
                        } else if pick != ClipKind::Idle {
                            self.transition_to(pick, bank);
                        }
                        self.idle_loops_remaining = 1;
                    } else {
                        self.idle_loops_remaining -= completed;
                    }
                }
            }
            ClipKind::Walk => {
                self.elapsed %= dur;
            }
            ClipKind::Action(_) | ClipKind::Nap => {
                self.transition_to(ClipKind::Idle, bank);
            }
            ClipKind::Pet => {
                if is_petted {
                    self.elapsed %= dur;
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
        }
        x
    }

    fn sequence_for<'a>(&self, bank: &'a ClipBank) -> &'a ClipSeq {
        match self.kind {
            ClipKind::Idle => &bank.idle,
            ClipKind::Action(idx) => bank.actions.get(idx).unwrap_or(&bank.idle),
            ClipKind::Nap => bank.nap.as_ref().unwrap_or(&bank.idle),
            ClipKind::Walk => bank.walk.as_ref().unwrap_or(&bank.idle),
            ClipKind::Pet => bank.pet.as_ref().unwrap_or(&bank.idle),
        }
    }

    fn ensure_cached(&mut self, bank: &ClipBank) -> Result<ImageLayer, String> {
        let seq = self.sequence_for(bank);
        let idx = ((self.elapsed * bank.fps).floor() as usize).min(seq.frames.len() - 1);
        let hit = self
            .cache
            .as_ref()
            .map(|(k, i, _)| *k == self.kind && *i == idx)
            .unwrap_or(false);
        if !hit {
            let decoded = seq.frames.decode_frame(idx)?;
            self.cache = Some((self.kind, idx, decoded));
        }
        Ok(self.cache.as_ref().unwrap().2.clone())
    }

    pub fn render(&mut self, bank: &ClipBank, renderer: &mut PetRenderer, sim: &PetSim) {
        let size = (renderer.buffer.len() as f64 / 4.0).sqrt() as usize;
        let stretch = (1.0 + sim.squash * 0.40).clamp(0.88, 1.12);
        let cur = self.ensure_cached(bank);
        if let Ok(sprite) = cur {
            blit_sprite_bgra(
                &mut renderer.buffer,
                size,
                &sprite,
                self.facing_left,
                0.96,
                0.965,
                sim.drag_angle,
                stretch,
                0.0,
            );
            if let Some((prev, prev_facing_left)) = self.fade_from.as_ref() {
                let w_cur = (self.fade_age / FADE_SECS).clamp(0.0, 1.0);
                let w_prev = 1.0 - w_cur;
                if w_prev > 0.02 {
                    self.scratch.resize(size * size * 4, 0);
                    blit_sprite_bgra(
                        &mut self.scratch,
                        size,
                        prev,
                        *prev_facing_left,
                        0.96,
                        0.965,
                        sim.drag_angle,
                        stretch,
                        0.0,
                    );
                    let w1 = (w_cur * 256.0) as u32;
                    let w0 = 256 - w1;
                    for (dst, &src) in renderer.buffer.iter_mut().zip(self.scratch.iter()) {
                        *dst = ((*dst as u32 * w1 + src as u32 * w0 + 128) >> 8) as u8;
                    }
                }
            }
        }
        if sim.state != PetState::Dragging {
            blend_ground_shadow(&mut renderer.buffer, size, 0.94);
        }
        for p in &sim.particles {
            draw_particle(&mut renderer.buffer, size, p);
        }
    }
}

/// Soft ambient elliptical ground contact shadow under the paws (keeps borders alpha=0).
fn blend_ground_shadow(buf: &mut [u8], size: usize, ground_y_frac: f32) {
    if size < 16 {
        return;
    }
    let cx = 0.50 * size as f32;
    let cy = ground_y_frac * size as f32;
    let rx = 0.27 * size as f32;
    let ry = 0.026 * size as f32;
    let y0 = ((cy - ry) as usize).max(1);
    let y1 = ((cy + ry).ceil() as usize).min(size - 2);
    let x0 = ((cx - rx) as usize).max(1);
    let x1 = ((cx + rx).ceil() as usize).min(size - 2);
    for py in y0..=y1 {
        let dy = (py as f32 - cy) / ry;
        for px in x0..=x1 {
            let dx = (px as f32 - cx) / rx;
            let r2 = dx * dx + dy * dy;
            if r2 >= 1.0 {
                continue;
            }
            let falloff = 1.0 - r2;
            let sa = (falloff * falloff * 44.0) as u32;
            if sa == 0 {
                continue;
            }
            let idx = (py * size + px) * 4;
            let dst_a = buf[idx + 3] as u32;
            let rem = 255 - dst_a;
            if rem == 0 {
                continue;
            }
            // Add shadow strictly behind foreground premultiplied pixels
            let add_a = (sa * rem + 127) / 255;
            buf[idx + 3] = (dst_a + add_a).min(255) as u8;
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
        let seq = |c| ClipSeq {
            frames: ClipFrames::Bytes(vec![tiny_png(c); 4]),
        };
        ClipBank {
            fps: 10.0,
            idle: seq([100, 100, 100, 255]),
            actions: vec![seq([200, 150, 150, 255])],
            nap: Some(seq([120, 140, 180, 255])),
            walk: Some(seq([160, 200, 160, 255])),
            pet: Some(seq([220, 180, 120, 255])),
        }
    }

    #[test]
    fn shuffle_bag_roaming_and_pet_crossfade_work() {
        let items = extract_json_string_array(
            r#"{"fps": 10, "idle": "a", "actions": ["yawn", "groom"]}"#,
            "actions",
        );
        assert_eq!(items, vec!["yawn", "groom"]);

        let bank = make_bank();
        let mut player = ClipPlayer::new(42);
        let mut sim = PetSim::new();
        let area = WorkRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let mut x = 900;
        let mut seen_walk = false;
        let mut seen_action = false;
        let mut moved = false;

        for _ in 0..240 {
            x = player.step(&bank, 0.12, true, x, 320, area, &sim);
            if player.kind == ClipKind::Walk {
                seen_walk = true;
            }
            if matches!(player.kind, ClipKind::Action(_) | ClipKind::Nap) {
                seen_action = true;
            }
            if x != 900 {
                moved = true;
            }
        }
        assert!(seen_walk && moved, "expected autonomous walk across desktop");
        assert!(seen_action, "expected autonomous actions/nap without user input");

        // Petting immediately crossfades to Pet clip and returns cleanly
        sim.trigger_pet(1.0);
        sim.step(0.05);
        player.step(&bank, 0.05, true, x, 320, area, &sim);
        assert_eq!(player.kind, ClipKind::Pet);

        sim.state = PetState::Idle;
        sim.pet_blend = 0.0;
        player.step(&bank, 0.22, true, x, 320, area, &sim);
        player.step(&bank, 0.22, true, x, 320, area, &sim);
        assert_eq!(player.kind, ClipKind::Idle);
    }

    #[test]
    fn renders_premultiplied_clip_frame_with_zero_outer_borders() {
        let bank = make_bank();
        let mut player = ClipPlayer::new(7);
        let mut renderer = PetRenderer::new(320);
        let sim = PetSim::new();
        player.render(&bank, &mut renderer, &sim);
        assert!(renderer.alpha_at(160, 160) > 200);
        assert_eq!(renderer.alpha_at(0, 0), 0);
        assert_eq!(renderer.alpha_at(319, 319), 0);
        assert!(renderer
            .buffer
            .chunks_exact(4)
            .all(|px| px[..3].iter().all(|&v| v <= px[3])));
    }

    fn asymmetric_png() -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 4, 4);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            let mut data = Vec::with_capacity(4 * 4 * 4);
            for _y in 0..4 {
                for x in 0..4 {
                    if x < 2 {
                        data.extend_from_slice(&[240, 240, 240, 255]);
                    } else {
                        data.extend_from_slice(&[0, 0, 0, 0]);
                    }
                }
            }
            writer.write_image_data(&data).unwrap();
        }
        out
    }

    #[test]
    fn cross_group_switches_directly_and_same_group_fades_short() {
        let bank = make_bank();
        let mut player = ClipPlayer::new(11);

        // Same-group transition (Idle -> Action) keeps a short 0.10s fade
        player.transition_to(ClipKind::Action(0), &bank);
        assert!(player.fade_from.is_some());
        assert_eq!(player.fade_age, 0.0);

        // Expires cleanly within ~0.10s
        let sim = PetSim::new();
        let area = WorkRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        player.step(&bank, 0.11, true, 500, 320, area, &sim);
        assert!(player.fade_from.is_none());

        // Cross-group transitions (Idle -> Walk, Walk -> Idle, Walk -> Pet) switch directly
        player.transition_to(ClipKind::Idle, &bank);
        player.fade_from = None;
        player.transition_to(ClipKind::Walk, &bank);
        assert!(player.fade_from.is_none());

        player.facing_left = true;
        player.transition_to(ClipKind::Idle, &bank);
        assert!(player.fade_from.is_none());
        assert!(!player.facing_left);

        player.transition_to(ClipKind::Walk, &bank);
        player.transition_to(ClipKind::Pet, &bank);
        assert!(player.fade_from.is_none());

        // Same-group transition (Idle -> Pet) still enables crossfade
        player.transition_to(ClipKind::Idle, &bank);
        player.transition_to(ClipKind::Pet, &bank);
        assert!(player.fade_from.is_some());
    }

    #[test]
    fn fade_out_preserves_previous_facing_direction() {
        let bank = ClipBank {
            fps: 10.0,
            idle: ClipSeq {
                frames: ClipFrames::Bytes(vec![asymmetric_png(); 2]),
            },
            actions: vec![ClipSeq {
                frames: ClipFrames::Bytes(vec![tiny_png([0, 0, 0, 0]); 2]),
            }],
            nap: None,
            walk: None,
            pet: None,
        };
        let mut player = ClipPlayer::new(5);
        player.facing_left = true;
        // Same-group switch resets facing_left to false, but fade_from must remember true.
        player.transition_to(ClipKind::Action(0), &bank);
        assert!(!player.facing_left);
        assert_eq!(player.fade_from.as_ref().map(|(_, left)| *left), Some(true));

        let mut renderer = PetRenderer::new(100);
        let sim = PetSim::new();
        player.render(&bank, &mut renderer, &sim);

        // Source sprite has left half opaque; with facing_left=true it must mirror to the right half.
        assert_eq!(renderer.alpha_at(35, 50), 0);
        assert!(renderer.alpha_at(65, 50) > 200);
    }
}
