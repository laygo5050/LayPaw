//! Native, pre-multiplied sprite animation. One decoded copy shared across both directions.
//! The eight original walk exposures are selected by ground distance, not by timer count.
use crate::asset::{ImageLayer, PetPack};
use crate::life::{Life, Mood};
use crate::physics::{PetSim, PetState};
use crate::renderer::{draw_particle, PetRenderer};
use std::io::Cursor;

pub struct Motion {
    steps: [ImageLayer; 8],
    look: ImageLayer,
    stretch: ImageLayer,
    curled: ImageLayer,
    lift: ImageLayer,
    play: ImageLayer,
}

pub(crate) fn decode_png_rgba(src: &[u8]) -> Result<ImageLayer, String> {
    let mut read = png::Decoder::new(Cursor::new(src))
        .read_info()
        .map_err(|e| e.to_string())?;
    let mut data = vec![0; read.output_buffer_size().ok_or("PNG size")?];
    let info = read.next_frame(&mut data).map_err(|e| e.to_string())?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err("expected RGBA".into());
    }
    for px in data.chunks_exact_mut(4) {
        let alpha = px[3] as u16;
        if alpha <= 6 {
            px.fill(0);
            continue;
        }
        px.swap(0, 2);
        for c in &mut px[..3] {
            *c = ((*c as u16 * alpha + 127) / 255) as u8;
        }
    }
    Ok(ImageLayer {
        width: info.width,
        height: info.height,
        data,
    })
}

impl Motion {
    pub fn load() -> Result<Self, String> {
        macro_rules! img {
            ($name:literal) => {
                decode_png_rgba(include_bytes!(concat!("../pack/a", $name, ".png")))?
            };
        }
        Ok(Self {
            steps: [
                img!("0"),
                img!("1"),
                img!("2"),
                img!("3"),
                img!("4"),
                img!("5"),
                img!("6"),
                img!("7"),
            ],
            look: img!("_look"),
            stretch: img!("_yawn"),
            curled: img!("_sleep"),
            lift: img!("_lift"),
            play: img!("_kick"),
        })
    }

    pub fn render(&self, renderer: &mut PetRenderer, pack: &PetPack, sim: &PetSim, life: &Life) {
        if pack.pet_id != "juzi" {
            return renderer.render(pack, sim);
        }
        let t = sim.time;
        let age = life.age;
        let s = (renderer.buffer.len() as f64 / 4.).sqrt() as usize;
        let (sprite, left, width, ground, angle, stretch, shift) = match sim.state {
            PetState::Dragging => (
                &self.lift,
                false,
                0.596,
                0.957,
                sim.drag_angle,
                1.0 + 0.016 * (t * 5.).sin(),
                0.0,
            ),
            PetState::Sleep => (
                &self.curled,
                false,
                0.93,
                0.968,
                0.,
                1.0 + 0.022 * (t * 1.82).sin(),
                0.0,
            ),
            PetState::Idle => match life.mood {
                Mood::Walk => {
                    let k = ((life.phase * 8.0) as usize + 2) % 8;
                    // Correct tiny differences in camera framing using the shoulder as a landmark.
                    let dx = [0., -0.002, 0.001, 0.0, 0.002, 0.001, -0.002, 0.0][k];
                    (&self.steps[k], life.left, 0.945, 0.971, 0., 1., dx)
                }
                Mood::Nap => (
                    &self.curled,
                    life.left,
                    0.93,
                    0.968,
                    0.,
                    1.0 + 0.024 * (age * 1.95).sin(),
                    0.0,
                ),
                Mood::Watch => (
                    &self.look,
                    life.left,
                    0.855,
                    0.972,
                    (age * 2.45).sin() * 0.023,
                    1.0 + 0.009 * (age * 3.1).sin(),
                    0.0,
                ),
                Mood::Stretch => (
                    &self.stretch,
                    life.left,
                    0.93,
                    0.969,
                    0.,
                    0.968 + 0.061 * (age * 2.0).sin(),
                    0.0,
                ),
                Mood::Play => (
                    &self.play,
                    life.left,
                    0.668,
                    0.934 + 0.023 * (age * 10.).cos(),
                    0.051 * (age * 7.5).sin(),
                    1.,
                    0.0,
                ),
                _ => return renderer.render(pack, sim),
            },
            _ => return renderer.render(pack, sim),
        };
        blit_sprite_bgra(
            &mut renderer.buffer,
            s,
            sprite,
            left,
            width,
            ground,
            angle,
            stretch,
            shift,
        );
        if sim.state == PetState::Sleep {
            for p in &sim.particles {
                draw_particle(&mut renderer.buffer, s, p);
            }
        }
    }
}

pub(crate) fn blit_sprite_bgra(
    buf: &mut [u8],
    s: usize,
    sprite: &ImageLayer,
    left: bool,
    width: f32,
    ground: f32,
    angle: f32,
    stretch: f32,
    shift: f32,
) {
    let (sn, cs) = angle.sin_cos();
    let scale = width * s as f32 / sprite.width as f32;
    let anchor_x = s as f32 * (0.5 + if left { -shift } else { shift });
    let anchor_y = ground * s as f32 - 0.5 * (sprite.height as f32) * scale * stretch;
    let w = sprite.width as usize;
    let h = sprite.height as usize;
    let ix = if left { -1. / scale } else { 1. / scale };
    let iy = 1. / (scale * stretch);
    let sample = &sprite.data;
    for (y, row) in buf.chunks_exact_mut(s * 4).enumerate() {
        let dy = y as f32 + 0.5 - anchor_y;
        for (x, p) in row.chunks_exact_mut(4).enumerate() {
            let dx = x as f32 + 0.5 - anchor_x;
            let u = (dx * cs + dy * sn) * ix + 0.5 * (w - 1) as f32;
            let v = (dy * cs - dx * sn) * iy + 0.5 * (h - 1) as f32;
            if u < 0. || v < 0. || u >= (w - 1) as f32 || v >= (h - 1) as f32 {
                p.fill(0);
                continue;
            }
            let a = (v as usize * w + u as usize) * 4;
            let b = a + 4 * w;
            let fx = (u.fract() * 256.) as u32;
            let fy = (v.fract() * 256.) as u32;
            for j in 0..4 {
                let top = sample[a + j] as u32 * (256 - fx) + sample[a + 4 + j] as u32 * fx;
                let bottom = sample[b + j] as u32 * (256 - fx) + sample[b + 4 + j] as u32 * fx;
                p[j] = ((top * (256 - fy) + bottom * fy + 32768) >> 16) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_swap_a_custom_pet_into_juzi() {
        let mut pet = PetPack::bundled().unwrap();
        pet.pet_id = "test_pet".into();
        let sim = PetSim::new();
        let mut action = Life::new(1);
        action.mood = Mood::Walk;
        let motion = Motion::load().unwrap();
        let mut normal = PetRenderer::new(192);
        let mut custom = PetRenderer::new(192);
        normal.render(&pet, &sim);
        motion.render(&mut custom, &pet, &sim, &action);
        assert!(normal.buffer == custom.buffer);
    }

    #[test]
    fn eight_frames_mirror_and_fit_all_supported_sizes() {
        let mut life = Life::new(7);
        let sim = PetSim::new();
        let pack = PetPack::bundled().unwrap();
        let poses = Motion::load().unwrap();
        life.mood = Mood::Walk;
        for size in [192, 256, 320] {
            let mut renderer = PetRenderer::new(size);
            let mut seen = std::collections::HashSet::new();
            for i in 0..8 {
                life.phase = i as f32 / 8.;
                life.left = false;
                poses.render(&mut renderer, &pack, &sim, &life);
                let r = renderer.buffer.clone();
                assert!(seen.insert(r.clone()));
                assert!(renderer.alpha_at(size / 2, size / 2) > 180);
                assert!(r
                    .chunks_exact(4)
                    .all(|px| px[..3].iter().all(|&v| v <= px[3])));
                life.left = true;
                poses.render(&mut renderer, &pack, &sim, &life);
                for y in 0..size {
                    for x in 0..size {
                        let a = r[((y * size + x) * 4 + 3) as usize];
                        assert!(a.abs_diff(renderer.alpha_at(size - 1 - x, y)) < 3);
                        if x == 0 || x == size - 1 || y == 0 || y == size - 1 {
                            assert_eq!(a, 0)
                        }
                    }
                }
            }
        }
    }
}
