"""Build complete 2.5D animated pet pack (.lpimg + rig.json) from generic pet images."""

from __future__ import annotations

import json
import shutil
import struct
import tempfile
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

from .auto_rig import detect_pet_rig
from .bg_remove import extract_foreground, normalize_pet_canvas


TARGET_SIZE = 512


def _smoothstep(edge0: float | np.ndarray, edge1: float | np.ndarray, x: np.ndarray) -> np.ndarray:
    denom = np.asarray(edge1, dtype=np.float32) - np.asarray(edge0, dtype=np.float32)
    safe_denom = np.where(np.abs(denom) < 1e-6, np.where(denom < 0, -1e-6, 1e-6), denom)
    t = np.clip((x - edge0) / safe_denom, 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def _ellipse_dist(xx: np.ndarray, yy: np.ndarray, cx: float, cy: float, rx: float, ry: float, angle_deg: float = 0.0) -> np.ndarray:
    rad = np.deg2rad(angle_deg)
    ca, sa = np.cos(rad), np.sin(rad)
    dx = xx - cx
    dy = yy - cy
    ux = dx * ca + dy * sa
    vy = -dx * sa + dy * ca
    return np.sqrt((ux / max(rx, 1.0)) ** 2 + (vy / max(ry, 1.0)) ** 2)


def _to_premultiplied_bgra(rgba: np.ndarray) -> bytes:
    r = rgba[:, :, 0].astype(np.float32)
    g = rgba[:, :, 1].astype(np.float32)
    b = rgba[:, :, 2].astype(np.float32)
    a = rgba[:, :, 3].astype(np.float32) / 255.0
    bgra = np.stack([
        np.clip(b * a + 0.5, 0, 255).astype(np.uint8),
        np.clip(g * a + 0.5, 0, 255).astype(np.uint8),
        np.clip(r * a + 0.5, 0, 255).astype(np.uint8),
        rgba[:, :, 3],
    ], axis=-1)
    return np.ascontiguousarray(bgra).tobytes()


def _write_lpimg(path: Path, rgba: np.ndarray) -> None:
    h, w, c = rgba.shape
    assert c == 4
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"LPI1" + struct.pack("<II", w, h) + _to_premultiplied_bgra(rgba))


def _sample_local_fur_color(rgba: np.ndarray, cx: float, cy: float, rx: float, ry: float) -> np.ndarray:
    """Sample representative fur color directly above the eye socket for seamless lid synthesis."""
    h, w, _ = rgba.shape
    y0 = max(0, int(round(cy - ry * 1.55)))
    y1 = max(y0 + 2, int(round(cy - ry * 1.08)))
    x0 = max(0, int(round(cx - rx * 0.75)))
    x1 = min(w, int(round(cx + rx * 0.75)))
    patch = rgba[y0:y1, x0:x1]
    valid = patch[patch[:, :, 3] > 200][:, :3]
    if valid.size == 0:
        return np.array([215.0, 165.0, 118.0], dtype=np.float32)
    return np.median(valid.astype(np.float32), axis=0)


def _sample_sclera_color(rgba: np.ndarray, cx: float, cy: float, rx: float, ry: float) -> np.ndarray:
    """Look for natural sclera pixels near the outer corners of the eye; fallback to warm ivory."""
    h, w, _ = rgba.shape
    y0 = max(0, int(round(cy - ry * 0.4)))
    y1 = min(h, int(round(cy + ry * 0.7)))
    x0 = max(0, int(round(cx - rx * 1.15)))
    x1 = min(w, int(round(cx + rx * 1.15)))
    patch = rgba[y0:y1, x0:x1]
    rgb = patch[:, :, :3].astype(np.float32)
    sat = np.max(rgb, axis=2) - np.min(rgb, axis=2)
    bright_neutral = (patch[:, :, 3] > 200) & (np.mean(rgb, axis=2) > 185.0) & (sat < 48.0)
    vals = rgb[bright_neutral]
    if vals.shape[0] >= 12:
        med = np.median(vals, axis=0)
        return np.clip(med, 195.0, 248.0)
    return np.array([238.0, 224.0, 212.0], dtype=np.float32)


def _synthesize_sclera_and_iris(
    idle_512: np.ndarray,
    rig: dict[str, Any],
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Generic sclera inpainting, iris extraction, socket mask, and blink mask at 512x512."""
    h, w, _ = idle_512.shape
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    eye_dx = (rig["eye_r_x"] - rig["eye_l_x"]) * w
    eye_dy = (rig["eye_r_y"] - rig["eye_l_y"]) * h
    tilt_deg = float(np.rad2deg(np.arctan2(eye_dy, max(1.0, eye_dx))))

    # Socket slightly wider than iris so gaze shift shows sclera cleanly
    l_sock = dict(
        cx=rig["eye_l_x"] * w,
        cy=rig["eye_l_y"] * h,
        rx=rig["eye_l_rx"] * w * 1.14,
        ry=rig["eye_l_ry"] * h * 1.10,
        angle_deg=tilt_deg,
    )
    r_sock = dict(
        cx=rig["eye_r_x"] * w,
        cy=rig["eye_r_y"] * h,
        rx=rig["eye_r_rx"] * w * 1.14,
        ry=rig["eye_r_ry"] * h * 1.10,
        angle_deg=tilt_deg,
    )
    l_iris = dict(
        cx=rig["eye_l_x"] * w,
        cy=rig["eye_l_y"] * h,
        rx=rig["eye_l_rx"] * w * 0.96,
        ry=rig["eye_l_ry"] * h * 0.96,
        angle_deg=tilt_deg,
    )
    r_iris = dict(
        cx=rig["eye_r_x"] * w,
        cy=rig["eye_r_y"] * h,
        rx=rig["eye_r_rx"] * w * 0.96,
        ry=rig["eye_r_ry"] * h * 0.96,
        angle_deg=tilt_deg,
    )

    d_ls = _ellipse_dist(xx, yy, **l_sock)
    d_rs = _ellipse_dist(xx, yy, **r_sock)
    socket_mask = np.clip(np.maximum(1.0 - _smoothstep(0.84, 1.02, d_ls), 1.0 - _smoothstep(0.84, 1.02, d_rs)), 0.0, 1.0)

    d_li = _ellipse_dist(xx, yy, **l_iris)
    d_ri = _ellipse_dist(xx, yy, **r_iris)
    iris_alpha = np.clip(np.maximum(1.0 - _smoothstep(0.88, 1.03, d_li), 1.0 - _smoothstep(0.88, 1.03, d_ri)), 0.0, 1.0)
    iris_rgba = idle_512.copy()
    iris_rgba[:, :, 3] = np.clip(iris_alpha * 255.0 + 0.5, 0, 255).astype(np.uint8)

    sclera_layer = np.zeros_like(idle_512, dtype=np.float32)
    for spec, d_sock in [(l_sock, d_ls), (r_sock, d_rs)]:
        bot_col = _sample_sclera_color(idle_512, spec["cx"], spec["cy"], spec["rx"], spec["ry"])
        top_col = bot_col * np.array([0.70, 0.65, 0.62], dtype=np.float32)
        rel_y = np.clip((yy - (spec["cy"] - spec["ry"])) / max(1.0, 2.0 * spec["ry"]), 0.0, 1.0)
        lid_shade = _smoothstep(0.05, 0.45, rel_y)
        edge_ao = 1.0 - 0.14 * _smoothstep(0.68, 1.02, d_sock)
        grad = (top_col * (1.0 - lid_shade[..., None]) + bot_col * lid_shade[..., None]) * edge_ao[..., None]
        w_eye = (1.0 - _smoothstep(0.95, 1.15, d_sock))[..., None]
        sclera_layer[:, :, :3] = sclera_layer[:, :, :3] * (1.0 - w_eye) + grad * w_eye

    replace_mask = np.clip(np.maximum(1.0 - _smoothstep(0.80, 1.00, d_ls), 1.0 - _smoothstep(0.80, 1.00, d_rs)), 0.0, 1.0)
    idle_sclera = idle_512.astype(np.float32).copy()
    idle_sclera[:, :, :3] = idle_sclera[:, :, :3] * (1.0 - replace_mask[..., None]) + sclera_layer[:, :, :3] * replace_mask[..., None]
    idle_sclera = np.clip(idle_sclera + 0.5, 0, 255).astype(np.uint8)

    # Blink mask covers eye sockets + upper lash rim cleanly
    d_lb = _ellipse_dist(xx, yy, cx=l_sock["cx"], cy=l_sock["cy"] - 2.0, rx=l_sock["rx"] * 1.24, ry=l_sock["ry"] * 1.22, angle_deg=tilt_deg)
    d_rb = _ellipse_dist(xx, yy, cx=r_sock["cx"], cy=r_sock["cy"] - 2.0, rx=r_sock["rx"] * 1.24, ry=r_sock["ry"] * 1.22, angle_deg=tilt_deg)
    blink_mask = np.clip(np.maximum(1.0 - _smoothstep(0.80, 1.04, d_lb), 1.0 - _smoothstep(0.80, 1.04, d_rb)), 0.0, 1.0)

    return idle_sclera, iris_rgba, socket_mask, blink_mask


def _synthesize_pet_pose(idle_512: np.ndarray, rig: dict[str, Any]) -> np.ndarray:
    """Synthesize a clean happy-squint Pet pose from a single Idle image."""
    h, w, _ = idle_512.shape
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    out = idle_512.astype(np.float32).copy()

    eye_dx = (rig["eye_r_x"] - rig["eye_l_x"]) * w
    eye_dy = (rig["eye_r_y"] - rig["eye_l_y"]) * h
    tilt_deg = float(np.rad2deg(np.arctan2(eye_dy, max(1.0, eye_dx))))
    rad = np.deg2rad(tilt_deg)
    ca, sa = np.cos(rad), np.sin(rad)

    for prefix in ("eye_l", "eye_r"):
        cx = rig[f"{prefix}_x"] * w
        cy = rig[f"{prefix}_y"] * h
        rx = rig[f"{prefix}_rx"] * w * 1.25
        ry = rig[f"{prefix}_ry"] * h * 1.20

        # Fill eye socket seamlessly by harmonic/perimeter color blending from real surrounding fur pixels
        d_fill = _ellipse_dist(xx, yy, cx=cx, cy=cy, rx=rx * 1.06, ry=ry * 1.04, angle_deg=tilt_deg)
        fill_w = 1.0 - _smoothstep(0.76, 1.02, d_fill)
        dx = xx - cx
        dy = yy - cy
        ux = dx * ca + dy * sa
        vy = -dx * sa + dy * ca
        # Project each interior pixel radially outward to ring radius r=1.08 to sample exact surrounding coat!
        d_safe = np.maximum(d_fill, 1e-4)
        ring_ux = ux * (1.08 / d_safe)
        ring_vy = vy * (1.08 / d_safe)
        ring_x = np.clip(np.round(cx + ring_ux * ca - ring_vy * sa).astype(np.int32), 0, w - 1)
        ring_y = np.clip(np.round(cy + ring_ux * sa + ring_vy * ca).astype(np.int32), 0, h - 1)
        ring_col = idle_512[ring_y, ring_x, :3].astype(np.float32)
        fur_top = _sample_local_fur_color(idle_512, cx, cy, rx, ry)
        lid_raw = np.clip(ring_col * 0.65 + fur_top * 0.35 + 0.5, 0, 255).astype(np.uint8)
        lid_col = np.asarray(Image.fromarray(lid_raw, "RGB").filter(ImageFilter.GaussianBlur(radius=4.0)), dtype=np.float32)
        out[:, :, :3] = out[:, :, :3] * (1.0 - fill_w[..., None]) + lid_col * fill_w[..., None]

        # Draw crisp happy curved '^' closed-eyelid arc tilted with the face
        dy_arc = yy - (cy + ry * 0.08)
        ux_a = dx * ca + dy_arc * sa
        vy_a = -dx * sa + dy_arc * ca
        arc_x = ux_a / max(rx * 0.78, 1.0)
        arc_y_center = -ry * 0.22 * (1.0 - arc_x * arc_x) + ry * 0.10
        dist_arc = np.abs(vy_a - arc_y_center)
        thickness = max(2.2, ry * 0.14) * (1.0 - 0.35 * np.clip(arc_x * arc_x, 0.0, 1.0))
        arc_alpha = (1.0 - _smoothstep(thickness * 0.65, thickness * 1.45, dist_arc)) * _smoothstep(1.05, 0.85, np.abs(arc_x))
        arc_col = np.array([58.0, 30.0, 16.0], dtype=np.float32)
        out[:, :, :3] = out[:, :, :3] * (1.0 - arc_alpha[..., None]) + arc_col * arc_alpha[..., None]

        # Gentle rosy cheek blush below outer corner
        bx = cx + (-rx * 0.32 if prefix == "eye_l" else rx * 0.32)
        by = cy + ry * 1.28
        d_blush = _ellipse_dist(xx, yy, cx=bx, cy=by, rx=rx * 0.92, ry=ry * 0.56, angle_deg=tilt_deg)
        blush_w = np.exp(-1.8 * d_blush * d_blush) * 0.32 * (out[:, :, 3] / 255.0)
        blush_col = np.array([245.0, 128.0, 114.0], dtype=np.float32)
        out[:, :, :3] = out[:, :, :3] * (1.0 - blush_w[..., None]) + blush_col * blush_w[..., None]

    return np.clip(out + 0.5, 0, 255).astype(np.uint8)


def _synthesize_letter_pose(idle_512: np.ndarray, rig: dict[str, Any]) -> np.ndarray:
    """Synthesize a clean heart-sealed envelope tucked under the chin when no Letter image is supplied."""
    base = Image.fromarray(idle_512, mode="RGBA")
    w, h = base.size
    env_w = int(round(w * 0.25))
    env_h = int(round(env_w * 0.72))

    # Draw crisp envelope + red heart on supersampled canvas then rotate & paste near mouth/collar
    ss = 2
    card = Image.new("RGBA", (env_w * ss, env_h * ss), (0, 0, 0, 0))
    d = ImageDraw.Draw(card)
    cw, ch = card.size
    pad = 4 * ss
    d.rounded_rectangle([pad, pad, cw - pad, ch - pad], radius=8 * ss, fill=(252, 241, 224, 255), outline=(214, 188, 158, 255), width=3 * ss)
    # Flap lines
    d.line([pad + 4, pad + 4, cw // 2, int(ch * 0.54), cw - pad - 4, pad + 4], fill=(214, 188, 158, 255), width=3 * ss)
    # Red heart seal in center
    hx, hy = cw // 2, int(ch * 0.52)
    hr = int(12 * ss)
    d.ellipse([hx - hr, hy - hr // 2, hx, hy + hr // 2], fill=(224, 52, 62, 255))
    d.ellipse([hx, hy - hr // 2, hx + hr, hy + hr // 2], fill=(224, 52, 62, 255))
    d.polygon([(hx - hr, hy + 2), (hx + hr, hy + 2), (hx, hy + int(hr * 1.15))], fill=(224, 52, 62, 255))

    card_sm = card.resize((env_w, env_h), Image.Resampling.LANCZOS).rotate(14, resample=Image.Resampling.BICUBIC, expand=True)
    px = int(round(rig["head_pivot_x"] * w - card_sm.width * 0.20))
    py = int(round(rig["neck_y"] * h - card_sm.height * 0.42))
    base.alpha_composite(card_sm, (max(0, min(w - card_sm.width, px)), max(0, min(h - card_sm.height, py))))
    return np.asarray(base, dtype=np.uint8)


def _build_region_masks(rig: dict[str, Any]) -> tuple[np.ndarray, np.ndarray]:
    """Generate generic head_weight and tail_weight 512x512 float masks from detected rig."""
    h = w = TARGET_SIZE
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)

    eye_dx = (rig["eye_r_x"] - rig["eye_l_x"]) * w
    eye_dy = (rig["eye_r_y"] - rig["eye_l_y"]) * h
    slope = float(np.clip(eye_dy / max(1.0, eye_dx), -0.35, 0.35))
    neck_line_y = rig["neck_y"] * h + slope * (xx - rig["head_pivot_x"] * w)
    head_weight = 1.0 - _smoothstep(-22.0, 22.0, yy - neck_line_y)

    tail_weight = np.zeros((h, w), dtype=np.float32)
    tail_bbox = rig.get("tail_bbox")
    tail_side = rig.get("tail_side", "none")
    if tail_side in ("left", "right") and tail_bbox:
        tx0, ty0, tx1, ty1 = [v * TARGET_SIZE for v in tail_bbox]
        in_x = _smoothstep(tx0 - 16.0, tx0 + 8.0, xx) * (1.0 - _smoothstep(tx1 - 6.0, tx1 + 16.0, xx))
        in_y = _smoothstep(ty0 - 16.0, ty0 + 10.0, yy) * (1.0 - _smoothstep(ty1 - 8.0, ty1 + 16.0, yy))
        root_x = rig["tail_pivot_x"] * w
        root_y = rig["tail_pivot_y"] * h
        span_x = max(36.0, tx1 - tx0)
        span_y = max(48.0, ty1 - ty0)
        dist_root = np.sqrt(((xx - root_x) / span_x) ** 2 + ((yy - root_y) / span_y) ** 2)
        tail_weight = np.clip(in_x * in_y * _smoothstep(0.28, 0.95, dist_root), 0.0, 1.0)
        # Keep tail out of head_weight
        head_weight *= (1.0 - _smoothstep(0.10, 0.50, tail_weight))

    return np.clip(head_weight, 0.0, 1.0), np.clip(tail_weight, 0.0, 1.0)


def _write_debug_rig(
    out_path: Path,
    idle_512: np.ndarray,
    sclera_512: np.ndarray,
    pet_512: np.ndarray,
    rig: dict[str, Any],
) -> None:
    bg = Image.new("RGBA", (TARGET_SIZE, TARGET_SIZE), (245, 237, 226, 255))
    panel_idle = Image.alpha_composite(bg, Image.fromarray(idle_512, "RGBA")).convert("RGB")
    d = ImageDraw.Draw(panel_idle)

    w = h = TARGET_SIZE
    for key, col in (("eye_l", (40, 220, 120)), ("eye_r", (40, 220, 120))):
        cx, cy = rig[f"{key}_x"] * w, rig[f"{key}_y"] * h
        rx, ry = rig[f"{key}_rx"] * w, rig[f"{key}_ry"] * h
        d.ellipse([cx - rx, cy - ry, cx + rx, cy + ry], outline=col, width=2)
    ny = int(round(rig["neck_y"] * h))
    d.line([(20, ny), (w - 20, ny)], fill=(60, 140, 255), width=2)
    if rig.get("tail_bbox"):
        tx0, ty0, tx1, ty1 = [int(round(v * TARGET_SIZE)) for v in rig["tail_bbox"]]
        d.rectangle([tx0, ty0, tx1, ty1], outline=(255, 110, 60), width=2)

    panel_sclera = Image.alpha_composite(bg, Image.fromarray(sclera_512, "RGBA")).convert("RGB")
    panel_pet = Image.alpha_composite(bg, Image.fromarray(pet_512, "RGBA")).convert("RGB")

    sheet = Image.new("RGB", (TARGET_SIZE * 3, TARGET_SIZE), (238, 228, 216))
    sheet.paste(panel_idle, (0, 0))
    sheet.paste(panel_sclera, (TARGET_SIZE, 0))
    sheet.paste(panel_pet, (TARGET_SIZE * 2, 0))
    sd = ImageDraw.Draw(sheet)
    sd.text((12, 12), f"AutoRig conf={rig['auto_confidence']} tail={rig['tail_side']}", fill=(30, 24, 20))
    sd.text((TARGET_SIZE + 12, 12), "Auto Sclera", fill=(30, 24, 20))
    sd.text((TARGET_SIZE * 2 + 12, 12), "Pet Pose", fill=(30, 24, 20))
    sheet.save(out_path, optimize=True)


def build_pet_pack(
    idle_path: Path,
    out_dir: Path,
    pet_id: str,
    display_name: str,
    pet_path: Path | None = None,
    letter_path: Path | None = None,
    overrides: dict[str, Any] | None = None,
) -> dict[str, Any]:
    """Atomically build a complete 2.5D animated pet pack directory from arbitrary images."""
    if not idle_path.is_file():
        raise FileNotFoundError(f"Input image not found: {idle_path}")

    with Image.open(idle_path) as im:
        im.load()
        idle_fg = extract_foreground(im)
    idle_512, transform = normalize_pet_canvas(idle_fg, TARGET_SIZE)

    rig = detect_pet_rig(idle_512, overrides=overrides)
    rig["pet_id"] = pet_id
    rig["display_name"] = display_name

    if pet_path is not None and pet_path.is_file():
        with Image.open(pet_path) as pim:
            pim.load()
            pet_fg = extract_foreground(pim)
        pet_512, _ = normalize_pet_canvas(pet_fg, TARGET_SIZE, transform=transform)
        pet_source = "provided"
    else:
        pet_512 = _synthesize_pet_pose(idle_512, rig)
        pet_source = "synthesized"

    if letter_path is not None and letter_path.is_file():
        with Image.open(letter_path) as lim:
            lim.load()
            letter_fg = extract_foreground(lim)
        letter_512, _ = normalize_pet_canvas(letter_fg, TARGET_SIZE, transform=transform)
        letter_source = "provided"
    else:
        letter_512 = _synthesize_letter_pose(idle_512, rig)
        letter_source = "synthesized"

    rig["source_mode"] = {"pet": pet_source, "letter": letter_source}

    idle_sclera, iris_512, socket_mask, blink_mask = _synthesize_sclera_and_iris(idle_512, rig)
    head_w, tail_w = _build_region_masks(rig)

    masks_u8 = np.stack([
        np.clip(blink_mask * 255.0 + 0.5, 0, 255).astype(np.uint8),
        np.clip(socket_mask * 255.0 + 0.5, 0, 255).astype(np.uint8),
        np.clip(head_w * 255.0 + 0.5, 0, 255).astype(np.uint8),
        np.clip(tail_w * 255.0 + 0.5, 0, 255).astype(np.uint8),
    ], axis=-1)

    # Atomic staged write: never leave half-written pack on error!
    out_dir.parent.mkdir(parents=True, exist_ok=True)
    stage_dir = Path(tempfile.mkdtemp(prefix=f".stage-{pet_id}-", dir=str(out_dir.parent)))
    try:
        _write_lpimg(stage_dir / "idle.lpimg", idle_512)
        _write_lpimg(stage_dir / "pet.lpimg", pet_512)
        _write_lpimg(stage_dir / "letter.lpimg", letter_512)
        _write_lpimg(stage_dir / "idle_sclera.lpimg", idle_sclera)
        _write_lpimg(stage_dir / "eye_iris.lpimg", iris_512)
        (stage_dir / "masks.lpimg").write_bytes(
            b"LPI1" + struct.pack("<II", TARGET_SIZE, TARGET_SIZE) + np.ascontiguousarray(masks_u8).tobytes()
        )
        (stage_dir / "rig.json").write_text(json.dumps(rig, ensure_ascii=False, indent=2), encoding="utf-8")
        _write_debug_rig(stage_dir / "debug_rig.png", idle_512, idle_sclera, pet_512, rig)

        backup_dir = None
        if out_dir.exists():
            backup_dir = out_dir.with_name(f".bak-{pet_id}")
            if backup_dir.exists():
                shutil.rmtree(backup_dir, ignore_errors=True)
            out_dir.rename(backup_dir)
        stage_dir.rename(out_dir)
        if backup_dir and backup_dir.exists():
            shutil.rmtree(backup_dir, ignore_errors=True)
    except Exception:
        shutil.rmtree(stage_dir, ignore_errors=True)
        raise

    return {
        "ok": True,
        "pet_id": pet_id,
        "display_name": display_name,
        "pack_dir": str(out_dir),
        "confidence": rig["auto_confidence"],
        "tail_side": rig["tail_side"],
        "source_mode": rig["source_mode"],
    }
