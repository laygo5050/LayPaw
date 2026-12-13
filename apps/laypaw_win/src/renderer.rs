//! Real-time 2.5D inverse-warp layered renderer outputting premultiplied BGRA pixels.

use crate::asset::{ImageLayer, PetPack};
use crate::physics::{Particle, PetSim};

const GRID_N: usize = 33; // 32x32 deformation cells

pub struct PetRenderer {
    out_size: i32,
    pub buffer: Vec<u8>,
    grid_x: Vec<f32>,
    grid_y: Vec<f32>,
}

impl PetRenderer {
    pub fn new(out_size: i32) -> Self {
        let len = (out_size.max(1) as usize) * (out_size.max(1) as usize) * 4;
        Self {
            out_size: out_size.max(1),
            buffer: vec![0u8; len],
            grid_x: vec![0.0; GRID_N * GRID_N],
            grid_y: vec![0.0; GRID_N * GRID_N],
        }
    }

    pub fn resize(&mut self, out_size: i32) {
        let s = out_size.max(1);
        if s != self.out_size {
            self.out_size = s;
            self.buffer.resize((s as usize) * (s as usize) * 4, 0);
        }
    }

    /// O(1) alpha lookup at window pixel coordinates for per-pixel WM_NCHITTEST click-through.
    pub fn alpha_at(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x >= self.out_size || y >= self.out_size {
            return 0;
        }
        let idx = ((y as usize) * (self.out_size as usize) + (x as usize)) * 4 + 3;
        self.buffer.get(idx).copied().unwrap_or(0)
    }

    /// Render the live animated 2.5D cat + particles into `self.buffer` (premultiplied BGRA).
    pub fn render(&mut self, pack: &PetPack, sim: &PetSim) {
        let out_s = self.out_size as usize;
        let tex_s = pack.idle.width as f32;
        let max_idx = pack.idle.width as i32 - 1;

        // 1. Compute animation parameters
        let breath_speed = if sim.pet_blend > 0.2 { 3.2 } else { 2.0 };
        let breath = (sim.time * breath_speed).sin();
        let head_bob = ((sim.time * breath_speed) - 0.55).sin();

        let scale_y = 1.0 + 0.015 * breath + sim.squash;
        let scale_x = 1.0 - 0.008 * breath - sim.squash * 0.55;

        let head_tilt =
            (sim.gaze_x * 0.055) + (sim.time * 1.1).sin() * 0.014 + sim.drag_angle * 0.35;
        let head_dx = sim.gaze_x * 0.009 * tex_s;
        let head_dy = (sim.gaze_y * 0.007 + head_bob * 0.0045) * tex_s;

        let tail_speed = if sim.pet_blend > 0.2 { 6.0 } else { 2.3 };
        let tail_amp = if sim.pet_blend > 0.2 { 0.026 } else { 0.014 };
        let tail_dir = if pack.rig.tail_side_int == 0 {
            0.0
        } else if pack.rig.tail_side_int > 0 {
            -1.0
        } else {
            1.0
        };
        let tail_wave = (sim.time * tail_speed).sin() * tail_amp * tex_s * tail_dir;
        let tail_lift =
            (sim.time * tail_speed * 2.0).cos() * (tail_amp * 0.32) * tex_s * tail_dir.abs();

        let ear_wiggle =
            (sim.ear_twitch * std::f32::consts::PI * 3.0).sin() * sim.ear_twitch * 0.012 * tex_s;

        let gx_shift = sim.gaze_x * pack.rig.max_gaze_shift * tex_s;
        let gy_shift = sim.gaze_y * (pack.rig.max_gaze_shift * 0.85) * tex_s;
        let use_gaze_split = (gx_shift.abs() + gy_shift.abs()) > 0.15;

        let blink = sim.blink_amount.clamp(0.0, 1.0);
        let pet_w = sim.pet_blend.clamp(0.0, 1.0);
        let letter_w = sim.letter_blend.clamp(0.0, 1.0);

        let ground_y = pack.rig.paws_ground_y * tex_s;
        let center_x = 0.50 * tex_s;
        let hp_x = pack.rig.head_pivot_x * tex_s;
        let hp_y = pack.rig.head_pivot_y * tex_s;
        let (sin_h, cos_h) = (-head_tilt).sin_cos();
        let (sin_d, cos_d) = (-sim.drag_angle).sin_cos();

        // 2. Evaluate 33x33 inverse deformation grid (output normalized [0..1] -> source texture [0..tex_s])
        for gy in 0..GRID_N {
            let v = (gy as f32) / ((GRID_N - 1) as f32);
            // Align the old sitting pose (feet at 92.4%) with the side walk.
            let dst_y = (v - 0.037) * tex_s;
            for gx in 0..GRID_N {
                let u = (gx as f32) / ((GRID_N - 1) as f32);
                let dst_x = u * tex_s;

                // Sample mask weights at approximate canonical location
                let mx = (dst_x as i32).clamp(0, max_idx) as usize;
                let my = (dst_y as i32).clamp(0, max_idx) as usize;
                let m_off = (my * (pack.masks.width as usize) + mx) * 4;
                let hw = (pack.masks.data[m_off + 2] as f32) / 255.0; // R = head_weight
                let tw = (pack.masks.data[m_off + 3] as f32) / 255.0; // A = tail_weight

                // Inverse drag pendulum around top-center
                let dx_d = dst_x - center_x;
                let dy_d = dst_y - 0.35 * tex_s;
                let rx_d = center_x + dx_d * cos_d - dy_d * sin_d;
                let ry_d = 0.35 * tex_s + dx_d * sin_d + dy_d * cos_d;

                // Inverse global breath & squash around paws ground anchor
                let sx = center_x + (rx_d - center_x) / scale_x;
                let sy = ground_y + (ry_d - ground_y) / scale_y;

                // Inverse head tilt & bob weighted by head_weight
                let dx_h = sx - hp_x - head_dx * hw;
                let dy_h = sy - hp_y - head_dy * hw;
                let rot_hx = hp_x + dx_h * cos_h - dy_h * sin_h;
                let rot_hy = hp_y + dx_h * sin_h + dy_h * cos_h;
                let mut src_x = sx + (rot_hx - sx) * hw;
                let mut src_y = sy + (rot_hy - sy) * hw;

                // Subtle ear micro-twitch on upper ears
                if v < 0.25 && hw > 0.5 {
                    let ear_f = ((0.25 - v) / 0.25) * hw;
                    src_x += ear_wiggle * ear_f * if u < 0.5 { -1.0 } else { 1.0 };
                    src_y += ear_wiggle.abs() * 0.4 * ear_f;
                }

                // Inverse tail S-wave weighted by tail_weight
                if tw > 0.01 {
                    src_x -= tail_wave * tw;
                    src_y -= tail_lift * tw;
                }

                let idx = gy * GRID_N + gx;
                self.grid_x[idx] = src_x;
                self.grid_y[idx] = src_y;
            }
        }

        // 3. Rasterize output buffer using bilinear interpolation over grid + bilinear texture sampling
        let idle_buf = &pack.idle.data;
        let sclera_buf = &pack.idle_sclera.data;
        let iris_buf = &pack.eye_iris.data;
        let pet_buf = &pack.pet.data;
        let letter_buf = &pack.letter.data;
        let mask_buf = &pack.masks.data;
        let tw_i = pack.idle.width as i32;
        let eye_l_top = (pack.rig.eye_l_y - 0.068) * tex_s;
        let eye_l_bot = (pack.rig.eye_l_y + 0.068) * tex_s;
        let eye_r_top = (pack.rig.eye_r_y - 0.068) * tex_s;
        let eye_r_bot = (pack.rig.eye_r_y + 0.068) * tex_s;
        let eye_mid_x = 0.5 * (pack.rig.eye_l_x + pack.rig.eye_r_x) * tex_s;

        let inv_out = ((GRID_N - 1) as f32) / (out_s as f32);

        for oy in 0..out_s {
            let gy_f = (oy as f32 + 0.5) * inv_out;
            let gy0 = (gy_f.floor() as usize).min(GRID_N - 2);
            let fy = gy_f - (gy0 as f32);
            let row0 = gy0 * GRID_N;
            let row1 = (gy0 + 1) * GRID_N;

            for ox in 0..out_s {
                let gx_f = (ox as f32 + 0.5) * inv_out;
                let gx0 = (gx_f.floor() as usize).min(GRID_N - 2);
                let fx = gx_f - (gx0 as f32);

                let i00 = row0 + gx0;
                let i10 = row0 + gx0 + 1;
                let i01 = row1 + gx0;
                let i11 = row1 + gx0 + 1;

                let sx = (1.0 - fy) * ((1.0 - fx) * self.grid_x[i00] + fx * self.grid_x[i10])
                    + fy * ((1.0 - fx) * self.grid_x[i01] + fx * self.grid_x[i11]);
                let sy = (1.0 - fy) * ((1.0 - fx) * self.grid_y[i00] + fx * self.grid_y[i10])
                    + fy * ((1.0 - fx) * self.grid_y[i01] + fx * self.grid_y[i11]);

                let out_idx = (oy * out_s + ox) * 4;
                if sx < 0.0 || sy < 0.0 || sx >= (tex_s - 1.0) || sy >= (tex_s - 1.0) {
                    self.buffer[out_idx] = 0;
                    self.buffer[out_idx + 1] = 0;
                    self.buffer[out_idx + 2] = 0;
                    self.buffer[out_idx + 3] = 0;
                    continue;
                }

                // Sample base idle (or sclera + shifted iris inside eye socket)
                let [mut b, mut g, mut r, mut a] = if use_gaze_split {
                    let mx = (sx + 0.5) as i32;
                    let my = (sy + 0.5) as i32;
                    let m_idx = ((my.clamp(0, max_idx) * tw_i + mx.clamp(0, max_idx)) * 4) as usize;
                    let sock_w = (mask_buf[m_idx + 1] as f32) / 255.0; // G = socket_mask
                    if sock_w > 0.02 {
                        let base_s = sample_bilinear(sclera_buf, tw_i, sx, sy);
                        let iris_c =
                            sample_bilinear_clamped(iris_buf, tw_i, sx - gx_shift, sy - gy_shift);
                        // Composite premultiplied iris over sclera inside socket
                        let ia = (iris_c[3] / 255.0) * sock_w;
                        let inv_ia = 1.0 - ia;
                        let comp = [
                            iris_c[0] * sock_w + base_s[0] * inv_ia,
                            iris_c[1] * sock_w + base_s[1] * inv_ia,
                            iris_c[2] * sock_w + base_s[2] * inv_ia,
                            base_s[3],
                        ];
                        let idle_c = sample_bilinear(idle_buf, tw_i, sx, sy);
                        [
                            idle_c[0] * (1.0 - sock_w) + comp[0] * sock_w,
                            idle_c[1] * (1.0 - sock_w) + comp[1] * sock_w,
                            idle_c[2] * (1.0 - sock_w) + comp[2] * sock_w,
                            idle_c[3],
                        ]
                    } else {
                        sample_bilinear(idle_buf, tw_i, sx, sy)
                    }
                } else {
                    sample_bilinear(idle_buf, tw_i, sx, sy)
                };

                // Apply letter pose crossfade if active
                if letter_w > 0.005 {
                    let let_c = sample_bilinear(letter_buf, tw_i, sx, sy);
                    let inv = 1.0 - letter_w;
                    b = b * inv + let_c[0] * letter_w;
                    g = g * inv + let_c[1] * letter_w;
                    r = r * inv + let_c[2] * letter_w;
                    a = a * inv + let_c[3] * letter_w;
                }

                // Apply full happy pet pose crossfade OR localized blink curtain
                if pet_w > 0.005 {
                    let pet_c = sample_bilinear(pet_buf, tw_i, sx, sy);
                    let inv = 1.0 - pet_w;
                    b = b * inv + pet_c[0] * pet_w;
                    g = g * inv + pet_c[1] * pet_w;
                    r = r * inv + pet_c[2] * pet_w;
                    a = a * inv + pet_c[3] * pet_w;
                } else if blink > 0.01 {
                    let mx = (sx + 0.5) as i32;
                    let my = (sy + 0.5) as i32;
                    let m_idx = ((my.clamp(0, max_idx) * tw_i + mx.clamp(0, max_idx)) * 4) as usize;
                    let bm = (mask_buf[m_idx] as f32) / 255.0; // B = blink_mask
                    if bm > 0.01 {
                        let (e_top, e_bot) = if sx < eye_mid_x {
                            (eye_l_top, eye_l_bot)
                        } else {
                            (eye_r_top, eye_r_bot)
                        };
                        let lid_y = e_top + (e_bot - e_top) * blink;
                        let curtain = smoothstep(lid_y + 12.0, lid_y - 12.0, sy);
                        let t = (bm * curtain * blink.min(1.0)).clamp(0.0, 1.0);
                        if t > 0.01 {
                            let pet_c = sample_bilinear(pet_buf, tw_i, sx, sy);
                            let inv = 1.0 - t;
                            b = b * inv + pet_c[0] * t;
                            g = g * inv + pet_c[1] * t;
                            r = r * inv + pet_c[2] * t;
                            a = a * inv + pet_c[3] * t;
                        }
                    }
                }

                self.buffer[out_idx] = b.clamp(0.0, 255.0) as u8;
                self.buffer[out_idx + 1] = g.clamp(0.0, 255.0) as u8;
                self.buffer[out_idx + 2] = r.clamp(0.0, 255.0) as u8;
                self.buffer[out_idx + 3] = a.clamp(0.0, 255.0) as u8;
            }
        }

        // 4. Composite anti-aliased floating particles (hearts / sleep Z)
        for p in &sim.particles {
            draw_particle(&mut self.buffer, out_s, p);
        }
    }

    pub fn to_image_layer(&self) -> ImageLayer {
        ImageLayer {
            width: self.out_size as u32,
            height: self.out_size as u32,
            data: self.buffer.clone(),
        }
    }
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sample_bilinear(buf: &[u8], w: i32, x: f32, y: f32) -> [f32; 4] {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - (x0 as f32);
    let fy = y - (y0 as f32);
    let max_i = w - 1;
    let x1 = (x0 + 1).min(max_i);
    let y1 = (y0 + 1).min(max_i);

    let i00 = ((y0 * w + x0) * 4) as usize;
    let i10 = ((y0 * w + x1) * 4) as usize;
    let i01 = ((y1 * w + x0) * 4) as usize;
    let i11 = ((y1 * w + x1) * 4) as usize;

    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;

    [
        buf[i00] as f32 * w00
            + buf[i10] as f32 * w10
            + buf[i01] as f32 * w01
            + buf[i11] as f32 * w11,
        buf[i00 + 1] as f32 * w00
            + buf[i10 + 1] as f32 * w10
            + buf[i01 + 1] as f32 * w01
            + buf[i11 + 1] as f32 * w11,
        buf[i00 + 2] as f32 * w00
            + buf[i10 + 2] as f32 * w10
            + buf[i01 + 2] as f32 * w01
            + buf[i11 + 2] as f32 * w11,
        buf[i00 + 3] as f32 * w00
            + buf[i10 + 3] as f32 * w10
            + buf[i01 + 3] as f32 * w01
            + buf[i11 + 3] as f32 * w11,
    ]
}

#[inline]
fn sample_bilinear_clamped(buf: &[u8], w: i32, x: f32, y: f32) -> [f32; 4] {
    let cx = x.clamp(0.0, (w - 2) as f32);
    let cy = y.clamp(0.0, (w - 2) as f32);
    sample_bilinear(buf, w, cx, cy)
}

pub(crate) fn draw_particle(buf: &mut [u8], size: usize, p: &Particle) {
    let t = (p.age / p.life).clamp(0.0, 1.0);
    let fade = if t < 0.15 {
        t / 0.15
    } else {
        1.0 - ((t - 0.15) / 0.85).powi(2)
    };
    if fade <= 0.01 {
        return;
    }

    let cx = p.x * (size as f32);
    let cy = p.y * (size as f32);
    let rad = (p.size * (size as f32)).max(4.0);
    let size_i = size as i32;
    let x0_i = (cx - rad * 1.4).floor() as i32;
    let x1_i = (cx + rad * 1.4).ceil() as i32;
    let y0_i = (cy - rad * 1.4).floor() as i32;
    let y1_i = (cy + rad * 1.4).ceil() as i32;
    if x1_i < 0 || y1_i < 0 || x0_i >= size_i || y0_i >= size_i {
        return;
    }
    let x0 = x0_i.max(0) as usize;
    let x1 = x1_i.min(size_i - 1) as usize;
    let y0 = y0_i.max(0) as usize;
    let y1 = y1_i.min(size_i - 1) as usize;
    if x1 < x0 || y1 < y0 {
        return;
    }

    // Warm coral-pink heart, soft lavender-cream 'Z', or golden 4-point sparkle
    let (pr, pg, pb) = if p.kind == 0 {
        (246.0, 108.0, 128.0)
    } else if p.kind == 2 {
        (252.0, 206.0, 74.0)
    } else {
        (215.0, 178.0, 132.0)
    };

    for py in y0..=y1 {
        for px in x0..=x1 {
            let nx = (px as f32 - cx) / rad;
            let ny = -(py as f32 - cy) / rad; // +y up for heart equation
            let cov = if p.kind == 0 {
                // Crisp symmetric heart SDF with plump lobes and clean bottom tip
                let ax = nx.abs();
                let y_off = ny + 0.18 - 0.52 * ax.sqrt();
                let dist = (ax * ax + y_off * y_off).sqrt();
                smoothstep(0.62, 0.48, dist)
            } else if p.kind == 2 {
                // Crisp 4-point sparkle star SDF
                let ax = nx.abs();
                let ay = ny.abs();
                let star = (ax.powf(0.55) + ay.powf(0.55)).powf(1.0 / 0.55);
                smoothstep(0.76, 0.56, star)
            } else {
                // Crisp soft 'Z' bars in [-0.65..0.65]^2
                let d_top = (ny - 0.55).abs().max((nx).abs() - 0.55);
                let d_bot = (ny + 0.55).abs().max((nx).abs() - 0.55);
                let d_diag = (ny - nx).abs() * 0.707;
                let in_box = nx.abs() < 0.62 && ny.abs() < 0.66;
                let d = if in_box {
                    d_top.min(d_bot).min(d_diag)
                } else {
                    1.0
                };
                smoothstep(0.22, 0.08, d)
            };

            let alpha = (cov * fade * 0.92).clamp(0.0, 1.0);
            if alpha > 0.01 {
                let idx = (py * size + px) * 4;
                let inv = 1.0 - alpha;
                buf[idx] = (pb * alpha + buf[idx] as f32 * inv).clamp(0.0, 255.0) as u8;
                buf[idx + 1] = (pg * alpha + buf[idx + 1] as f32 * inv).clamp(0.0, 255.0) as u8;
                buf[idx + 2] = (pr * alpha + buf[idx + 2] as f32 * inv).clamp(0.0, 255.0) as u8;
                buf[idx + 3] = (255.0 * alpha + buf[idx + 3] as f32 * inv).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::PetPack;

    #[test]
    fn renders_opaque_center_and_transparent_corners() {
        let pack = PetPack::bundled().unwrap();
        let mut renderer = PetRenderer::new(192);
        let mut sim = PetSim::new();
        sim.trigger_pet(1.0);
        sim.step(0.05);
        renderer.render(&pack, &sim);

        assert_eq!(renderer.alpha_at(0, 0), 0);
        assert_eq!(renderer.alpha_at(191, 191), 0);
        assert!(
            renderer.alpha_at(96, 96) > 200,
            "cat body center should be opaque"
        );
        assert_eq!(renderer.alpha_at(-5, 50), 0);
    }

    #[test]
    fn offscreen_particles_do_not_hang_or_panic() {
        let pack = PetPack::bundled().unwrap();
        let mut renderer = PetRenderer::new(192);
        let mut sim = PetSim::new();
        sim.particles.push(Particle {
            x: -0.5,
            y: -0.5,
            vx: 0.0,
            vy: -0.2,
            age: 0.2,
            life: 1.0,
            size: 0.05,
            kind: 0,
        });
        sim.particles.push(Particle {
            x: 1.5,
            y: 1.5,
            vx: 0.0,
            vy: -0.2,
            age: 0.2,
            life: 1.0,
            size: 0.05,
            kind: 1,
        });
        renderer.render(&pack, &sim);
        assert_eq!(renderer.alpha_at(0, 0), 0);
    }
}
