"""Stage 3 pipeline for LayPaw V1 British Shorthair: extract/trim, inspect, package, and export review videos."""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

import imageio_ffmpeg
import numpy as np
from PIL import Image, ImageDraw, ImageFont


ROOT = Path(__file__).resolve().parents[2]
STAGE3_DIR = ROOT / "build" / "cats_v1" / "stage3_british"
RAW_DIR = STAGE3_DIR / "raw_videos"
ASSETS_PETS_ROOT = ROOT / "build" / "laypaw_win" / "assets" / "pets"

CLIPS_ORDER = [
    "idle",
    "walk",
    "stand_up",
    "sit_down",
    "lie_down",
    "sleep",
    "wake",
    "pet",
    "blink",
    "groom",
    "yawn",
    "look",
]
TRANSITION_CLIPS = {"stand_up", "sit_down", "lie_down", "wake"}
ACTION_CLIPS = ("blink", "groom", "yawn", "look")
CLIP_POSES: dict[str, tuple[str, str]] = {
    "idle": ("S", "S"),
    "walk": ("W", "W"),
    "stand_up": ("S", "W"),
    "sit_down": ("W", "S"),
    "lie_down": ("S", "Z"),
    "sleep": ("Z", "Z"),
    "wake": ("Z", "S"),
    "pet": ("S", "S"),
    "blink": ("S", "S"),
    "groom": ("S", "S"),
    "yawn": ("S", "S"),
    "look": ("S", "S"),
}
WALLPAPERS = {
    "dark": (30, 33, 40),
    "light": (244, 241, 235),
}


def _load_font(size: int) -> ImageFont.ImageFont:
    for path in ("C:/Windows/Fonts/msyh.ttc", "C:/Windows/Fonts/arial.ttf"):
        if Path(path).is_file():
            try:
                return ImageFont.truetype(path, size)
            except OSError:
                pass
    return ImageFont.load_default()


def _decode_mp4_to_pngs(mp4_path: Path, out_dir: Path, fps: int) -> list[Path]:
    """Decode an MP4 to numbered PNG frames f_000.png.. using imageio_ffmpeg's bundled ffmpeg."""
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    ffmpeg = imageio_ffmpeg.get_ffmpeg_exe()
    cmd = [
        ffmpeg,
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-i",
        str(mp4_path),
        "-vf",
        f"fps={fps}",
        "-start_number",
        "0",
        str(out_dir / "f_%03d.png"),
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        raise RuntimeError(f"ffmpeg decode failed for {mp4_path.name}: {proc.stderr}")
    frames = sorted(out_dir.glob("f_*.png"))
    if not frames:
        raise RuntimeError(f"No frames decoded from {mp4_path}")
    return frames


def _compute_trim_indices(frames: list[Path], mad_thresh: float = 1.8, min_keep: int = 24) -> list[int]:
    """Keep locked endpoints [0] and [-1], trimming redundant static holds for transition clips."""
    n = len(frames)
    if n <= min_keep:
        return list(range(n))

    thumbs = [
        np.asarray(Image.open(p).convert("RGB").resize((160, 90), Image.Resampling.BILINEAR), dtype=np.float32)
        for p in frames
    ]
    diff_start = [float(np.mean(np.abs(t - thumbs[0]))) for t in thumbs]
    diff_end = [float(np.mean(np.abs(t - thumbs[-1]))) for t in thumbs]

    first_move = next((i for i in range(1, n - 1) if diff_start[i] >= mad_thresh), 1)
    last_move = next((i for i in range(n - 2, 0, -1) if diff_end[i] >= mad_thresh), n - 2)

    body_start = max(1, first_move - 2)
    body_end = min(n - 2, last_move + 2)
    if body_end < body_start:
        mid = n // 2
        half = max(1, (min_keep - 2) // 2)
        body_start = max(1, mid - half)
        body_end = min(n - 2, body_start + (min_keep - 3))

    while (body_end - body_start + 3) < min_keep and (body_start > 1 or body_end < n - 2):
        if body_start > 1:
            body_start -= 1
        if (body_end - body_start + 3) < min_keep and body_end < n - 2:
            body_end += 1

    return [0, *range(body_start, body_end + 1), n - 1]


def _apply_keep_indices(clip_dir: Path, frames: list[Path], keep: list[int]) -> list[Path]:
    """Rewrite clip_dir with only the kept frame indices sequentially numbered from f_000.png."""
    if keep == list(range(len(frames))):
        return frames
    tmp_dir = clip_dir.parent / f"_{clip_dir.name}_tmp"
    if tmp_dir.exists():
        shutil.rmtree(tmp_dir)
    tmp_dir.mkdir(parents=True, exist_ok=True)
    for out_idx, src_idx in enumerate(keep):
        shutil.copy2(frames[src_idx], tmp_dir / f"f_{out_idx:03d}.png")
    shutil.rmtree(clip_dir)
    tmp_dir.rename(clip_dir)
    return sorted(clip_dir.glob("f_*.png"))


def _render_raw_contact(clip_frames: dict[str, list[Path]], meta: dict, out_path: Path) -> None:
    """Render a 5-frame contact sheet across all extracted clips for visual QC."""
    names = [c for c in CLIPS_ORDER if c in clip_frames]
    if not names:
        return
    cols = 5
    tw, th = 224, 126
    pad_x, pad_y = 10, 8
    header_h = 26
    row_h = th + header_h + pad_y
    width = pad_x + cols * (tw + pad_x)
    height = 46 + len(names) * row_h + pad_y

    canvas = Image.new("RGB", (width, height), (28, 31, 38))
    draw = ImageDraw.Draw(canvas)
    f_title = _load_font(18)
    f_sub = _load_font(14)
    draw.text(
        (pad_x, 12),
        f"Stage 3 British Shorthair Raw Extract Contact Sheet ({len(names)}/{len(CLIPS_ORDER)} clips)",
        fill=(240, 243, 248),
        font=f_title,
    )

    for r, cname in enumerate(names):
        y0 = 44 + r * row_h
        s_pose, e_pose = CLIP_POSES[cname]
        info = meta["clips"][cname]
        label = f"{cname}  [{s_pose}->{e_pose}]  {info['kept_frames']}f (raw {info['raw_frames']}f)"
        draw.text((pad_x, y0 + 2), label, fill=(205, 214, 226), font=f_sub)
        frames = clip_frames[cname]
        n = len(frames)
        sample_idxs = [int(round(i * (n - 1) / (cols - 1))) for i in range(cols)]
        for c_idx, f_idx in enumerate(sample_idxs):
            x0 = pad_x + c_idx * (tw + pad_x)
            thumb = Image.open(frames[f_idx]).convert("RGB").resize((tw, th), Image.Resampling.LANCZOS)
            canvas.paste(thumb, (x0, y0 + header_h))
            draw.rectangle([x0, y0 + header_h, x0 + tw - 1, y0 + header_h + th - 1], outline=(72, 78, 92), width=1)
            draw.text((x0 + 4, y0 + header_h + th - 18), f"f{f_idx}", fill=(30, 33, 40), font=f_sub)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    canvas.save(out_path)


def extract_stage3(fps: int, trim_transitions: bool) -> Path:
    """Decode raw MP4s to frames_raw/, trim transition holds, pack frames_in.zip, and render raw_contact.png."""
    frames_root = STAGE3_DIR / "frames_raw"
    frames_root.mkdir(parents=True, exist_ok=True)
    clip_frames: dict[str, list[Path]] = {}
    meta: dict = {"fps": fps, "trim_transitions": trim_transitions, "clips": {}}

    for cname in CLIPS_ORDER:
        mp4 = RAW_DIR / f"{cname}.mp4"
        if not mp4.is_file():
            continue
        c_dir = frames_root / cname
        raw_list = _decode_mp4_to_pngs(mp4, c_dir, fps=fps)
        raw_count = len(raw_list)
        if trim_transitions and cname in TRANSITION_CLIPS:
            keep = _compute_trim_indices(raw_list)
            kept_list = _apply_keep_indices(c_dir, raw_list, keep)
        else:
            keep = list(range(raw_count))
            kept_list = raw_list
        clip_frames[cname] = kept_list
        meta["clips"][cname] = {
            "poses": list(CLIP_POSES[cname]),
            "raw_frames": raw_count,
            "kept_frames": len(kept_list),
            "trimmed": len(kept_list) < raw_count,
            "first_kept_idx": keep[0],
            "body_start_idx": keep[1] if len(keep) > 2 else keep[0],
            "body_end_idx": keep[-2] if len(keep) > 2 else keep[-1],
            "last_kept_idx": keep[-1],
            "keep_indices": keep,
            "mp4_bytes": mp4.stat().st_size,
        }
        print(
            f"[extract] {cname:10s} raw={raw_count:3d} -> kept={len(kept_list):3d} ({CLIP_POSES[cname][0]}->{CLIP_POSES[cname][1]})",
            flush=True,
        )

    if not clip_frames:
        raise RuntimeError(f"No matching MP4 clips found in {RAW_DIR}")

    meta_path = STAGE3_DIR / "extract_meta.json"
    meta_path.write_text(json.dumps(meta, indent=2, ensure_ascii=False), encoding="utf-8")

    zip_path = STAGE3_DIR / "frames_in.zip"
    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=3) as zf:
        for cname, flist in clip_frames.items():
            for fp in flist:
                zf.write(fp, arcname=f"{cname}/{fp.name}")

    mp4_zip_path = STAGE3_DIR / "clips_mp4.zip"
    with zipfile.ZipFile(mp4_zip_path, "w", compression=zipfile.ZIP_STORED) as zf:
        zf.write(meta_path, arcname="extract_meta.json")
        for cname in clip_frames:
            mp4 = RAW_DIR / f"{cname}.mp4"
            if mp4.is_file():
                zf.write(mp4, arcname=f"{cname}.mp4")

    contact_path = STAGE3_DIR / "raw_contact.png"
    _render_raw_contact(clip_frames, meta, contact_path)
    print(f"STAGE3_EXTRACT_OK  clips={len(clip_frames)}/{len(CLIPS_ORDER)} zip={zip_path} mp4_zip={mp4_zip_path} contact={contact_path}")
    return zip_path


def package_stage3(matted_zip: Path, pet_id: str, display_name: str, fps: int) -> Path:
    """Unpack matted PNG frames into build/laypaw_win/assets/pets/<pet_id> with rig, clips.json, and profile.json."""
    if pet_id == "my_cat":
        raise ValueError("Refusing to overwrite user reference pet 'my_cat'")
    if not matted_zip.is_file():
        raise FileNotFoundError(f"Matted zip not found: {matted_zip}")

    pet_dir = ASSETS_PETS_ROOT / pet_id
    idle_tmp = STAGE3_DIR / f"_{pet_id}_idle_ref.png"
    with zipfile.ZipFile(matted_zip, "r") as zf:
        if "idle/f_000.png" not in zf.namelist():
            raise RuntimeError(f"Missing required clip frame 'idle/f_000.png' in {matted_zip}")
        idle_tmp.write_bytes(zf.read("idle/f_000.png"))

    try:
        import_script = ROOT / "tools" / "pet_pipeline" / "import_pet.py"
        proc = subprocess.run(
            [
                sys.executable,
                "-B",
                "-X",
                "utf8",
                str(import_script),
                "--image",
                str(idle_tmp),
                "--name",
                display_name,
                "--pet-id",
                pet_id,
                "--out-root",
                str(ASSETS_PETS_ROOT),
            ],
            capture_output=True,
            text=True,
            encoding="utf-8",
            check=False,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"import_pet.py failed:\n{proc.stdout}\n{proc.stderr}")
    finally:
        try:
            idle_tmp.unlink()
        except OSError:
            pass

    clips_dir = pet_dir / "clips"
    if clips_dir.exists():
        shutil.rmtree(clips_dir)
    clips_dir.mkdir(parents=True, exist_ok=True)

    with zipfile.ZipFile(matted_zip, "r") as zf:
        for info in zf.infolist():
            if info.is_dir():
                continue
            rel = Path(info.filename.replace("\\", "/"))
            if rel.is_absolute() or ".." in rel.parts or len(rel.parts) != 2:
                continue
            if rel.suffix.lower() != ".png":
                continue
            target = clips_dir / rel.parts[0] / rel.parts[1]
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(zf.read(info.filename))

    billing_path = STAGE3_DIR / "matte_billing.json"
    if billing_path.is_file():
        billing = json.loads(billing_path.read_text(encoding="utf-8"))
        groups = billing.get("matte_meta", {}).get("groups", {})
        scale = float(billing.get("matte_meta", {}).get("unified_scale", 0.0))
        if "sit" in groups and scale > 0.0:
            sit_crop = groups["sit"]["crop"]
            sit_paste = groups["sit"]["paste"]
            for gname, ginfo in groups.items():
                if gname == "sit":
                    continue
                gcrop = ginfo["crop"]
                gpaste = ginfo["paste"]
                dx = int(round((sit_paste[0] - gpaste[0]) + (gcrop[0] - sit_crop[0]) * scale))
                dy = int(round((sit_paste[1] - gpaste[1]) + (gcrop[1] - sit_crop[1]) * scale))
                if dx == 0 and dy == 0:
                    continue
                for cname in ginfo.get("clips", []):
                    cdir = clips_dir / cname
                    if not cdir.is_dir():
                        continue
                    for png_path in sorted(cdir.glob("*.png")):
                        im = Image.open(png_path).convert("RGBA")
                        shifted = Image.new("RGBA", im.size, (0, 0, 0, 0))
                        shifted.paste(im, (dx, dy))
                        shifted.save(png_path)
                print(f"[package] Aligned group '{gname}' by dx={dx:+d}, dy={dy:+d} px to match 'sit' ground line")

    present = {d.name for d in clips_dir.iterdir() if d.is_dir() and any(d.glob("*.png"))}
    actions = [c for c in ACTION_CLIPS if c in present]
    manifest: dict[str, object] = {
        "fps": fps,
        "idle": "idle",
        "actions": actions,
    }
    for key in ("walk", "stand_up", "sit_down", "lie_down", "sleep", "wake", "pet"):
        if key in present:
            manifest[key] = key

    (pet_dir / "clips.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    weights = {
        "idle": 3,
        "walk": 2,
        "yawn": 5,
        "blink": 2,
        "groom": 2,
        "look": 2,
        "sleep": 1,
    }
    profile = {"pet_id": pet_id, "display_name": display_name, "weights": weights}
    (pet_dir / "profile.json").write_text(json.dumps(profile, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"STAGE3_PACKAGE_OK  pet={pet_id} dir={pet_dir} clips={sorted(present)}")
    return pet_dir


def _composite_rgba_on_bg(rgba_im: Image.Image, bg_rgb: tuple[int, int, int], size: int) -> np.ndarray:
    if rgba_im.size != (size, size):
        rgba_im = rgba_im.resize((size, size), Image.Resampling.LANCZOS)
    bg = Image.new("RGBA", (size, size), (*bg_rgb, 255))
    comp = Image.alpha_composite(bg, rgba_im.convert("RGBA")).convert("RGB")
    return np.asarray(comp, dtype=np.uint8)


def _write_mp4_from_frames(frames_rgb: list[np.ndarray], out_mp4: Path, fps: int, repeat_each: int = 1) -> None:
    if not frames_rgb:
        raise ValueError(f"Empty frame list for {out_mp4}")
    h, w, _ = frames_rgb[0].shape
    out_mp4.parent.mkdir(parents=True, exist_ok=True)
    writer = imageio_ffmpeg.write_frames(
        str(out_mp4),
        size=(w, h),
        fps=float(fps),
        codec="libx264",
        pix_fmt_in="rgb24",
        pix_fmt_out="yuv420p",
        quality=7,
    )
    writer.send(None)
    for arr in frames_rgb:
        buf = np.ascontiguousarray(arr)
        for _ in range(repeat_each):
            writer.send(buf)
    writer.close()


def _bgra_raw_to_mp4(bgra_path: Path, out_mp4: Path, width: int = 768, height: int = 320, fps: int = 24) -> None:
    raw = bgra_path.read_bytes()
    frame_bytes = width * height * 4
    total_frames = len(raw) // frame_bytes
    if total_frames == 0:
        raise RuntimeError(f"Empty BGRA recording: {bgra_path}")
    out_mp4.parent.mkdir(parents=True, exist_ok=True)
    writer = imageio_ffmpeg.write_frames(
        str(out_mp4),
        size=(width, height),
        fps=float(fps),
        codec="libx264",
        pix_fmt_in="rgb24",
        pix_fmt_out="yuv420p",
        quality=7,
    )
    writer.send(None)
    for idx in range(total_frames):
        chunk = raw[idx * frame_bytes : (idx + 1) * frame_bytes]
        bgra = np.frombuffer(chunk, dtype=np.uint8).reshape((height, width, 4))
        rgb = np.ascontiguousarray(bgra[:, :, [2, 1, 0]])
        writer.send(rgb)
    writer.close()


def export_review_stage3(pet_id: str, fps: int, size: int) -> Path:
    """Export 1x/0.25x dark/light MP4s, compute QA metrics, render 2-min autonomous demo, and build review HTML."""
    pet_dir = ASSETS_PETS_ROOT / pet_id
    clips_dir = pet_dir / "clips"
    if not clips_dir.is_dir():
        raise FileNotFoundError(f"Clips directory missing: {clips_dir}")

    rev_dir = STAGE3_DIR / "review_videos"
    rev_dir.mkdir(parents=True, exist_ok=True)

    qa_clips: dict[str, dict] = {}
    pose_ends: dict[str, list[tuple[str, np.ndarray]]] = {"S": [], "W": [], "Z": []}

    for cname in CLIPS_ORDER:
        cdir = clips_dir / cname
        if not cdir.is_dir():
            continue
        pngs = sorted(cdir.glob("*.png"))
        if not pngs:
            continue

        imgs = [Image.open(p).convert("RGBA") for p in pngs]
        max_border = 0
        bottoms: list[int] = []
        for im in imgs:
            alpha = np.asarray(im, dtype=np.uint8)[:, :, 3]
            ring = max(
                int(alpha[:2, :].max()),
                int(alpha[-2:, :].max()),
                int(alpha[:, :2].max()),
                int(alpha[:, -2:].max()),
            )
            max_border = max(max_border, ring)
            ys = np.where(alpha >= 28)[0]
            if ys.size > 0:
                bottoms.append(int(ys.max()))

        s_pose, e_pose = CLIP_POSES[cname]
        pose_ends[s_pose].append((f"{cname}:start", np.asarray(imgs[0].resize((128, 128)), dtype=np.float32)))
        pose_ends[e_pose].append((f"{cname}:end", np.asarray(imgs[-1].resize((128, 128)), dtype=np.float32)))

        for wname, rgb in WALLPAPERS.items():
            comp_frames = [_composite_rgba_on_bg(im, rgb, size) for im in imgs]
            _write_mp4_from_frames(comp_frames, rev_dir / f"{cname}_{wname}_1x.mp4", fps=fps, repeat_each=1)
            _write_mp4_from_frames(comp_frames, rev_dir / f"{cname}_{wname}_025x.mp4", fps=fps, repeat_each=4)

        qa_clips[cname] = {
            "frames": len(pngs),
            "max_border_alpha": max_border,
            "bottom_y_min": min(bottoms) if bottoms else None,
            "bottom_y_max": max(bottoms) if bottoms else None,
        }
        print(f"[review] {cname:10s} frames={len(pngs):3d} max_border={max_border} bottom={qa_clips[cname]['bottom_y_min']}..{qa_clips[cname]['bottom_y_max']}", flush=True)

    # Check pose consistency at shared endpoints (S, W, Z)
    pose_mad: dict[str, float] = {}
    for pose, items in pose_ends.items():
        if len(items) < 2:
            continue
        ref = items[0][1]
        diffs = [float(np.mean(np.abs(arr - ref))) for _, arr in items[1:]]
        pose_mad[pose] = round(max(diffs), 3)

    all_bots = [v["bottom_y_max"] for v in qa_clips.values() if v["bottom_y_max"] is not None]
    qa = {
        "pet_id": pet_id,
        "global_max_border_alpha": max((v["max_border_alpha"] for v in qa_clips.values()), default=0),
        "ground_y_spread_px": (max(all_bots) - min(all_bots)) if all_bots else 0,
        "pose_endpoint_max_mad_rgba": pose_mad,
        "clips": qa_clips,
    }

    # Export 2-minute autonomous activity recording using native laypaw binary
    exe = ROOT / "apps" / "laypaw_win" / "target" / "release" / "laypaw.exe"
    if not exe.is_file():
        raise FileNotFoundError(f"Release binary missing: {exe} (run cargo build --release first)")
    bgra_tmp = STAGE3_DIR / "autonomous_2min.bgra"
    proc = subprocess.run(
        [str(exe), "--pet", pet_id, "--export-clip-demo", str(bgra_tmp)],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"laypaw --export-clip-demo failed:\n{proc.stdout}\n{proc.stderr}")
    demo_mp4 = rev_dir / "autonomous_2min.mp4"
    _bgra_raw_to_mp4(bgra_tmp, demo_mp4, width=768, height=320, fps=24)
    try:
        bgra_tmp.unlink()
    except OSError:
        pass
    qa["autonomous_2min_mp4"] = str(demo_mp4.relative_to(STAGE3_DIR))

    qa_path = STAGE3_DIR / "qa_report.json"
    qa_path.write_text(json.dumps(qa, indent=2, ensure_ascii=False), encoding="utf-8")

    _write_review_html(qa, STAGE3_DIR / "review" / "index.html")
    print(f"STAGE3_REVIEW_OK  clips={len(qa_clips)} demo={demo_mp4} qa={qa_path}")
    return STAGE3_DIR / "review" / "index.html"


def _write_review_html(qa: dict, html_path: Path) -> None:
    html_path.parent.mkdir(parents=True, exist_ok=True)
    rows = []
    for cname, info in qa["clips"].items():
        s_p, e_p = CLIP_POSES[cname]
        cells = []
        for wname in ("dark", "light"):
            for spd, tag in (("1x", "1x"), ("025x", "0.25x")):
                rel = f"../review_videos/{cname}_{wname}_{spd}.mp4"
                cells.append(
                    f'<div class="vid-box"><span>{wname} {tag}</span>'
                    f'<video src="{rel}" controls loop muted playsinline width="220"></video></div>'
                )
        rows.append(
            f'<div class="clip-card"><h3>{cname} ({s_p}&rarr;{e_p}) &mdash; {info["frames"]}f, '
            f'border_alpha&le;{info["max_border_alpha"]}, bottom_y={info["bottom_y_min"]}..{info["bottom_y_max"]}px</h3>'
            f'<div class="vid-grid">{"".join(cells)}</div></div>'
        )
    doc = f"""<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><title>LayPaw Stage 3 - 英短蓝猫动作验收</title>
<style>
body{{font-family:system-ui,-apple-system,sans-serif;background:#15181e;color:#e7ecf2;margin:24px;}}
.summary,.clip-card{{background:#1e222b;border:1px solid #2e3442;border-radius:10px;padding:16px;margin-bottom:18px;}}
.vid-grid{{display:flex;gap:12px;flex-wrap:wrap;}}
.vid-box{{display:flex;flex-direction:column;gap:4px;font-size:12px;color:#aeb7c4;}}
video{{border-radius:6px;background:#111;}}
</style></head><body>
<h1>Stage 3 验收：英短蓝猫（british_blue）</h1>
<div class="summary">
  <p>全局外圈残余 Alpha 最大值: <b>{qa["global_max_border_alpha"]}</b> |
     所有动作脚底地面线波动: <b>{qa["ground_y_spread_px"]} px</b> |
     同姿势端点一致性 MAD(RGBA): <code>{qa["pose_endpoint_max_mad_rgba"]}</code></p>
  <h3>2 分钟自主活动录像（含走路、3 分钟空闲入睡、唤醒、被摸）</h3>
  <video src="../review_videos/autonomous_2min.mp4" controls loop muted playsinline width="768"></video>
</div>
{"".join(rows)}
</body></html>
"""
    html_path.write_text(doc, encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description="Build and verify LayPaw Stage 3 British Shorthair clip pack.")
    parser.add_argument("--extract", action="store_true", help="Decode raw MP4s, trim transition holds, zip frames_in.zip.")
    parser.add_argument("--package", action="store_true", help="Unpack matted zip and build laypaw_win pet pack.")
    parser.add_argument("--export-review", action="store_true", help="Export dark/light 1x/0.25x MP4s and 2-min demo.")
    parser.add_argument("--all", action="store_true", help="Run extract -> package -> export-review sequentially.")
    parser.add_argument("--fps", type=int, default=12, help="Target clip fps (default 12).")
    parser.add_argument("--no-trim-transitions", action="store_true", help="Keep full raw frames for transition clips.")
    parser.add_argument("--matted-zip", type=Path, default=STAGE3_DIR / "frames_matted.zip", help="Matted PNG zip path.")
    parser.add_argument("--pet-id", type=str, default="british_blue", help="Target pet folder id.")
    parser.add_argument("--display-name", type=str, default="英短蓝猫", help="Tray display name.")
    parser.add_argument("--review-size", type=int, default=384, help="Review video canvas size.")
    args = parser.parse_args()

    if not (args.extract or args.package or args.export_review or args.all):
        parser.print_help()
        return 2

    if args.extract or args.all:
        extract_stage3(fps=args.fps, trim_transitions=not args.no_trim_transitions)
    if args.package or args.all:
        package_stage3(
            matted_zip=args.matted_zip,
            pet_id=args.pet_id,
            display_name=args.display_name,
            fps=args.fps,
        )
    if args.export_review or args.all:
        export_review_stage3(pet_id=args.pet_id, fps=args.fps, size=args.review_size)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
