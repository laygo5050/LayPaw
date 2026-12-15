//! Streaming matted clip bank, crossfade blender, and autonomous roaming state machine.

use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::asset::{extract_json_field, parse_f32, ImageLayer, PetPack};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pose {
    Sit,
    Walk,
    Sleep,
}

#[derive(Clone, Debug)]
pub struct ClipBank {
    pub fps: f32,
    pub idle: ClipSeq,
    pub actions: Vec<ClipSeq>,
    pub nap: Option<ClipSeq>,
    pub walk: Option<ClipSeq>,
    pub pet: Option<ClipSeq>,
    pub stand_up: Option<ClipSeq>,
    pub sit_down: Option<ClipSeq>,
    pub lie_down: Option<ClipSeq>,
    pub sleep: Option<ClipSeq>,
    pub wake: Option<ClipSeq>,
    #[allow(dead_code)]
    pub action_names: Vec<String>,
    pub weights: Vec<(ClipKind, u32)>,
}

impl ClipBank {
    pub fn has_pose_graph(&self) -> bool {
        self.stand_up.is_some()
            || self.sit_down.is_some()
            || self.lie_down.is_some()
            || self.sleep.is_some()
            || self.wake.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Idle,
    Action(usize),
    Nap,
    Walk,
    Pet,
    StandUp,
    SitDown,
    LieDown,
    Sleep,
    Wake,
}

impl ClipKind {
    fn is_walk(self) -> bool {
        matches!(self, Self::Walk)
    }

    pub fn start_pose(self) -> Pose {
        match self {
            Self::Walk | Self::SitDown => Pose::Walk,
            Self::Sleep | Self::Wake => Pose::Sleep,
            Self::Idle | Self::Action(_) | Self::Nap | Self::Pet | Self::StandUp | Self::LieDown => {
                Pose::Sit
            }
        }
    }

    pub fn end_pose(self) -> Pose {
        match self {
            Self::Walk | Self::StandUp => Pose::Walk,
            Self::Sleep | Self::LieDown => Pose::Sleep,
            Self::Idle | Self::Action(_) | Self::Nap | Self::Pet | Self::SitDown | Self::Wake => {
                Pose::Sit
            }
        }
    }
}

pub struct ClipPlayer {
    pub kind: ClipKind,
    pub elapsed: f32,
    pub facing_left: bool,
    idle_loops_remaining: u32,
    sleep_loops_remaining: u32,
    want_wake: bool,
    want_pet: bool,
    was_user_idle: bool,
    seed: u32,
    was_petted: bool,
    last_autonomous: Option<ClipKind>,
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

fn extract_json_object<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let lb = rest.find('{')?;
    let mut depth = 0usize;
    for (idx, ch) in rest[lb..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&rest[lb..lb + idx + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_weights_block(
    block: &str,
    action_names: &[String],
    has_walk: bool,
    has_nap: bool,
    has_sleep: bool,
) -> Vec<(ClipKind, u32)> {
    let mut weights = Vec::new();
    let parse_count = |k: &str| -> u32 {
        extract_json_field(block, k)
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0)
            .min(64)
    };
    let idle_w = parse_count("idle");
    if idle_w > 0 {
        weights.push((ClipKind::Idle, idle_w));
    }
    if has_walk {
        let w = parse_count("walk");
        if w > 0 {
            weights.push((ClipKind::Walk, w));
        }
    }
    if has_nap {
        let w = parse_count("nap");
        if w > 0 {
            weights.push((ClipKind::Nap, w));
        }
    }
    if has_sleep {
        let w = parse_count("sleep");
        if w > 0 {
            weights.push((ClipKind::Sleep, w));
        }
    }
    for (idx, name) in action_names.iter().enumerate() {
        let w = parse_count(name);
        if w > 0 {
            weights.push((ClipKind::Action(idx), w));
        }
    }
    weights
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
        let stand_up = opt_seq("stand_up")?;
        let sit_down = opt_seq("sit_down")?;
        let lie_down = opt_seq("lie_down")?;
        let sleep = opt_seq("sleep")?;
        let wake = opt_seq("wake")?;
        let mut actions = Vec::new();
        let action_names = extract_json_string_array(&raw, "actions");
        for act_name in &action_names {
            actions.push(load_clip_seq(&clips_root, act_name)?);
        }
        let profile_raw = fs::read_to_string(pet_dir.join("profile.json")).ok();
        let weights = profile_raw
            .as_deref()
            .and_then(|p| extract_json_object(p, "weights"))
            .or_else(|| extract_json_object(&raw, "weights"))
            .map(|blk| {
                parse_weights_block(
                    blk,
                    &action_names,
                    walk.is_some(),
                    nap.is_some(),
                    sleep.is_some(),
                )
            })
            .unwrap_or_default();
        Ok(Some(Self {
            fps,
            idle,
            actions,
            nap,
            walk,
            pet,
            stand_up,
            sit_down,
            lie_down,
            sleep,
            wake,
            action_names,
            weights,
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
            sleep_loops_remaining: 0,
            want_wake: false,
            want_pet: false,
            was_user_idle: false,
            seed: seed | 1,
            was_petted: false,
            last_autonomous: None,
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
        self.sleep_loops_remaining = 0;
        self.want_wake = false;
        self.want_pet = false;
        self.was_user_idle = false;
        self.was_petted = false;
        self.last_autonomous = None;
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
        if self.kind.end_pose() != next.start_pose()
            || self.kind.is_walk() != next.is_walk()
            || bank.has_pose_graph()
        {
            // Switch across base poses (or inside a pose-locked graph) without ghosting crossfade.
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
        if !matches!(next, ClipKind::Walk | ClipKind::StandUp) {
            self.trip = None;
        }
        if next != ClipKind::Walk {
            self.facing_left = false;
        }
    }

    fn next_autonomous_behavior(&mut self, bank: &ClipBank) -> ClipKind {
        if self.bag.is_empty() {
            if !bank.weights.is_empty() {
                let has_non_idle = bank
                    .weights
                    .iter()
                    .any(|&(k, w)| k != ClipKind::Idle && w > 0);
                for &(kind, w) in &bank.weights {
                    if has_non_idle && kind == ClipKind::Idle {
                        continue;
                    }
                    for _ in 0..w.min(64) {
                        self.bag.push(kind);
                    }
                }
            } else {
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
            }
            // Fisher-Yates shuffle with deterministic LCG
            let len = self.bag.len();
            for i in (1..len).rev() {
                let j = (lcg_next(&mut self.seed) as usize) % (i + 1);
                self.bag.swap(i, j);
            }
        }
        if let Some(last) = self.last_autonomous {
            if self.bag.last() == Some(&last) {
                if let Some(pos) = self.bag.iter().position(|&k| k != last) {
                    let end = self.bag.len() - 1;
                    self.bag.swap(pos, end);
                }
            }
        }
        let picked = self.bag.pop().unwrap_or(ClipKind::Idle);
        if picked != ClipKind::Idle {
            self.last_autonomous = Some(picked);
        }
        picked
    }

    pub fn on_click(&mut self, bank: &ClipBank) {
        self.want_wake = true;
        self.sleep_loops_remaining = 0;
        self.was_petted = true;
        match self.kind {
            ClipKind::Idle | ClipKind::Action(_) | ClipKind::Nap => {
                if bank.pet.is_some() {
                    self.want_pet = false;
                    self.transition_to(ClipKind::Pet, bank);
                }
            }
            ClipKind::Pet => {
                self.want_pet = false;
            }
            ClipKind::Walk => {
                self.trip = None;
                self.want_pet = bank.pet.is_some();
                if bank.sit_down.is_some() {
                    self.transition_to(ClipKind::SitDown, bank);
                } else if bank.pet.is_some() {
                    self.want_pet = false;
                    self.transition_to(ClipKind::Pet, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
            ClipKind::Sleep => {
                self.want_pet = bank.pet.is_some();
                if bank.wake.is_some() {
                    self.transition_to(ClipKind::Wake, bank);
                } else if bank.pet.is_some() {
                    self.want_pet = false;
                    self.transition_to(ClipKind::Pet, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
            ClipKind::StandUp | ClipKind::SitDown | ClipKind::LieDown | ClipKind::Wake => {
                self.trip = None;
                self.want_pet = bank.pet.is_some();
            }
        }
    }

    pub fn on_double_click(&mut self, bank: &ClipBank, x: i32, size: i32, area: WorkRect) {
        self.want_wake = true;
        self.sleep_loops_remaining = 0;
        self.want_pet = false;
        match self.kind {
            ClipKind::Idle | ClipKind::Action(_) | ClipKind::Nap | ClipKind::Pet => {
                if !bank.actions.is_empty() {
                    let cur_idx = match self.kind {
                        ClipKind::Action(i) => Some(i),
                        _ => match self.last_autonomous {
                            Some(ClipKind::Action(i)) => Some(i),
                            _ => None,
                        },
                    };
                    let next_idx = match cur_idx {
                        Some(i) if bank.actions.len() > 1 => (i + 1) % bank.actions.len(),
                        _ => (lcg_next(&mut self.seed) as usize) % bank.actions.len(),
                    };
                    let next_kind = ClipKind::Action(next_idx);
                    self.last_autonomous = Some(next_kind);
                    self.transition_to(next_kind, bank);
                } else if bank.walk.is_some() {
                    let prefer_left = (lcg_next(&mut self.seed) & 1) == 0;
                    if let Some(mut trip) = Trip::plan(x, size, area, prefer_left, 1.5, 0.24) {
                        let start_left = trip.advance(0.0).left;
                        self.trip = Some(trip);
                        if bank.stand_up.is_some() {
                            self.transition_to(ClipKind::StandUp, bank);
                        } else {
                            self.transition_to(ClipKind::Walk, bank);
                            self.facing_left = start_left;
                        }
                    }
                }
            }
            ClipKind::Walk => {
                self.trip = None;
                if bank.sit_down.is_some() {
                    self.transition_to(ClipKind::SitDown, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
            ClipKind::Sleep => {
                if bank.wake.is_some() {
                    self.transition_to(ClipKind::Wake, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
            ClipKind::StandUp | ClipKind::SitDown | ClipKind::LieDown | ClipKind::Wake => {}
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn step(
        &mut self,
        bank: &ClipBank,
        dt: f32,
        autonomous: bool,
        x: i32,
        size: i32,
        area: WorkRect,
        sim: &PetSim,
    ) -> i32 {
        self.step_with_idle(bank, dt, autonomous, x, size, area, sim, 0, u32::MAX)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step_with_idle(
        &mut self,
        bank: &ClipBank,
        dt: f32,
        autonomous: bool,
        mut x: i32,
        size: i32,
        area: WorkRect,
        sim: &PetSim,
        user_idle_secs: u32,
        idle_sleep_secs: u32,
    ) -> i32 {
        let is_petted = sim.state == PetState::Petted || sim.pet_blend > 0.35;
        let is_idle_like = matches!(sim.state, PetState::Idle | PetState::Letter);
        let user_is_idle = autonomous
            && is_idle_like
            && bank.sleep.is_some()
            && user_idle_secs >= idle_sleep_secs;
        let user_resumed = !user_is_idle && self.was_user_idle;
        self.was_user_idle = user_is_idle;

        if is_petted && !self.was_petted && bank.pet.is_some() && self.kind != ClipKind::Pet {
            self.want_wake = true;
            self.sleep_loops_remaining = 0;
            match self.kind {
                ClipKind::Walk => {
                    self.trip = None;
                    if bank.sit_down.is_some() {
                        self.want_pet = true;
                        self.transition_to(ClipKind::SitDown, bank);
                    } else {
                        self.transition_to(ClipKind::Pet, bank);
                    }
                }
                ClipKind::StandUp | ClipKind::SitDown | ClipKind::LieDown | ClipKind::Wake => {
                    self.trip = None;
                    self.want_pet = true;
                }
                ClipKind::Sleep => {
                    if bank.wake.is_some() {
                        self.want_pet = true;
                        self.transition_to(ClipKind::Wake, bank);
                    } else {
                        self.transition_to(ClipKind::Pet, bank);
                    }
                }
                ClipKind::Idle | ClipKind::Action(_) | ClipKind::Nap | ClipKind::Pet => {
                    self.transition_to(ClipKind::Pet, bank);
                }
            }
        }
        self.was_petted = is_petted;

        if user_resumed {
            self.want_wake = true;
            self.sleep_loops_remaining = 0;
            if self.kind == ClipKind::Sleep {
                if bank.wake.is_some() {
                    self.transition_to(ClipKind::Wake, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
        }

        if sim.state == PetState::Dragging || sim.state == PetState::Sleep {
            self.trip = None;
            if sim.state == PetState::Dragging && matches!(self.kind, ClipKind::Sleep | ClipKind::LieDown) {
                self.want_wake = true;
                self.sleep_loops_remaining = 0;
                if self.kind == ClipKind::Sleep {
                    if bank.wake.is_some() {
                        self.transition_to(ClipKind::Wake, bank);
                    } else {
                        self.transition_to(ClipKind::Idle, bank);
                    }
                }
            }
            if self.kind == ClipKind::Walk {
                if bank.sit_down.is_some() {
                    self.transition_to(ClipKind::SitDown, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            } else if sim.state == PetState::Sleep && self.kind == ClipKind::Idle {
                if let Some(sleep_target) = if bank.lie_down.is_some() {
                    Some(ClipKind::LieDown)
                } else if bank.sleep.is_some() {
                    Some(ClipKind::Sleep)
                } else {
                    None
                } {
                    self.sleep_loops_remaining = 0;
                    self.transition_to(sleep_target, bank);
                }
            }
        } else if user_is_idle && !is_petted && !self.want_pet {
            match self.kind {
                ClipKind::Walk => {
                    self.trip = None;
                    if bank.sit_down.is_some() {
                        self.transition_to(ClipKind::SitDown, bank);
                    } else {
                        self.transition_to(ClipKind::Idle, bank);
                    }
                }
                ClipKind::Idle => {
                    if bank.lie_down.is_some() {
                        self.transition_to(ClipKind::LieDown, bank);
                    } else if bank.sleep.is_some() {
                        self.transition_to(ClipKind::Sleep, bank);
                    }
                }
                _ => {}
            }
        } else if self.kind == ClipKind::Sleep && self.sleep_loops_remaining == 0 && !user_is_idle {
            if bank.wake.is_some() {
                self.transition_to(ClipKind::Wake, bank);
            } else {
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
            if !autonomous || !is_idle_like || user_is_idle {
                self.trip = None;
                if bank.sit_down.is_some() {
                    self.transition_to(ClipKind::SitDown, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            } else if let Some(mut trip) = self.trip.take() {
                let stride = trip.advance(step_dt);
                x = stride.x;
                self.facing_left = stride.left;
                if stride.done {
                    if bank.sit_down.is_some() {
                        self.transition_to(ClipKind::SitDown, bank);
                    } else {
                        self.transition_to(ClipKind::Idle, bank);
                    }
                    return x;
                }
                self.trip = Some(trip);
            } else if bank.sit_down.is_some() {
                self.transition_to(ClipKind::SitDown, bank);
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
                if self.want_pet && bank.pet.is_some() {
                    self.want_pet = false;
                    self.transition_to(ClipKind::Pet, bank);
                } else if user_is_idle {
                    if bank.lie_down.is_some() {
                        self.transition_to(ClipKind::LieDown, bank);
                    } else if bank.sleep.is_some() {
                        self.transition_to(ClipKind::Sleep, bank);
                    }
                } else if autonomous && is_idle_like {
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
                                if bank.stand_up.is_some() {
                                    self.transition_to(ClipKind::StandUp, bank);
                                } else {
                                    self.transition_to(ClipKind::Walk, bank);
                                    self.facing_left = start_left;
                                }
                            } else if !bank.actions.is_empty() {
                                let idx =
                                    (lcg_next(&mut self.seed) as usize) % bank.actions.len();
                                self.transition_to(ClipKind::Action(idx), bank);
                            }
                        } else if pick == ClipKind::Sleep {
                            self.sleep_loops_remaining = 1 + (lcg_next(&mut self.seed) % 2);
                            if bank.lie_down.is_some() {
                                self.transition_to(ClipKind::LieDown, bank);
                            } else if bank.sleep.is_some() {
                                self.transition_to(ClipKind::Sleep, bank);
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
            ClipKind::StandUp => {
                if autonomous
                    && is_idle_like
                    && !user_is_idle
                    && !self.want_pet
                    && !is_petted
                {
                    if let Some(trip) = self.trip.as_mut() {
                        let start_left = trip.advance(0.0).left;
                        self.transition_to(ClipKind::Walk, bank);
                        self.facing_left = start_left;
                        return x;
                    }
                }
                self.trip = None;
                if bank.sit_down.is_some() {
                    self.transition_to(ClipKind::SitDown, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
            ClipKind::SitDown => {
                if self.want_pet && bank.pet.is_some() {
                    self.want_pet = false;
                    self.transition_to(ClipKind::Pet, bank);
                } else if user_is_idle {
                    if bank.lie_down.is_some() {
                        self.transition_to(ClipKind::LieDown, bank);
                    } else if bank.sleep.is_some() {
                        self.transition_to(ClipKind::Sleep, bank);
                    } else {
                        self.transition_to(ClipKind::Idle, bank);
                    }
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
            ClipKind::LieDown => {
                if self.want_wake
                    || self.want_pet
                    || is_petted
                    || (!user_is_idle && self.sleep_loops_remaining == 0 && sim.state != PetState::Sleep)
                {
                    self.want_wake = false;
                    if bank.wake.is_some() {
                        self.transition_to(ClipKind::Wake, bank);
                    } else {
                        self.transition_to(ClipKind::Idle, bank);
                    }
                } else {
                    self.transition_to(ClipKind::Sleep, bank);
                }
            }
            ClipKind::Sleep => {
                if user_is_idle || sim.state == PetState::Sleep {
                    self.elapsed %= dur;
                } else if self.sleep_loops_remaining > 1 {
                    self.sleep_loops_remaining -= 1;
                    self.elapsed %= dur;
                } else {
                    self.sleep_loops_remaining = 0;
                    if bank.wake.is_some() {
                        self.transition_to(ClipKind::Wake, bank);
                    } else {
                        self.transition_to(ClipKind::Idle, bank);
                    }
                }
            }
            ClipKind::Wake => {
                self.want_wake = false;
                if (self.want_pet || is_petted) && bank.pet.is_some() {
                    self.want_pet = false;
                    self.transition_to(ClipKind::Pet, bank);
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
            }
            ClipKind::Walk => {
                self.elapsed %= dur;
            }
            ClipKind::Action(_) | ClipKind::Nap => {
                if self.want_pet && bank.pet.is_some() {
                    self.want_pet = false;
                    self.transition_to(ClipKind::Pet, bank);
                } else if user_is_idle {
                    if bank.lie_down.is_some() {
                        self.transition_to(ClipKind::LieDown, bank);
                    } else if bank.sleep.is_some() {
                        self.transition_to(ClipKind::Sleep, bank);
                    } else {
                        self.transition_to(ClipKind::Idle, bank);
                    }
                } else {
                    self.transition_to(ClipKind::Idle, bank);
                }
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
            ClipKind::StandUp => bank.stand_up.as_ref().unwrap_or(&bank.idle),
            ClipKind::SitDown => bank.sit_down.as_ref().unwrap_or(&bank.idle),
            ClipKind::LieDown => bank.lie_down.as_ref().unwrap_or(&bank.idle),
            ClipKind::Sleep => bank.sleep.as_ref().unwrap_or(&bank.idle),
            ClipKind::Wake => bank.wake.as_ref().unwrap_or(&bank.idle),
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
        let stretch = (1.0 + sim.squash * 0.70).clamp(0.84, 1.16);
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

/// Renders a 120s 24fps 768x320 BGRA autonomous activity sequence (walk, sleep, wake, pet) + CSV trace.
pub fn export_clip_demo(pack: &PetPack, out_path: &Path) -> Result<(), String> {
    let bank = pack
        .clips
        .as_ref()
        .ok_or_else(|| format!("Pet '{}' has no clips.json", pack.pet_id))?;
    const W: usize = 768;
    const H: usize = 320;
    const SIZE: usize = 256;
    const TOP: usize = (H - SIZE) / 2;
    const FPS: usize = 24;
    const SECONDS: usize = 120;

    let mut base = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let i = 4 * (y * W + x);
            // #1e2128 dark desktop wallpaper with subtle floor band below ground line
            let floor = if y > TOP + SIZE - 18 { 6 } else { 0 };
            base[i] = 40 + floor;
            base[i + 1] = 33 + floor;
            base[i + 2] = 30 + floor;
            base[i + 3] = 255;
        }
    }

    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut writer = BufWriter::new(fs::File::create(out_path).map_err(|e| e.to_string())?);
    let mut sim = PetSim::new();
    let mut player = ClipPlayer::new(2026);
    let mut renderer = PetRenderer::new(SIZE as i32);
    let mut x: i32 = (W as i32 - SIZE as i32) / 2;
    let work = WorkRect {
        left: 0,
        top: 0,
        right: W as i32,
        bottom: H as i32,
    };
    let mut scene = base.clone();
    let mut prev_kind = player.kind;
    let mut pet_triggered = false;
    let mut report = String::from("seconds,x,clip,facing_left\n");

    for f in 0..(SECONDS * FPS) {
        let dt = 1.0 / FPS as f32;
        let t = f as f32 * dt;
        let user_idle_secs = if (70.0..98.0).contains(&t) { 185 } else { 0 };
        if t >= 109.0 && !pet_triggered {
            sim.trigger_pet(4.0);
            pet_triggered = true;
        }
        sim.step(dt);
        x = player.step_with_idle(
            bank,
            dt,
            true,
            x,
            SIZE as i32,
            work,
            &sim,
            user_idle_secs,
            180,
        );
        player.render(bank, &mut renderer, &sim);
        if player.kind != prev_kind {
            println!("{t:.2}s x={x} {:?} -> {:?} left={}", prev_kind, player.kind, player.facing_left);
            prev_kind = player.kind;
        }
        report.push_str(&format!("{t:.3},{x},{:?},{}\n", player.kind, player.facing_left));

        scene.copy_from_slice(&base);
        let px_x = x.clamp(0, (W - SIZE) as i32) as usize;
        for (ry, row) in renderer.buffer.chunks_exact(SIZE * 4).enumerate() {
            for (rx, px) in row.chunks_exact(4).enumerate() {
                let j = 4 * ((ry + TOP) * W + px_x + rx);
                for c in 0..3 {
                    scene[j + c] =
                        (px[c] as u16 + ((255 - px[3]) as u16 * scene[j + c] as u16 + 127) / 255)
                            .min(255) as u8;
                }
            }
        }
        writer.write_all(&scene).map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;
    fs::write(out_path.with_extension("csv"), report).map_err(|e| e.to_string())?;
    Ok(())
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
            stand_up: None,
            sit_down: None,
            lie_down: None,
            sleep: None,
            wake: None,
            action_names: vec!["act0".to_string()],
            weights: Vec::new(),
        }
    }

    fn make_pose_bank() -> ClipBank {
        let seq = |c| ClipSeq {
            frames: ClipFrames::Bytes(vec![tiny_png(c); 4]),
        };
        ClipBank {
            fps: 10.0,
            idle: seq([100, 100, 100, 255]),
            actions: vec![seq([200, 150, 150, 255]), seq([210, 180, 140, 255])],
            nap: None,
            walk: Some(seq([160, 200, 160, 255])),
            pet: Some(seq([220, 180, 120, 255])),
            stand_up: Some(seq([130, 170, 190, 255])),
            sit_down: Some(seq([140, 160, 190, 255])),
            lie_down: Some(seq([90, 110, 150, 255])),
            sleep: Some(seq([70, 90, 140, 255])),
            wake: Some(seq([110, 150, 180, 255])),
            action_names: vec!["blink".to_string(), "yawn".to_string()],
            weights: vec![(ClipKind::Action(0), 1), (ClipKind::Action(1), 6)],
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
            stand_up: None,
            sit_down: None,
            lie_down: None,
            sleep: None,
            wake: None,
            action_names: vec!["act0".to_string()],
            weights: Vec::new(),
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

    #[test]
    fn pose_chain_sit_stand_walk_sit_and_no_crossfade() {
        let mut bank = make_pose_bank();
        bank.weights = vec![(ClipKind::Walk, 4)];
        let mut player = ClipPlayer::new(7);
        let sim = PetSim::new();
        let area = WorkRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let mut x = 600;
        let mut history = Vec::new();
        for _ in 0..160 {
            x = player.step_with_idle(&bank, 0.1, true, x, 256, area, &sim, 0, 180);
            assert!(player.fade_from.is_none(), "pose-graph bank must never ghost crossfade");
            if history.last() != Some(&player.kind) {
                if let Some(&prev) = history.last() {
                    assert_eq!(prev.end_pose(), player.kind.start_pose());
                }
                history.push(player.kind);
            }
        }
        assert!(history.windows(4).any(|w| {
            w == [
                ClipKind::Idle,
                ClipKind::StandUp,
                ClipKind::Walk,
                ClipKind::SitDown,
            ]
        }));
    }

    #[test]
    fn user_idle_sleep_and_input_wake_chain() {
        let bank = make_pose_bank();
        let mut player = ClipPlayer::new(9);
        let sim = PetSim::new();
        let area = WorkRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let mut x = 500;
        // User idle >= 180s triggers LieDown -> Sleep
        for _ in 0..12 {
            x = player.step_with_idle(&bank, 0.1, true, x, 256, area, &sim, 185, 180);
        }
        assert_eq!(player.kind, ClipKind::Sleep);

        // User input (idle = 0s) triggers Wake -> Idle
        x = player.step_with_idle(&bank, 0.1, true, x, 256, area, &sim, 0, 180);
        assert_eq!(player.kind, ClipKind::Wake);
        for _ in 0..5 {
            x = player.step_with_idle(&bank, 0.1, true, x, 256, area, &sim, 0, 180);
        }
        assert_eq!(player.kind, ClipKind::Idle);
    }

    #[test]
    fn weighted_personality_profile_favors_high_weight_action() {
        let json = r#"{
            "fps": 24,
            "idle": "idle",
            "actions": ["blink", "yawn"],
            "weights": {"idle": 1, "blink": 1, "yawn": 5}
        }"#;
        let obj = extract_json_object(json, "weights").unwrap();
        let weights = parse_weights_block(
            obj,
            &["blink".to_string(), "yawn".to_string()],
            false,
            false,
            false,
        );
        assert_eq!(
            weights,
            vec![
                (ClipKind::Idle, 1),
                (ClipKind::Action(0), 1),
                (ClipKind::Action(1), 5)
            ]
        );
        let mut bank = make_pose_bank();
        bank.weights = weights;
        let mut player = ClipPlayer::new(19);
        let mut yawn_cnt = 0;
        let mut blink_cnt = 0;
        for _ in 0..14 {
            match player.next_autonomous_behavior(&bank) {
                ClipKind::Action(1) => yawn_cnt += 1,
                ClipKind::Action(0) => blink_cnt += 1,
                _ => {}
            }
        }
        assert!(yawn_cnt > blink_cnt);
    }

    #[test]
    fn autonomous_bag_skips_idle_and_avoids_consecutive_repeats() {
        let mut bank = make_pose_bank();
        bank.weights = vec![
            (ClipKind::Idle, 5),
            (ClipKind::Action(0), 2),
            (ClipKind::Action(1), 2),
            (ClipKind::Walk, 2),
        ];
        let mut player = ClipPlayer::new(13);
        let mut prev: Option<ClipKind> = None;
        for _ in 0..24 {
            let pick = player.next_autonomous_behavior(&bank);
            assert_ne!(pick, ClipKind::Idle);
            if let Some(p) = prev {
                assert_ne!(pick, p, "same autonomous clip repeated twice in a row");
            }
            prev = Some(pick);
        }
    }

    #[test]
    fn click_immediately_triggers_pet_and_double_click_cycles_actions() {
        let bank = make_pose_bank();
        let mut player = ClipPlayer::new(21);
        let area = WorkRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };

        // Single click while idle immediately plays Pet clip
        player.on_click(&bank);
        assert_eq!(player.kind, ClipKind::Pet);

        // Single click while sleeping wakes up and queues Pet
        player.kind = ClipKind::Sleep;
        player.on_click(&bank);
        assert_eq!(player.kind, ClipKind::Wake);
        assert!(player.want_pet);

        // Double click cycles through actions cleanly without repeating
        player.kind = ClipKind::Idle;
        player.on_double_click(&bank, 500, 384, area);
        let first_action = player.kind;
        assert!(matches!(first_action, ClipKind::Action(_)));
        player.on_double_click(&bank, 500, 384, area);
        assert!(matches!(player.kind, ClipKind::Action(_)));
        assert_ne!(player.kind, first_action);
    }
}
