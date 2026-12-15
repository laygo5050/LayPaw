"""Prepare normalized Stage 2 base poses (S/W/Z) and build Stage 2 comparison deliverables."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys

import numpy as np
from PIL import Image, ImageDraw

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from build_stage1_review import (  # noqa: E402
    DARK_BG,
    LIGHT_BG,
    _fit_studio_background,
    _load_font,
    composite_wallpaper,
    matte_studio_grey,
)

ROOT = Path(__file__).resolve().parents[2]
STAGE1_R2_CAND = ROOT / "build" / "cats_v1" / "stage1_round2" / "candidates"
STAGE2_ROOT = ROOT / "build" / "cats_v1" / "stage2"

CANVAS_W = 1344
CANVAS_H = 756
GROUND_Y = int(round(CANVAS_H * 0.84))  # 635 px from top
TARGET_S_HEIGHT_FRAC = 0.585

CATS = [
    ("british_blue", "英短蓝猫（B14 定稿）", "B14.png"),
    ("ragdoll", "布偶猫（R13 定稿）", "R13.png"),
    ("orange_tabby", "橘猫（O9 定稿）", "O9.png"),
]
POSES = [
    ("S", "S · 坐姿"),
    ("W", "W · 站姿朝右"),
    ("Z", "Z · 揣手睡"),
]


def measure_fg_bbox(rgb_im: Image.Image) -> tuple[int, int, int, int]:
    """Return foreground bounding box (x0, y0, x1, y1) in rgb_im's pixel coordinates."""
    matted = matte_studio_grey(rgb_im, max_width=rgb_im.width)
    arr = np.asarray(matted)
    ys, xs = np.where(arr[:, :, 3] > 24)
    if ys.size < 32:
        raise ValueError("Empty foreground mask")
    return int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1


def place_with_seamless_bg(
    src_im: Image.Image,
    scale: float,
    target_cx: int,
    target_bottom_y: int,
    out_w: int = CANVAS_W,
    out_h: int = CANVAS_H,
) -> Image.Image:
    """Scale/shift a studio photo onto out_w x out_h, blending smoothly around the subject."""
    from PIL import ImageFilter

    src_work = src_im.convert("RGB")
    if src_work.size != (out_w, out_h):
        src_work = src_work.resize((out_w, out_h), Image.Resampling.LANCZOS)

    src_arr = np.asarray(src_work, dtype=np.float32)
    bg_fit, _ = _fit_studio_background(src_arr)
    matted_src = matte_studio_grey(src_work, max_width=out_w)
    m_arr = np.asarray(matted_src)
    ys, xs = np.where(m_arr[:, :, 3] > 24)
    if ys.size < 32:
        raise ValueError("Empty foreground mask")
    x0, y0, x1, y1 = int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1

    # Preserve cat silhouette + natural contact shadow just beneath paws, fade smoothly elsewhere
    fg_u8 = (m_arr[:, :, 3] > 24).astype(np.uint8) * 255
    fg_im = Image.fromarray(fg_u8, mode="L")
    draw_sh = ImageDraw.Draw(fg_im)
    pad_sh_x = max(12, int((x1 - x0) * 0.08))
    draw_sh.ellipse([x0 - pad_sh_x, y1 - 24, x1 + pad_sh_x, min(out_h - 1, y1 + 18)], fill=255)
    dilated = fg_im.filter(ImageFilter.MaxFilter(29)).filter(ImageFilter.GaussianBlur(radius=22))
    fg_keep = np.asarray(dilated, dtype=np.float32) / 255.0

    new_w = max(1, int(round(out_w * scale)))
    new_h = max(1, int(round(out_h * scale)))
    scaled = src_work.resize((new_w, new_h), Image.Resampling.LANCZOS)
    scaled_arr = np.asarray(scaled, dtype=np.float32)
    keep_s = np.asarray(
        Image.fromarray(np.clip(fg_keep * 255.0, 0, 255).astype(np.uint8), mode="L").resize(
            (new_w, new_h), Image.Resampling.BILINEAR
        ),
        dtype=np.float32,
    ) / 255.0

    # Also match scaled background mean luminance to bg_fit around the dilated halo for seamless blend
    bg_fit_s = np.asarray(
        Image.fromarray(np.clip(bg_fit, 0, 255).astype(np.uint8), mode="RGB").resize(
            (new_w, new_h), Image.Resampling.BILINEAR
        ),
        dtype=np.float32,
    )
    fg_cx_s = ((x0 + x1) * 0.5) * scale
    fg_bot_s = y1 * scale
    dx = int(round(target_cx - fg_cx_s))
    dy = int(round(target_bottom_y - fg_bot_s))

    # Shift bg_fit cleanly when scale == 1.0 by sampling bg_fit at destination coordinates
    edge_yy = np.arange(new_h, dtype=np.float32)[:, None]
    edge_xx = np.arange(new_w, dtype=np.float32)[None, :]
    edge_dist = np.minimum(
        np.minimum(edge_xx, (new_w - 1) - edge_xx),
        np.minimum(edge_yy, (new_h - 1) - edge_yy),
    )
    edge_fade = np.clip(edge_dist / 24.0, 0.0, 1.0)
    patch_alpha = np.minimum(edge_fade, keep_s)

    # Color-correct outer studio floor to target bg_fit so even subtle brightness shifts disappear
    canvas = bg_fit.copy()
    if scale < 0.98:
        # Use uniform studio background matching the immediate surroundings of the cat
        halo = (keep_s > 0.05) & (keep_s < 0.35)
        if np.any(halo):
            target_bg_mean = np.median(scaled_arr[halo], axis=0)
            canvas[:, :, :] = target_bg_mean[None, None, :]

    dst_x0 = max(0, dx)
    dst_y0 = max(0, dy)
    dst_x1 = min(out_w, dx + new_w)
    dst_y1 = min(out_h, dy + new_h)

    if dst_x1 > dst_x0 and dst_y1 > dst_y0:
        src_x0 = dst_x0 - dx
        src_y0 = dst_y0 - dy
        src_x1 = src_x0 + (dst_x1 - dst_x0)
        src_y1 = src_y0 + (dst_y1 - dst_y0)

        a = patch_alpha[src_y0:src_y1, src_x0:src_x1, None]
        patch_rgb = scaled_arr[src_y0:src_y1, src_x0:src_x1, :]
        canvas[dst_y0:dst_y1, dst_x0:dst_x1, :] = a * patch_rgb + (1.0 - a) * canvas[dst_y0:dst_y1, dst_x0:dst_x1, :]

    return Image.fromarray(np.clip(canvas + 0.5, 0, 255).astype(np.uint8), mode="RGB")


def prepare_s_poses() -> None:
    """Normalize B14, R13, O9 into consistent 1344x756 S.png base poses."""
    for cat_id, _title, fname in CATS:
        src_path = STAGE1_R2_CAND / fname
        if not src_path.exists():
            raise FileNotFoundError(f"Missing Stage 1 selection: {src_path}")
        cat_dir = STAGE2_ROOT / cat_id
        (cat_dir / "raw").mkdir(parents=True, exist_ok=True)
        with Image.open(src_path) as im:
            work = im.convert("RGB").resize((CANVAS_W, CANVAS_H), Image.Resampling.LANCZOS)
        x0, y0, x1, y1 = measure_fg_bbox(work)
        h_frac = (y1 - y0) / CANVAS_H
        scale = (TARGET_S_HEIGHT_FRAC / h_frac) if abs(h_frac - TARGET_S_HEIGHT_FRAC) > 0.04 else 1.0
        out_im = place_with_seamless_bg(work, scale=scale, target_cx=CANVAS_W // 2, target_bottom_y=GROUND_Y)
        out_path = cat_dir / "S.png"
        out_im.save(out_path, format="PNG")
        nx0, ny0, nx1, ny1 = measure_fg_bbox(out_im)
        print(
            f"PREPARED_S  {cat_id}: scale={scale:.3f} h_frac={(ny1-ny0)/CANVAS_H:.3f} "
            f"bot_frac={ny1/CANVAS_H:.3f} cx_frac={((nx0+nx1)/2)/CANVAS_W:.3f}"
        )


def align_cat_poses(cat_id: str) -> dict[str, dict[str, object]]:
    """Align S, W, Z for one cat onto the exact same floor line and relative scale."""
    cat_dir = STAGE2_ROOT / cat_id
    bboxes: dict[str, tuple[int, int, int, int]] = {}
    raw_imgs: dict[str, Image.Image] = {}
    for pose, _label in POSES:
        p = cat_dir / f"{pose}.png"
        if not p.exists():
            raise FileNotFoundError(f"Missing pose image: {p}")
        im = Image.open(p).convert("RGB").resize((CANVAS_W, CANVAS_H), Image.Resampling.LANCZOS)
        raw_imgs[pose] = im
        bboxes[pose] = measure_fg_bbox(im)

    s_h = bboxes["S"][3] - bboxes["S"][1]
    aligned_imgs: dict[str, Image.Image] = {}
    stats: dict[str, dict[str, object]] = {}

    for pose, _label in POSES:
        x0, y0, x1, y1 = bboxes[pose]
        h_cur = y1 - y0
        scale = 1.0
        if pose == "W":
            ratio = h_cur / s_h
            if ratio < 0.80 or ratio > 1.05:
                scale = (0.93 * s_h) / h_cur
        elif pose == "Z":
            ratio = h_cur / s_h
            if ratio < 0.56 or ratio > 0.72:
                scale = (0.64 * s_h) / h_cur

        aligned = place_with_seamless_bg(
            raw_imgs[pose],
            scale=scale,
            target_cx=CANVAS_W // 2,
            target_bottom_y=GROUND_Y,
        )
        aligned_path = cat_dir / f"{pose}_aligned.png"
        aligned.save(aligned_path, format="PNG")
        aligned_imgs[pose] = aligned
        ax0, ay0, ax1, ay1 = measure_fg_bbox(aligned)
        stats[pose] = {
            "scale_applied": round(scale, 3),
            "bbox": [ax0, ay0, ax1, ay1],
            "h_frac": round((ay1 - ay0) / CANVAS_H, 3),
            "bot_frac": round(ay1 / CANVAS_H, 3),
        }

    return stats


def _render_unified_cutout(
    rgba: Image.Image,
    bbox: tuple[int, int, int, int],
    scale: float,
    target_size: int = 256,
    ground_y: int = 236,
) -> Image.Image:
    """Crop foreground bbox and scale by shared per-cat scale onto 256x256 grounded at ground_y."""
    arr = np.asarray(rgba.convert("RGBA"), dtype=np.float32)
    x0, y0, x1, y1 = bbox
    bw = max(1, x1 - x0)
    bh = max(1, y1 - y0)
    new_w = max(1, int(round(bw * scale)))
    new_h = max(1, int(round(bh * scale)))
    paste_x = (target_size - new_w) // 2
    paste_y = ground_y - new_h

    a = arr[:, :, 3:4] / 255.0
    premul = np.concatenate([arr[:, :, :3] * a, arr[:, :, 3:4]], axis=-1)
    premul_im = Image.fromarray(np.clip(premul + 0.5, 0, 255).astype(np.uint8), mode="RGBA")
    resized = premul_im.crop((x0, y0, x1, y1)).resize((new_w, new_h), Image.Resampling.LANCZOS)

    canvas = Image.new("RGBA", (target_size, target_size), (0, 0, 0, 0))
    canvas.paste(resized, (paste_x, paste_y))

    res_arr = np.asarray(canvas, dtype=np.float32)
    ra = np.maximum(res_arr[:, :, 3:4] / 255.0, 1e-4)
    straight_rgb = np.where(res_arr[:, :, 3:4] > 0.5, np.clip(res_arr[:, :, :3] / ra, 0, 255), 0.0)
    out = np.concatenate([straight_rgb, res_arr[:, :, 3:4]], axis=-1)
    return Image.fromarray(np.clip(out + 0.5, 0, 255).astype(np.uint8), mode="RGBA")


def build_stage2_review(meta: dict[str, object]) -> None:
    review_dir = STAGE2_ROOT / "review"
    full_dir = review_dir / "assets" / "full"
    dark_dir = review_dir / "assets" / "dark_256"
    light_dir = review_dir / "assets" / "light_256"
    cutout_dir = review_dir / "assets" / "cutout_256"
    for d in (full_dir, dark_dir, light_dir, cutout_dir):
        d.mkdir(parents=True, exist_ok=True)

    font_lg = _load_font(22)
    font_md = _load_font(16)
    all_stats: dict[str, object] = {}

    sections_html = []
    for cat_id, cat_title, _fname in CATS:
        stats = align_cat_poses(cat_id)
        all_stats[cat_id] = stats

        mattes: dict[str, Image.Image] = {}
        bboxes: dict[str, tuple[int, int, int, int]] = {}
        for pose, _label in POSES:
            aligned_path = STAGE2_ROOT / cat_id / f"{pose}_aligned.png"
            with Image.open(aligned_path) as im:
                rgb_im = im.convert("RGB")
                rgb_im.save(full_dir / f"{cat_id}_{pose}.jpg", format="JPEG", quality=92)
                m = matte_studio_grey(rgb_im, max_width=rgb_im.width)
            arr = np.asarray(m)
            ys, xs = np.where(arr[:, :, 3] > 24)
            bboxes[pose] = (int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1)
            mattes[pose] = m

        max_bw = max(b[2] - b[0] for b in bboxes.values())
        max_bh = max(b[3] - b[1] for b in bboxes.values())
        shared_scale = min((256 * 0.84) / max_bw, (256 * 0.82) / max_bh)

        for pose, _label in POSES:
            cutout = _render_unified_cutout(mattes[pose], bboxes[pose], shared_scale)
            cutout.save(cutout_dir / f"{cat_id}_{pose}.png", format="PNG")
            composite_wallpaper(cutout, DARK_BG).save(dark_dir / f"{cat_id}_{pose}.png", format="PNG")
            composite_wallpaper(cutout, LIGHT_BG).save(light_dir / f"{cat_id}_{pose}.png", format="PNG")

        # Build side-by-side comparison PNG for this cat
        card_w = 540
        card_h = 626
        pad = 18
        header_h = 52
        sheet_w = pad + 3 * (card_w + pad)
        sheet_h = header_h + card_h + pad
        sheet = Image.new("RGB", (sheet_w, sheet_h), (24, 26, 32))
        draw = ImageDraw.Draw(sheet)
        draw.text((pad, 14), f"{cat_title} · 第二阶段三姿势并排对比（含统一地面参考线）", fill=(240, 242, 246), font=font_lg)

        cards_html = []
        for idx, (pose, pose_label) in enumerate(POSES):
            x = pad + idx * (card_w + pad)
            y = header_h
            draw.rounded_rectangle([x, y, x + card_w, y + card_h], radius=10, fill=(36, 39, 48), outline=(64, 70, 84))
            draw.text((x + 14, y + 10), pose_label, fill=(255, 212, 128), font=font_lg)

            with Image.open(full_dir / f"{cat_id}_{pose}.jpg") as full_im:
                thumb = full_im.convert("RGB").resize((512, 288), Image.Resampling.LANCZOS)
            tx = x + (card_w - 512) // 2
            ty = y + 44
            sheet.paste(thumb, (tx, ty))
            gy = ty + int(round(288 * (GROUND_Y / CANVAS_H)))
            for gx in range(tx, tx + 512, 14):
                draw.line([(gx, gy), (min(tx + 512, gx + 7), gy)], fill=(255, 168, 60), width=1)

            with Image.open(dark_dir / f"{cat_id}_{pose}.png") as dk:
                dk_im = dk.convert("RGB").resize((240, 240), Image.Resampling.LANCZOS)
            with Image.open(light_dir / f"{cat_id}_{pose}.png") as lt:
                lt_im = lt.convert("RGB").resize((240, 240), Image.Resampling.LANCZOS)
            px_d = x + 22
            px_l = x + card_w - 22 - 240
            py_c = y + 346
            sheet.paste(dk_im, (px_d, py_c))
            sheet.paste(lt_im, (px_l, py_c))
            draw.text((px_d, py_c + 244), "256px · #1e2128", fill=(170, 178, 192), font=font_md)
            draw.text((px_l, py_c + 244), "256px · #f4f1eb", fill=(170, 178, 192), font=font_md)

            cards_html.append(
                f"""
          <article class="card">
            <div class="card-head">
              <span class="badge">{pose_label}</span>
              <span class="hint">占高 {int(round(stats[pose]['h_frac'] * 100))}% · 点击大图放大</span>
            </div>
            <button class="full-btn" type="button" onclick="openZoom('./assets/full/{cat_id}_{pose}.jpg', '{cat_title} · {pose_label}')">
              <div class="frame-wrap">
                <img class="full-img" src="./assets/full/{cat_id}_{pose}.jpg" alt="{cat_id} {pose}" />
                <div class="ground-line"></div>
              </div>
            </button>
            <div class="cutouts">
              <figure class="swatch">
                <img src="./assets/dark_256/{cat_id}_{pose}.png" width="256" height="256" alt="{cat_id}_{pose} dark" />
                <figcaption>256px · 深色 #1e2128</figcaption>
              </figure>
              <figure class="swatch">
                <img src="./assets/light_256/{cat_id}_{pose}.png" width="256" height="256" alt="{cat_id}_{pose} light" />
                <figcaption>256px · 浅色 #f4f1eb</figcaption>
              </figure>
            </div>
          </article>"""
            )

        sheet.save(review_dir / f"compare_{cat_id}.png", format="PNG")
        sections_html.append(
            f"""
      <section class="cat-section" id="cat-{cat_id}">
        <div class="section-head">
          <h2>{cat_title} · 坐姿 S / 站姿 W / 揣手睡 Z</h2>
          <span class="scroll-tip">统一比例 & 脚底水平线</span>
        </div>
        <div class="cat-row">{''.join(cards_html)}</div>
      </section>"""
        )

    (STAGE2_ROOT / "alignment_stats.json").write_text(
        json.dumps(all_stats, indent=2, ensure_ascii=False), encoding="utf-8"
    )

    html = f"""<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>LayPaw V1 第二阶段 · 三只代表猫基础姿势（S / W / Z）对比</title>
  <style>
    :root {{
      --bg: #111318; --panel: #191c23; --card: #20242d;
      --border: #313746; --text: #eef1f6; --muted: #9aa3b2; --accent: #f2b84b;
    }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; padding: 24px; background: var(--bg); color: var(--text); font-family: "Microsoft YaHei UI", "Segoe UI", sans-serif; }}
    header {{ display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 16px; padding: 18px 22px; background: var(--panel); border: 1px solid var(--border); border-radius: 14px; margin-bottom: 24px; }}
    h1 {{ margin: 0 0 6px; font-size: 22px; }}
    .meta {{ color: var(--muted); font-size: 13px; margin: 0; }}
    .toggle-btn {{ background: #2b3140; color: var(--text); border: 1px solid var(--border); border-radius: 8px; padding: 8px 14px; cursor: pointer; font-size: 13px; }}
    .cat-section {{ background: var(--panel); border: 1px solid var(--border); border-radius: 14px; padding: 18px 20px; margin-bottom: 24px; }}
    .section-head {{ display: flex; justify-content: space-between; align-items: baseline; margin-bottom: 14px; }}
    .section-head h2 {{ margin: 0; font-size: 19px; color: var(--accent); }}
    .scroll-tip {{ font-size: 12px; color: var(--muted); }}
    .cat-row {{ display: grid; grid-template-columns: repeat(3, minmax(460px, 1fr)); gap: 16px; overflow-x: auto; }}
    .card {{ background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 12px; }}
    .card-head {{ display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px; }}
    .badge {{ background: var(--accent); color: #16181d; font-weight: 700; font-size: 14px; padding: 2px 10px; border-radius: 999px; }}
    .hint {{ font-size: 12px; color: var(--muted); }}
    .full-btn {{ display: block; width: 100%; padding: 0; border: 0; background: transparent; cursor: zoom-in; }}
    .frame-wrap {{ position: relative; border-radius: 8px; overflow: hidden; }}
    .full-img {{ display: block; width: 100%; aspect-ratio: 16 / 9; object-fit: cover; }}
    .ground-line {{ position: absolute; left: 0; right: 0; top: 84%; border-top: 1.5px dashed rgba(255, 168, 60, 0.85); pointer-events: none; }}
    body.hide-line .ground-line {{ display: none; }}
    .cutouts {{ display: flex; gap: 10px; margin-top: 10px; justify-content: space-between; }}
    .swatch {{ margin: 0; width: 256px; text-align: center; }}
    .swatch img {{ display: block; width: 256px; height: 256px; border-radius: 8px; border: 1px solid var(--border); }}
    .swatch figcaption {{ margin-top: 5px; font-size: 12px; color: var(--muted); }}
    .modal {{ display: none; position: fixed; inset: 0; background: rgba(8, 10, 14, 0.9); z-index: 999; align-items: center; justify-content: center; flex-direction: column; padding: 24px; }}
    .modal.open {{ display: flex; }}
    .modal img {{ max-width: 94vw; max-height: 86vh; border-radius: 10px; }}
    .modal-caption {{ margin-top: 10px; font-size: 16px; font-weight: 600; color: var(--accent); }}
  </style>
</head>
<body>
  <header>
    <div>
      <h1>LayPaw 第一版代表猫 · 第二阶段基础姿势（S / W / Z）对比页</h1>
      <p class="meta">模型：{meta.get('model', 'Nano Banana')} · Flow 实耗：{meta.get('flow_credits_used', 0)} 点 · 重试：{meta.get('retries', 0)} 次 · Colab：{meta.get('colab_ccu', 0)} CCU · 下方 256px 图按同猫统一缩放比例对齐地面线</p>
    </div>
    <button class="toggle-btn" type="button" onclick="document.body.classList.toggle('hide-line')">显示/隐藏 脚底水平参考线</button>
  </header>
  {''.join(sections_html)}
  <div class="modal" id="zoomModal" onclick="this.classList.remove('open')">
    <img id="zoomImg" src="" alt="" />
    <div class="modal-caption" id="zoomCaption"></div>
  </div>
  <script>
    function openZoom(src, label) {{
      document.getElementById('zoomImg').src = src;
      document.getElementById('zoomCaption').textContent = label + ' · 点击任意处关闭';
      document.getElementById('zoomModal').classList.add('open');
    }}
  </script>
</body>
</html>
"""
    (review_dir / "index.html").write_text(html, encoding="utf-8")
    print(f"STAGE2_REVIEW_OK  html={review_dir / 'index.html'}")


def main() -> int:
    parser = argparse.ArgumentParser(description="Prepare and review Stage 2 S/W/Z base poses.")
    parser.add_argument("--prepare-s", action="store_true", help="Normalize Stage 1 winners into S.png.")
    parser.add_argument("--meta-json", type=Path, default=None)
    args = parser.parse_args()

    if args.prepare_s:
        prepare_s_poses()
        return 0

    meta: dict[str, object] = {
        "model": "内置 Nano Banana (参考图编辑)",
        "flow_credits_used": 0,
        "retries": 0,
        "colab_ccu": 0,
    }
    if args.meta_json and args.meta_json.exists():
        meta.update(json.loads(args.meta_json.read_text(encoding="utf-8")))
    build_stage2_review(meta)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
