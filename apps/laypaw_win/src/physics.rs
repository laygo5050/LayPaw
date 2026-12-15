//! Spring-damper living animation & interaction state machine for LayPaw.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PetState {
    Idle,
    Petted,
    Dragging,
    Letter,
    Sleep,
    Paused,
}

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub x: f32, // normalized [0..1] in pet canvas
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub age: f32,
    pub life: f32,
    pub size: f32,
    pub kind: u8, // 0 = heart, 1 = sleep 'Z'
}

#[derive(Clone, Debug)]
pub struct PetSim {
    pub state: PetState,
    pub time: f32,
    pub idle_timer: f32,
    pub pet_timer: f32,

    // Cursor gaze tracking (normalized [-1, 1])
    pub gaze_target_x: f32,
    pub gaze_target_y: f32,
    pub gaze_x: f32,
    pub gaze_y: f32,

    // Blinking
    pub blink_timer: f32,
    pub blink_progress: f32,
    pub blink_amount: f32,
    pub double_blink_queued: bool,

    // Ear twitch
    pub ear_timer: f32,
    pub ear_twitch: f32,

    // Crossfades
    pub pet_blend: f32,
    pub letter_blend: f32,

    // Spring-damper squash/stretch & drag pendulum
    pub squash: f32,
    pub squash_vel: f32,
    pub drag_angle: f32,
    pub drag_vel: f32,

    // Stroke detection for mouse petting
    pub stroke_energy: f32,
    pub last_hover_x: f32,
    pub last_hover_y: f32,
    pub has_last_hover: bool,

    pub particles: Vec<Particle>,
    pub particle_cooldown: f32,
    rng: u32,
}

impl Default for PetSim {
    fn default() -> Self {
        Self::new()
    }
}

impl PetSim {
    pub fn new() -> Self {
        Self {
            state: PetState::Idle,
            time: 0.0,
            idle_timer: 0.0,
            pet_timer: 0.0,
            gaze_target_x: 0.0,
            gaze_target_y: 0.0,
            gaze_x: 0.0,
            gaze_y: 0.0,
            blink_timer: 2.8,
            blink_progress: 0.0,
            blink_amount: 0.0,
            double_blink_queued: false,
            ear_timer: 4.5,
            ear_twitch: 0.0,
            pet_blend: 0.0,
            letter_blend: 0.0,
            squash: 0.0,
            squash_vel: 0.0,
            drag_angle: 0.0,
            drag_vel: 0.0,
            stroke_energy: 0.0,
            last_hover_x: 0.0,
            last_hover_y: 0.0,
            has_last_hover: false,
            particles: Vec::with_capacity(16),
            particle_cooldown: 0.0,
            rng: 0x5EED_CAFE,
        }
    }

    fn next_rand01(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32) / (u32::MAX as f32)
    }

    pub fn set_cursor_delta(&mut self, dx_norm: f32, dy_norm: f32) {
        if self.state == PetState::Sleep || self.state == PetState::Paused {
            self.gaze_target_x = 0.0;
            self.gaze_target_y = 0.15;
            return;
        }
        let gx = (dx_norm * 0.48).tanh();
        let gy = (dy_norm * 0.45).tanh();
        self.gaze_target_x = gx.clamp(-1.0, 1.0);
        self.gaze_target_y = gy.clamp(-1.0, 1.0);
    }

    pub fn on_hover_move(&mut self, local_x_norm: f32, local_y_norm: f32) {
        if self.state == PetState::Paused || self.state == PetState::Dragging {
            return;
        }
        if self.has_last_hover {
            let dx = (local_x_norm - self.last_hover_x).abs();
            let dy = (local_y_norm - self.last_hover_y).abs();
            if local_y_norm < 0.65 && dx + dy > 0.008 {
                self.stroke_energy = (self.stroke_energy + (dx + dy) * 2.4).min(2.0);
                if self.stroke_energy > 0.72 {
                    self.trigger_pet(1.6);
                    self.stroke_energy = 0.25;
                }
            }
        }
        self.last_hover_x = local_x_norm;
        self.last_hover_y = local_y_norm;
        self.has_last_hover = true;
    }

    pub fn clear_hover(&mut self) {
        self.has_last_hover = false;
        self.stroke_energy = 0.0;
    }

    pub fn trigger_pet(&mut self, duration_sec: f32) {
        if self.state == PetState::Paused {
            return;
        }
        if self.state == PetState::Sleep {
            self.state = PetState::Idle;
        }
        if self.state != PetState::Dragging {
            self.state = PetState::Petted;
        }
        self.pet_timer = self.pet_timer.max(duration_sec);
        self.idle_timer = 0.0;
        self.squash_vel -= 0.75;
        if self.particle_cooldown <= 0.0 {
            self.spawn_heart();
            self.particle_cooldown = 0.28;
        }
    }

    pub fn trigger_click_reaction(&mut self, duration_sec: f32) {
        if self.state == PetState::Paused {
            return;
        }
        if matches!(self.state, PetState::Sleep | PetState::Letter) {
            self.state = PetState::Idle;
        }
        if self.state != PetState::Dragging {
            self.state = PetState::Petted;
        }
        self.pet_timer = self.pet_timer.max(duration_sec);
        self.idle_timer = 0.0;
        self.squash = self.squash.min(-0.06);
        self.squash_vel = self.squash_vel.min(-1.55);
        for _ in 0..3 {
            self.spawn_heart();
        }
        self.particle_cooldown = 0.30;
    }

    pub fn toggle_letter(&mut self) {
        if self.state == PetState::Paused {
            return;
        }
        self.idle_timer = 0.0;
        self.squash_vel -= 0.85;
        if self.state == PetState::Letter {
            self.state = PetState::Idle;
        } else {
            self.state = PetState::Letter;
            self.pet_timer = 0.0;
        }
    }

    pub fn toggle_sleep(&mut self) {
        if self.state == PetState::Paused {
            return;
        }
        if self.state == PetState::Sleep {
            self.state = PetState::Idle;
            self.idle_timer = 0.0;
            self.squash_vel -= 0.6;
        } else {
            self.state = PetState::Sleep;
            self.pet_timer = 0.0;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if paused {
            self.state = PetState::Paused;
        } else if self.state == PetState::Paused {
            self.state = PetState::Idle;
            self.idle_timer = 0.0;
        }
    }

    pub fn begin_drag(&mut self) {
        if self.state == PetState::Paused {
            return;
        }
        self.state = PetState::Dragging;
        self.idle_timer = 0.0;
        self.squash = 0.05;
        self.squash_vel = 0.55;
    }

    pub fn on_drag_delta(&mut self, dx_px: i32) {
        let impulse = (dx_px as f32) * 0.0085;
        self.drag_vel = (self.drag_vel + impulse).clamp(-0.65, 0.65);
    }

    pub fn end_drag(&mut self) {
        if self.state == PetState::Dragging {
            self.state = PetState::Idle;
            self.squash_vel = -1.25;
            self.idle_timer = 0.0;
        }
    }

    fn spawn_heart(&mut self) {
        if self.particles.len() >= 12 {
            return;
        }
        let jitter = self.next_rand01() - 0.5;
        let ry = self.next_rand01();
        let rvy = self.next_rand01();
        let rsz = self.next_rand01();
        self.particles.push(Particle {
            x: 0.54 + jitter * 0.28,
            y: 0.22 + ry * 0.08,
            vx: jitter * 0.07,
            vy: -0.20 - rvy * 0.07,
            age: 0.0,
            life: 1.25,
            size: 0.052 + rsz * 0.016,
            kind: 0,
        });
    }

    fn spawn_sleep_z(&mut self) {
        if self.particles.len() >= 6 {
            return;
        }
        let jitter = self.next_rand01() - 0.5;
        self.particles.push(Particle {
            x: 0.72 + jitter * 0.08,
            y: 0.22,
            vx: 0.045 + jitter * 0.02,
            vy: -0.11,
            age: 0.0,
            life: 1.9,
            size: 0.055,
            kind: 1,
        });
    }

    pub fn step(&mut self, dt_raw: f32) {
        let dt = dt_raw.clamp(0.0, 0.05);
        if self.state == PetState::Paused {
            return;
        }

        self.time += dt;
        self.stroke_energy = (self.stroke_energy - dt * 0.9).max(0.0);
        self.particle_cooldown = (self.particle_cooldown - dt).max(0.0);

        if self.state == PetState::Idle {
            self.idle_timer += dt;
            if self.idle_timer > 180.0 {
                self.state = PetState::Sleep;
            }
        }

        if self.state == PetState::Petted {
            self.pet_timer -= dt;
            if self.particle_cooldown <= 0.0 && self.pet_timer > 0.3 {
                self.spawn_heart();
                self.particle_cooldown = 0.42;
            }
            if self.pet_timer <= 0.0 {
                self.pet_timer = 0.0;
                self.state = PetState::Idle;
            }
        }

        if self.state == PetState::Sleep && self.particle_cooldown <= 0.0 {
            self.spawn_sleep_z();
            self.particle_cooldown = 1.15;
        }

        let gaze_rate = (dt * 11.0).min(1.0);
        self.gaze_x += (self.gaze_target_x - self.gaze_x) * gaze_rate;
        self.gaze_y += (self.gaze_target_y - self.gaze_y) * gaze_rate;

        if self.state == PetState::Sleep {
            self.blink_amount += (0.94 - self.blink_amount) * (dt * 6.0).min(1.0);
        } else if self.state == PetState::Petted {
            self.blink_amount += (0.0 - self.blink_amount) * (dt * 10.0).min(1.0);
        } else if self.blink_progress > 0.0 {
            self.blink_progress += dt / 0.17;
            if self.blink_progress >= 1.0 {
                self.blink_progress = 0.0;
                self.blink_amount = 0.0;
                if self.double_blink_queued {
                    self.double_blink_queued = false;
                    self.blink_timer = 0.11;
                } else {
                    self.blink_timer = 2.6 + self.next_rand01() * 3.4;
                }
            } else {
                let p = self.blink_progress;
                self.blink_amount = if p < 0.36 {
                    p / 0.36
                } else if p < 0.52 {
                    1.0
                } else {
                    1.0 - (p - 0.52) / 0.48
                };
            }
        } else {
            self.blink_amount = 0.0;
            self.blink_timer -= dt;
            if self.blink_timer <= 0.0 {
                self.blink_progress = 0.001;
                self.double_blink_queued = self.next_rand01() < 0.22;
            }
        }

        self.ear_timer -= dt;
        if self.ear_timer <= 0.0 {
            self.ear_twitch = 1.0;
            self.ear_timer = 4.2 + self.next_rand01() * 6.0;
        } else {
            self.ear_twitch = (self.ear_twitch - dt * 6.5).max(0.0);
        }

        let target_pet = if self.state == PetState::Petted { 1.0 } else { 0.0 };
        let target_letter = if self.state == PetState::Letter { 1.0 } else { 0.0 };
        self.pet_blend += (target_pet - self.pet_blend) * (dt * 12.0).min(1.0);
        self.letter_blend += (target_letter - self.letter_blend) * (dt * 10.0).min(1.0);

        let k_squash = 180.0;
        let d_squash = 14.0;
        let target_squash = if self.state == PetState::Dragging { 0.04 } else { 0.0 };
        let acc = -k_squash * (self.squash - target_squash) - d_squash * self.squash_vel;
        self.squash_vel += acc * dt;
        self.squash = (self.squash + self.squash_vel * dt).clamp(-0.22, 0.22);

        let k_drag = 95.0;
        let d_drag = 9.5;
        let acc_d = -k_drag * self.drag_angle - d_drag * self.drag_vel;
        self.drag_vel += acc_d * dt;
        self.drag_angle = (self.drag_angle + self.drag_vel * dt).clamp(-0.26, 0.26);

        let mut i = 0;
        while i < self.particles.len() {
            let p = &mut self.particles[i];
            p.age += dt;
            if p.age >= p.life {
                self.particles.swap_remove(i);
                continue;
            }
            p.x += p.vx * dt + (p.age * 4.5).sin() * 0.015 * dt;
            p.y += p.vy * dt;
            i += 1;
        }
    }

    pub fn recommended_fps(&self, session_locked: bool) -> u32 {
        if session_locked || self.state == PetState::Paused {
            return 0;
        }
        if self.state == PetState::Dragging
            || self.state == PetState::Petted
            || self.blink_progress > 0.0
            || !self.particles.is_empty()
            || self.squash.abs() > 0.005
            || self.drag_angle.abs() > 0.005
        {
            60
        } else if self.state == PetState::Sleep {
            12
        } else {
            30
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blink_completes_cleanly_and_returns_to_zero() {
        let mut sim = PetSim::new();
        sim.blink_timer = 0.01;
        for _ in 0..30 {
            sim.step(0.016);
        }
        assert_eq!(sim.blink_progress, 0.0);
        assert_eq!(sim.blink_amount, 0.0);
    }

    #[test]
    fn gaze_and_squash_remain_bounded() {
        let mut sim = PetSim::new();
        sim.set_cursor_delta(100.0, -100.0);
        sim.begin_drag();
        sim.on_drag_delta(500);
        for _ in 0..40 {
            sim.step(0.016);
        }
        assert!(sim.gaze_x.abs() <= 1.0 && sim.gaze_y.abs() <= 1.0);
        assert!(sim.squash.abs() <= 0.22);
        assert!(sim.drag_angle.abs() <= 0.26);
        sim.end_drag();
        assert_eq!(sim.state, PetState::Idle);
    }

    #[test]
    fn pet_stroke_triggers_petted_and_particles() {
        let mut sim = PetSim::new();
        sim.trigger_pet(1.5);
        assert_eq!(sim.state, PetState::Petted);
        assert!(!sim.particles.is_empty());
        for _ in 0..140 {
            sim.step(0.02);
        }
        assert_eq!(sim.state, PetState::Idle);
    }

    #[test]
    fn click_reaction_always_bounces_and_spawns_hearts_even_when_already_petted() {
        let mut sim = PetSim::new();
        sim.trigger_pet(1.0);
        assert!(sim.particle_cooldown > 0.0);
        let initial_hearts = sim.particles.len();

        sim.trigger_click_reaction(3.2);
        assert_eq!(sim.state, PetState::Petted);
        assert!(sim.pet_timer >= 3.2);
        assert!(sim.squash <= -0.06);
        assert!(sim.squash_vel <= -1.55);
        assert_eq!(sim.particles.len(), initial_hearts + 3);
    }
}
