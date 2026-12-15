//! LayPaw native Windows 2.5D desktop pet entry point.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod asset;
mod clips;
mod config;
mod demo;
mod life;
mod motion;
mod physics;
mod renderer;
mod travel;
mod win32;

use std::path::PathBuf;
use std::time::Instant;

use asset::{list_pet_entries, resolve_assets_root, PetPack};
use config::{default_config_path, AppConfig};
use physics::PetSim;
use renderer::PetRenderer;

fn run_export_preview(pack: &PetPack, out_dir: &PathBuf) -> Result<(), String> {
    let mut renderer = PetRenderer::new(384);

    let mut render_pose = |name: &str, sim: &PetSim| -> Result<(), String> {
        renderer.render(pack, sim);
        renderer
            .to_image_layer()
            .write_lpimg(&out_dir.join(format!("{name}.lpimg")))
    };

    let mut s_idle = PetSim::new();
    s_idle.time = 0.4;
    render_pose("01_idle_neutral", &s_idle)?;

    let mut s_right = PetSim::new();
    s_right.gaze_x = 1.0;
    s_right.gaze_y = 0.05;
    s_right.time = 1.2;
    render_pose("02_look_right", &s_right)?;

    let mut s_left_up = PetSim::new();
    s_left_up.gaze_x = -0.95;
    s_left_up.gaze_y = -0.85;
    s_left_up.time = 2.1;
    render_pose("03_look_left_up", &s_left_up)?;

    let mut s_blink_mid = PetSim::new();
    s_blink_mid.blink_amount = 0.58;
    s_blink_mid.time = 2.6;
    render_pose("04_blink_mid", &s_blink_mid)?;

    let mut s_blink_closed = PetSim::new();
    s_blink_closed.blink_amount = 1.0;
    s_blink_closed.time = 2.7;
    render_pose("05_blink_closed", &s_blink_closed)?;

    let mut s_pet = PetSim::new();
    s_pet.trigger_pet(2.0);
    for _ in 0..15 {
        s_pet.step(0.03);
    }
    render_pose("06_pet_hearts", &s_pet)?;

    let mut s_drag = PetSim::new();
    s_drag.begin_drag();
    s_drag.drag_angle = 0.16;
    s_drag.squash = 0.05;
    s_drag.gaze_x = -0.4;
    s_drag.gaze_y = 0.6;
    render_pose("07_drag_tilt", &s_drag)?;

    let mut s_letter = PetSim::new();
    s_letter.toggle_letter();
    for _ in 0..20 {
        s_letter.step(0.03);
    }
    render_pose("08_letter_pose", &s_letter)?;

    // 48-frame animated loop (256x256)
    let mut anim_renderer = PetRenderer::new(256);
    let mut anim_sim = PetSim::new();
    anim_sim.blink_timer = 0.6;
    for f in 0..48 {
        let t = (f as f32) / 48.0;
        if f < 16 {
            anim_sim.set_cursor_delta(1.8 * (t * 6.0).sin(), -0.6);
        } else if f == 24 {
            anim_sim.trigger_pet(0.95);
        } else if f >= 25 && f < 40 {
            anim_sim.set_cursor_delta(-1.2, -0.3);
        } else {
            anim_sim.set_cursor_delta(0.0, 0.0);
        }
        anim_sim.step(0.045);
        anim_renderer.render(pack, &anim_sim);
        anim_renderer
            .to_image_layer()
            .write_lpimg(&out_dir.join(format!("seq_{f:02}.lpimg")))?;
    }

    println!(
        "EXPORT_PREVIEW_OK pet={} dir={}",
        pack.pet_id,
        out_dir.display()
    );
    Ok(())
}

fn run_benchmark(pack: &PetPack, seconds: f32) -> Result<(), String> {
    let mut renderer = PetRenderer::new(192);
    let mut sim = PetSim::new();
    sim.set_cursor_delta(0.8, -0.3);
    let start = Instant::now();
    let mut frames: u64 = 0;

    while start.elapsed().as_secs_f32() < seconds {
        sim.step(0.033);
        renderer.render(pack, &sim);
        frames += 1;
        if frames == 45 {
            sim.trigger_pet(1.2);
        }
    }
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    let avg_ms = elapsed_ms / (frames.max(1) as f64);
    let (ws_mb, priv_mb) = win32::query_process_memory_mb();
    println!(
        "BENCHMARK_OK pet={} size=192x192 frames={} elapsed_ms={:.1} avg_frame_ms={:.3} working_set_mb={:.2} private_mb={:.2}",
        pack.pet_id, frames, elapsed_ms, avg_ms, ws_mb, priv_mb
    );
    Ok(())
}

fn parse_flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let is_cli = has_flag(&args, "--timer-test")
        || has_flag(&args, "--export-life")
        || has_flag(&args, "--export-clip-demo")
        || has_flag(&args, "--export-preview")
        || has_flag(&args, "--benchmark")
        || has_flag(&args, "--idle-perf-test")
        || has_flag(&args, "--smoke-test");
    if is_cli {
        win32::attach_parent_console();
    }

    let assets_root = resolve_assets_root().unwrap_or_else(|_| {
        std::env::current_exe()
            .unwrap_or_default()
            .with_file_name("assets")
    });
    let cfg_path = default_config_path();
    let cfg = AppConfig::load_or_default(&cfg_path);
    let requested_pet = parse_flag_value(&args, "--pet").unwrap_or_else(|| cfg.active_pet.clone());

    let pack = match PetPack::load_by_id(&assets_root, &requested_pet) {
        Ok(p) => p,
        Err(err) => {
            // Safe fallback to first valid pet if saved pet_id was removed
            if let Some(first) = list_pet_entries(&assets_root).into_iter().next() {
                let fallback = if first.dir.is_dir() {
                    PetPack::load_from_dir(&first.dir, &first.pet_id)
                } else {
                    PetPack::bundled()
                };
                fallback.unwrap_or_else(|e2| {
                    if is_cli {
                        eprintln!("Error: {e2}");
                    } else {
                        win32::show_error_dialog("LayPaw 资源加载失败", &e2);
                    }
                    std::process::exit(1);
                })
            } else {
                if is_cli {
                    eprintln!("Error: {err}");
                } else {
                    win32::show_error_dialog("LayPaw 资源加载失败", &err);
                }
                std::process::exit(1);
            }
        }
    };

    let res = if has_flag(&args, "--timer-test") {
        win32::test_timer(assets_root, pack, cfg, cfg_path)
    } else if let Some(path) = parse_flag_value(&args, "--export-life") {
        demo::render(&pack, &PathBuf::from(path))
    } else if let Some(path) = parse_flag_value(&args, "--export-clip-demo") {
        clips::export_clip_demo(&pack, &PathBuf::from(path))
    } else if let Some(out_dir) = parse_flag_value(&args, "--export-preview") {
        run_export_preview(&pack, &PathBuf::from(out_dir))
    } else if has_flag(&args, "--benchmark") {
        let secs = parse_flag_value(&args, "--benchmark")
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(2.5)
            .clamp(0.5, 15.0);
        run_benchmark(&pack, secs)
    } else if has_flag(&args, "--idle-perf-test") {
        let secs = parse_flag_value(&args, "--idle-perf-test")
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(600.0)
            .clamp(0.5, 3600.0);
        win32::run_idle_perf_test(assets_root, pack, cfg, cfg_path, secs)
    } else if has_flag(&args, "--smoke-test") {
        win32::run_smoke_test(assets_root, pack, cfg, cfg_path)
    } else {
        win32::run_desktop_app(assets_root, pack, cfg, cfg_path)
    };

    if let Err(e) = res {
        if is_cli {
            eprintln!("Error: {e}");
        } else {
            win32::show_error_dialog("LayPaw 运行错误", &e);
        }
        std::process::exit(1);
    }
}
