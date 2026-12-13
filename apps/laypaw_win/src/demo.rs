//! Reproducible, input-free preview with the same frames and pacing as the native pet.
use crate::{
    asset::PetPack,
    config::WorkRect,
    life::{Life, Mood},
    motion::Motion,
    physics::PetSim,
    renderer::PetRenderer,
};
use std::io::{BufWriter, Write};
use std::path::Path;

const W: usize = 768;
const H: usize = 300;
const SIZE: usize = 224;
const TOP: usize = 34;
const FPS: usize = 30;
const SECONDS: usize = 22;

fn stage() -> Vec<u8> {
    let mut bg = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let i = 4 * (y * W + x);
            let dy = y as f32 / H as f32;
            let dx = x as f32 / W as f32;
            let glow = (-6.0 * ((dx - 0.32).powi(2) + (dy - 0.27).powi(2))).exp();
            let floor = (1.0 + ((dy - 0.782) * 170.).tanh()) * 0.5;
            let col = [
                222. + 16. * glow - 6. * floor,
                238. + 8. * glow - 8. * floor,
                219. + 27. * glow + 11. * floor,
            ];
            for c in 0..3 {
                bg[i + c] = col[c] as u8;
            }
            bg[i + 3] = 255;
        }
    }
    bg
}

fn compose(bg: &mut [u8], sprite: &[u8], x: usize, mood: Mood) {
    let center = x + SIZE / 2;
    let width = if mood == Mood::Walk || mood == Mood::Nap {
        0.36
    } else {
        0.27
    };
    for row in (TOP + SIZE - 22)..(TOP + SIZE + 11) {
        for col in x..(x + SIZE) {
            let dx = (col as f32 - center as f32) / (width * SIZE as f32);
            let dy = (row as f32 - (TOP as f32 + SIZE as f32 * 0.960)) / 5.6;
            let shade = 0.18 * (-1.7 * dx * dx - dy * dy).exp();
            let i = 4 * (row * W + col);
            for c in 0..3 {
                bg[i + c] = (bg[i + c] as f32 * (1. - shade)) as u8;
            }
        }
    }
    for (y, row) in sprite.chunks_exact(SIZE * 4).enumerate() {
        for (i, px) in row.chunks_exact(4).enumerate() {
            let j = 4 * ((y + TOP) * W + i + x);
            for c in 0..3 {
                bg[j + c] = (px[c] as u16 + ((255 - px[3]) as u16 * bg[j + c] as u16 + 127) / 255)
                    .min(255) as u8;
            }
        }
    }
}

pub fn render(pack: &PetPack, path: &Path) -> Result<(), String> {
    let poses = Motion::load()?;
    let mut writer = BufWriter::new(std::fs::File::create(path).map_err(|e| e.to_string())?);
    let mut sim = PetSim::new();
    let mut life = Life::new(21);
    let mut renderer = PetRenderer::new(SIZE as i32);
    let mut x = 34;
    let work = WorkRect {
        left: 0,
        top: 0,
        right: W as i32,
        bottom: H as i32,
    };
    let base = stage();
    let mut scene = base.clone();
    let mut prev = Mood::Sit;
    let mut report = String::from("seconds,x,action,phase\n");
    for f in 0..SECONDS * FPS {
        let dt = 1. / FPS as f32;
        x = life.tick(dt, x, SIZE as i32, work, &mut sim);
        life.gaze(&mut sim, (0., 0.), true);
        sim.step(dt);
        poses.render(&mut renderer, pack, &sim, &life);
        if life.mood != prev {
            println!("{:.2} x={} {:?}", f as f32 * dt, x, life.mood);
            prev = life.mood;
        }
        report.push_str(&format!(
            "{:.3},{},{:?},{:.3}\n",
            f as f32 * dt,
            x,
            life.mood,
            life.phase
        ));
        scene.copy_from_slice(&base);
        compose(&mut scene, &renderer.buffer, x as usize, life.mood);
        writer.write_all(&scene).map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;
    std::fs::write(path.with_extension("csv"), report).map_err(|e| e.to_string())?;
    Ok(())
}
