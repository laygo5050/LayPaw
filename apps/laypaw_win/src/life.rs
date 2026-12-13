//! Autonomous life scheduler for Juzi: walks, looks around, stretches, plays, naps, and wakes up.

use crate::config::WorkRect;
use crate::physics::{PetSim, PetState};
use crate::travel::{Stride, Trip};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Sit,
    Walk,
    Watch,
    Stretch,
    Play,
    Nap,
}

#[derive(Clone, Debug)]
pub struct Life {
    pub mood: Mood,
    pub left: bool,
    pub phase: f32,
    pub age: f32,
    duration: f32,
    idle_since_mouse: f32,
    trip: Option<Trip>,
    gaze_tx: f32,
    gaze_ty: f32,
    rng: u64,
    force_next_walk: bool,
}

impl Life {
    pub fn new(seed: u32) -> Self {
        Self {
            mood: Mood::Sit,
            left: false,
            phase: 0.0,
            age: 0.0,
            duration: 1.1,
            idle_since_mouse: 0.0,
            trip: None,
            gaze_tx: 0.0,
            gaze_ty: 0.0,
            rng: (seed as u64).max(1) ^ 0x9E37_79B9_7F4A_7C15,
            force_next_walk: false,
        }
    }

    pub fn force_walk_soon(&mut self) {
        self.mood = Mood::Sit;
        self.age = 0.0;
        self.duration = 0.25;
        self.force_next_walk = true;
    }

    fn rand01(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        let v = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as u32;
        (v as f32) / ((1u32 << 24) as f32)
    }

    pub fn active(&self) -> bool {
        self.mood != Mood::Sit
    }

    pub fn note_mouse(&mut self) {
        self.idle_since_mouse = 0.0;
    }

    pub fn interrupt(&mut self) {
        self.mood = Mood::Sit;
        self.trip = None;
        self.age = 0.0;
        self.duration = 2.6;
        self.phase = 0.0;
    }

    fn schedule_next(&mut self, x: i32, size: i32, area: WorkRect, sim: &mut PetSim) {
        if self.mood == Mood::Nap {
            // Wake from nap with a cozy stretch!
            self.mood = Mood::Stretch;
            self.age = 0.0;
            self.duration = 2.6;
            self.trip = None;
            return;
        }
        if self.mood != Mood::Sit {
            // Settle back into Sit briefly between active moves
            self.mood = Mood::Sit;
            self.age = 0.0;
            self.duration = 1.6 + self.rand01() * 2.2;
            self.trip = None;
            return;
        }

        let r = if self.force_next_walk {
            self.force_next_walk = false;
            0.0
        } else {
            self.rand01()
        };
        if r < 0.38 {
            let prefer_left = self.rand01() < 0.55;
            let bodies = 1.0 + self.rand01() * 1.35;
            let speed = 0.52 + self.rand01() * 0.18;
            if let Some(trip) = Trip::plan(x, size, area, prefer_left, bodies, speed) {
                self.mood = Mood::Walk;
                self.age = 0.0;
                self.duration = 12.0;
                self.trip = Some(trip);
                return;
            }
        }
        if r < 0.58 {
            self.mood = Mood::Watch;
            self.age = 0.0;
            self.duration = 2.8 + self.rand01() * 2.0;
            self.left = self.rand01() < 0.5;
            self.gaze_tx = if self.left { -0.7 } else { 0.7 };
            self.gaze_ty = -0.2 + self.rand01() * 0.3;
        } else if r < 0.74 {
            self.mood = Mood::Stretch;
            self.age = 0.0;
            self.duration = 2.5;
            self.left = self.rand01() < 0.5;
        } else if r < 0.88 {
            self.mood = Mood::Play;
            self.age = 0.0;
            self.duration = 2.2;
            self.left = self.rand01() < 0.5;
        } else if self.idle_since_mouse > 12.0 || self.rand01() < 0.5 {
            self.mood = Mood::Nap;
            self.age = 0.0;
            self.duration = 6.0 + self.rand01() * 8.0;
            sim.particles.clear();
        } else {
            self.mood = Mood::Watch;
            self.age = 0.0;
            self.duration = 2.5;
        }
    }

    pub fn tick(&mut self, dt_raw: f32, mut x: i32, size: i32, area: WorkRect, sim: &mut PetSim) -> i32 {
        let dt = if dt_raw.is_finite() && dt_raw > 0.0 {
            dt_raw.min(0.125)
        } else {
            0.0
        };
        self.age += dt;
        self.idle_since_mouse += dt;

        if let Some(trip) = self.trip.as_mut() {
            let Stride { x: nx, phase, left, done } = trip.advance(dt);
            x = nx;
            self.phase = phase;
            self.left = left;
            if done {
                self.trip = None;
                self.mood = Mood::Sit;
                self.age = 0.0;
                self.duration = 1.6 + self.rand01() * 2.0;
            }
            return x;
        }

        if self.mood == Mood::Watch && self.age > self.duration * 0.5 {
            self.gaze_tx = if self.left { 0.65 } else { -0.65 };
            self.gaze_ty = -0.15;
        }

        if self.age >= self.duration {
            self.schedule_next(x, size, area, sim);
        }
        x
    }

    pub fn gaze(&mut self, sim: &mut PetSim, cursor_gaze: (f32, f32), autonomous_active: bool) {
        if sim.state == PetState::Sleep || self.mood == Mood::Nap {
            sim.set_cursor_delta(0.0, 0.15);
            return;
        }
        if !autonomous_active || self.idle_since_mouse < 2.2 {
            sim.set_cursor_delta(cursor_gaze.0, cursor_gaze.1);
        } else if self.mood == Mood::Watch {
            sim.set_cursor_delta(self.gaze_tx, self.gaze_ty);
        } else {
            let drift_x = (self.age * 0.85).sin() * 0.35;
            let drift_y = (self.age * 0.55).cos() * 0.18;
            sim.set_cursor_delta(drift_x, drift_y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixteen_seeds_200s_autonomous_wake_and_bounds() {
        let area = WorkRect { left: -1920, top: 0, right: 0, bottom: 1080 };
        for seed in 1..=16u32 {
            let mut life = Life::new(seed);
            let mut sim = PetSim::new();
            let mut x = -960;
            let mut walked = false;
            let mut napped = false;
            let mut woke_from_nap = false;
            let mut prev_mood = life.mood;

            for _ in 0..6000 {
                x = life.tick(1.0 / 30.0, x, 256, area, &mut sim);
                life.gaze(&mut sim, (0.0, 0.0), true);
                sim.step(1.0 / 30.0);
                assert!(x >= area.left && x <= area.right - 256 + 10);
                if life.mood == Mood::Walk {
                    walked = true;
                }
                if life.mood == Mood::Nap {
                    napped = true;
                }
                if prev_mood == Mood::Nap && life.mood != Mood::Nap {
                    woke_from_nap = true;
                }
                prev_mood = life.mood;
            }
            assert!(walked, "seed {seed} never walked");
            if napped {
                assert!(woke_from_nap, "seed {seed} napped without waking");
            }
        }
    }

    #[test]
    fn interrupt_and_weird_dt_stay_safe() {
        let area = WorkRect { left: 0, top: 0, right: 1920, bottom: 1080 };
        let mut life = Life::new(42);
        let mut sim = PetSim::new();
        let x = life.tick(f32::NAN, 500, 256, area, &mut sim);
        assert_eq!(x, 500);
        let x = life.tick(-5.0, x, 256, area, &mut sim);
        assert_eq!(x, 500);
        life.interrupt();
        assert_eq!(life.mood, Mood::Sit);
        assert!(!life.active());
    }
}
