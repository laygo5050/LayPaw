"""Build Stage 1 candidate review assets, 256px dark/light wallpaper cutouts, and review HTML."""

from __future__ import annotations

import argparse
from collections import deque
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont


ROOT = Path(__file__).resolve().parents[2]
DEFAULT_CANDIDATES_DIR = ROOT / "build" / "cats_v1" / "stage1" / "candidates"
DEFAULT_REVIEW_DIR = ROOT / "build" / "cats_v1" / "review"

DARK_BG = (0x1E, 0x21, 0x28)
LIGHT_BG = (0xF4, 0xF1, 0xEB)

CAT_GROUPS = [
    ("B", "英短蓝猫（B1–B8）", "纯蓝灰无白毛 · 厚绒毛 · 圆脸 · 橘铜色大圆眼", [f"B{i}" for i in range(1, 9)]),
    ("R", "布偶猫（R1–R8）", "海豹重点色加白手套 · 深蓝眼 · 长顺毛 · 温柔表情", [f"R{i}" for i in range(1, 9)]),
    ("O", "橘猫（O1–O8）", "橘色虎斑 · 下巴胸口浅色 · 琥珀色眼 · 胖圆脸", [f"O{i}" for i in range(1, 9)]),
]


def _fit_studio_background(rgb: np.ndarray) -> tuple[np.ndarray, float]:
    """Fit a smooth 2D quadratic RGB model to the outer studio background ring."""
    h, w, _ = rgb.shape
    ring_mask = np.zeros((h, w), dtype=bool)
    m_y = max(8, int(round(h * 0.05)))
    m_x = max(8, int(round(w * 0.05)))
    ring_mask[:m_y, :] = True
    ring_mask[-m_y:, :] = True
    ring_mask[:, :m_x] = True
    ring_mask[:, -m_x:] = True

    ys, xs = np.where(ring_mask)
    xn = (xs / max(1, w - 1)) * 2.0 - 1.0
    yn = (ys / max(1, h - 1)) * 2.0 - 1.0
    design = np.stack([np.ones_like(xn), xn, yn, xn * xn, xn * yn, yn * yn], axis=1)
    samples = rgb[ys, xs, :]

    coeffs, _, _, _ = np.linalg.lstsq(design, samples, rcond=None)
    pred_ring = design @ coeffs
    res = np.linalg.norm(samples - pred_ring, axis=1)
    inliers = res <= max(14.0, float(np.percentile(res, 85)) * 1.5)
    if np.sum(inliers) >= 32:
        coeffs, _, _, _ = np.linalg.lstsq(design[inliers], samples[inliers], rcond=None)
        res_in = np.linalg.norm(samples[inliers] - design[inliers] @ coeffs, axis=1)
        bg_spread = float(np.percentile(res_in, 90))
    else:
        bg_spread = float(np.percentile(res, 90))

    gx = (np.arange(w, dtype=np.float32) / max(1, w - 1)) * 2.0 - 1.0
    gy = (np.arange(h, dtype=np.float32) / max(1, h - 1)) * 2.0 - 1.0
    xx, yy = np.meshgrid(gx, gy)
    full_design = np.stack(
        [np.ones_like(xx), xx, yy, xx * xx, xx * yy, yy * yy], axis=-1
    ).reshape(-1, 6)
    bg_fit = (full_design @ coeffs).reshape(h, w, 3)
    bg_fit = np.clip(bg_fit, 0.0, 255.0).astype(np.float32)
    return bg_fit, bg_spread


def _filter_foreground_components(fg_mask: np.ndarray) -> np.ndarray:
    """Keep largest foreground component and significant parts (>= 1% of main area)."""
    h, w = fg_mask.shape
    labels = np.zeros((h, w), dtype=np.int32)
    areas: list[int] = [0]
    cur_label = 0
    for sy in range(h):
        for sx in range(w):
            if fg_mask[sy, sx] and labels[sy, sx] == 0:
                cur_label += 1
                q: deque[tuple[int, int]] = deque([(sy, sx)])
                labels[sy, sx] = cur_label
                area = 0
                while q:
                    cy, cx = q.popleft()
                    area += 1
                    for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
                        if 0 <= ny < h and 0 <= nx < w and fg_mask[ny, nx] and labels[ny, nx] == 0:
                            labels[ny, nx] = cur_label
                            q.append((ny, nx))
                areas.append(area)

    if cur_label == 0:
        return fg_mask
    main_area = max(areas[1:])
    keep = np.zeros(cur_label + 1, dtype=bool)
    min_keep = max(32, int(main_area * 0.01))
    for idx in range(1, cur_label + 1):
        if areas[idx] >= min_keep:
            keep[idx] = True
    return keep[labels]


def matte_studio_grey(img: Image.Image, max_width: int = 1024) -> Image.Image:
    """Simple studio-grey matting using 2D background fit, chroma guard, and border BFS."""
    rgb_im = img.convert("RGB")
    if rgb_im.width > max_width:
        new_h = max(1, int(round(rgb_im.height * (max_width / rgb_im.width))))
        rgb_im = rgb_im.resize((max_width, new_h), Image.Resampling.LANCZOS)

    rgb = np.asarray(rgb_im, dtype=np.float32)
    h, w, _ = rgb.shape
    bg_fit, bg_spread = _fit_studio_background(rgb)

    diff = rgb - bg_fit
    dist_bg = np.linalg.norm(diff, axis=2)

    chroma_bg = np.stack([bg_fit[:, :, 0] - bg_fit[:, :, 1], bg_fit[:, :, 1] - bg_fit[:, :, 2]], axis=2)
    chroma_px = np.stack([rgb[:, :, 0] - rgb[:, :, 1], rgb[:, :, 1] - rgb[:, :, 2]], axis=2)
    chroma_dev = np.linalg.norm(chroma_px - chroma_bg, axis=2)
    intrinsic_sat = np.linalg.norm(chroma_px, axis=2)

    lum_f = 0.299 * rgb[:, :, 0] + 0.587 * rgb[:, :, 1] + 0.114 * rgb[:, :, 2]
    bg_lum = 0.299 * bg_fit[:, :, 0] + 0.587 * bg_fit[:, :, 1] + 0.114 * bg_fit[:, :, 2]
    lum_im = Image.fromarray(np.clip(lum_f + 0.5, 0, 255).astype(np.uint8), mode="L")
    l_max = np.asarray(lum_im.filter(ImageFilter.MaxFilter(3)), dtype=np.float32)
    l_min = np.asarray(lum_im.filter(ImageFilter.MinFilter(3)), dtype=np.float32)
    local_range = l_max - l_min

    dist_thresh = max(14.5, min(27.0, bg_spread * 2.1 + 9.5))
    bg_candidate = (
        (
            (dist_bg <= dist_thresh)
            & (chroma_dev <= 9.8)
            & (local_range <= 14.0)
            & (lum_f <= bg_lum + 22.0)
        )
        | (
            (dist_bg <= 48.0)
            & (chroma_dev <= 10.0)
            & (intrinsic_sat <= 8.0)
            & (local_range <= 7.0)
            & (lum_f <= bg_lum + 36.0)
        )
    )
    yy = np.arange(h, dtype=np.float32)[:, None]
    floor_zone = yy >= (h * 0.66)
    shadow_candidate = (
        floor_zone
        & (lum_f <= bg_lum + 3.0)
        & (lum_f >= 62.0)
        & (dist_bg <= 145.0)
        & (np.minimum(chroma_dev, intrinsic_sat) <= 9.5)
        & (local_range <= 11.5)
    )

    visited = np.zeros((h, w), dtype=bool)
    q: deque[tuple[int, int]] = deque()
    for x in range(w):
        for y in (0, h - 1):
            if (bg_candidate[y, x] or dist_bg[y, x] <= dist_thresh * 1.4) and not visited[y, x]:
                visited[y, x] = True
                q.append((y, x))
    for y in range(h):
        for x in (0, w - 1):
            if (bg_candidate[y, x] or dist_bg[y, x] <= dist_thresh * 1.4) and not visited[y, x]:
                visited[y, x] = True
                q.append((y, x))

    while q:
        cy, cx = q.popleft()
        c_rgb = rgb[cy, cx]
        for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
            if 0 <= ny < h and 0 <= nx < w and not visited[ny, nx]:
                if bg_candidate[ny, nx]:
                    visited[ny, nx] = True
                    q.append((ny, nx))
                elif shadow_candidate[ny, nx]:
                    step_d = float(np.linalg.norm(rgb[ny, nx] - c_rgb))
                    if step_d < 9.5:
                        visited[ny, nx] = True
                        q.append((ny, nx))

    fg_bool = _filter_foreground_components(~visited)
    fg_u8 = (fg_bool.astype(np.uint8)) * 255
    mask_im = Image.fromarray(fg_u8, mode="L")
    interior = np.asarray(mask_im.filter(ImageFilter.MinFilter(3)), dtype=np.uint8) > 128
    soft_alpha = np.asarray(mask_im.filter(ImageFilter.GaussianBlur(radius=1.0)), dtype=np.float32)
    soft_alpha = np.where(interior, 255.0, soft_alpha)
    soft_alpha = np.where(soft_alpha < 14.0, 0.0, soft_alpha)

    # Decontaminate semi-transparent edge pixels against the studio background model
    a = soft_alpha[:, :, None] / 255.0
    edge_band = (a > 0.05) & (a < 0.98)
    unmixed = (rgb - (1.0 - a) * bg_fit) / np.maximum(a, 0.30)
    clean_rgb = np.where(edge_band, np.clip(unmixed, 0.0, 255.0), rgb)
    clean_rgb = np.where(soft_alpha[:, :, None] <= 0.0, 0.0, clean_rgb)

    rgba = np.concatenate([clean_rgb, soft_alpha[:, :, None]], axis=-1)
    return Image.fromarray(np.clip(rgba + 0.5, 0, 255).astype(np.uint8), mode="RGBA")


def normalize_cutout_256(rgba: Image.Image, target_size: int = 256) -> Image.Image:
    """Tightly crop cutout and render premultiplied-Lanczos onto a 256x256 transparent canvas."""
    arr = np.asarray(rgba.convert("RGBA"), dtype=np.float32)
    ys, xs = np.where(arr[:, :, 3] > 24.0)
    if ys.size < 32:
        raise ValueError("Foreground silhouette empty after matting")

    x0, y0, x1, y1 = int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1
    bw = max(1, x1 - x0)
    bh = max(1, y1 - y0)

    usable_w = target_size * 0.84
    usable_h = target_size * 0.82
    scale = min(usable_w / bw, usable_h / bh)
    new_w = max(1, int(round(bw * scale)))
    new_h = max(1, int(round(bh * scale)))
    paste_x = (target_size - new_w) // 2
    paste_y = int(round(target_size * 0.925)) - new_h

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


def composite_wallpaper(cutout: Image.Image, bg_rgb: tuple[int, int, int]) -> Image.Image:
    """Composite a 256x256 transparent cutout over a solid RGB wallpaper color."""
    bg = Image.new("RGBA", cutout.size, (*bg_rgb, 255))
    return Image.alpha_composite(bg, cutout).convert("RGB")


def _load_font(size: int) -> ImageFont.ImageFont:
    for path in (
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ):
        if Path(path).exists():
            try:
                return ImageFont.truetype(path, size=size)
            except OSError:
                pass
    return ImageFont.load_default()


def build_inspect_sheet(
    group_title: str,
    ids: list[str],
    full_dir: Path,
    dark_dir: Path,
    light_dir: Path,
    out_path: Path,
    labels: dict[str, str] | None = None,
) -> None:
    """Create a 4x2 inspection sheet showing each candidate's 16:9 original + 256px dark/light cutouts."""
    cols = 4
    rows = max(1, (len(ids) + cols - 1) // cols)
    card_w = 528
    card_h = 468
    pad = 16
    header_h = 48
    sheet_w = pad + cols * (card_w + pad)
    sheet_h = header_h + rows * (card_h + pad) + pad

    sheet = Image.new("RGB", (sheet_w, sheet_h), (24, 26, 32))
    draw = ImageDraw.Draw(sheet)
    font_lg = _load_font(22)
    font_md = _load_font(16)
    draw.text((pad, 12), group_title, fill=(240, 242, 246), font=font_lg)

    for idx, cid in enumerate(ids):
        r = idx // cols
        c = idx % cols
        x = pad + c * (card_w + pad)
        y = header_h + r * (card_h + pad)

        draw.rounded_rectangle([x, y, x + card_w, y + card_h], radius=10, fill=(36, 39, 48), outline=(64, 70, 84))
        heading = f"{cid} · {labels[cid]}" if labels and cid in labels else cid
        draw.text((x + 12, y + 8), heading, fill=(255, 212, 128), font=font_lg)

        with Image.open(full_dir / f"{cid}.jpg") as orig:
            orig_thumb = orig.convert("RGB").resize((368, 207), Image.Resampling.LANCZOS)
        sheet.paste(orig_thumb, (x + (card_w - 368) // 2, y + 38))

        with Image.open(dark_dir / f"{cid}.png") as dk:
            dk_im = dk.convert("RGB").resize((200, 200), Image.Resampling.LANCZOS)
        with Image.open(light_dir / f"{cid}.png") as lt:
            lt_im = lt.convert("RGB").resize((200, 200), Image.Resampling.LANCZOS)

        px_dark = x + 48
        px_light = x + card_w - 48 - 200
        py_cut = y + 256
        sheet.paste(dk_im, (px_dark, py_cut))
        sheet.paste(lt_im, (px_light, py_cut))
        draw.text((px_dark, py_cut + 202), "#1e2128", fill=(170, 178, 192), font=font_md)
        draw.text((px_light, py_cut + 202), "#f4f1eb", fill=(170, 178, 192), font=font_md)

    sheet.save(out_path, format="PNG")


def render_html(
    out_html: Path,
    meta: dict[str, object],
    groups: list[tuple[str, str, str, list[str]]] | None = None,
    labels: dict[str, str] | None = None,
    page_title: str = "LayPaw 第一版代表猫 · 第一阶段形象设计对比页",
) -> None:
    """Write offline review HTML with one horizontal row per cat, large 16:9 + 256px dark/light below."""
    active_groups = groups if groups is not None else CAT_GROUPS
    rows_html = []
    for code, title, traits, ids in active_groups:
        cards_html = []
        for cid in ids:
            badge_text = f"{cid} · {labels[cid]}" if labels and cid in labels else cid
            cards_html.append(
                f"""
          <article class="card" data-id="{cid}">
            <div class="card-head">
              <span class="badge">{badge_text}</span>
              <span class="hint">点击大图放大</span>
            </div>
            <button class="full-btn" type="button" onclick="openZoom('./assets/full/{cid}.jpg', '{cid}')">
              <img class="full-img" src="./assets/full/{cid}.jpg" alt="{cid} 原图" loading="lazy" />
            </button>
            <div class="cutouts">
              <figure class="swatch dark">
                <img src="./assets/dark_256/{cid}.png" width="256" height="256" alt="{cid} 深色壁纸 256px" />
                <figcaption>256px · 深色 #1e2128</figcaption>
              </figure>
              <figure class="swatch light">
                <img src="./assets/light_256/{cid}.png" width="256" height="256" alt="{cid} 浅色壁纸 256px" />
                <figcaption>256px · 浅色 #f4f1eb</figcaption>
              </figure>
            </div>
          </article>"""
            )
        rows_html.append(
            f"""
      <section class="cat-section" id="cat-{code}">
        <div class="section-head">
          <div>
            <h2>{title}</h2>
            <p class="traits">{traits}</p>
          </div>
          <span class="scroll-tip">左右滑动对比同排 8 张</span>
        </div>
        <div class="cat-row">
          {''.join(cards_html)}
        </div>
      </section>"""
        )

    model = meta.get("model", "Nano Banana 3")
    flow_used = meta.get("flow_credits_used", "0")
    flow_balance = meta.get("flow_credits_after", "-")
    retries = meta.get("retries", 0)
    colab_ccu = meta.get("colab_ccu", 0)

    html = f"""<!doctype html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>LayPaw V1 第一阶段候选图对比（英短 B1–B8 / 布偶 R1–R8 / 橘猫 O1–O8）</title>
  <style>
    :root {{
      --bg: #111318;
      --panel: #191c23;
      --card: #20242d;
      --border: #313746;
      --text: #eef1f6;
      --muted: #9aa3b2;
      --accent: #f2b84b;
    }}
    * {{ box-sizing: border-box; }}
    body {{
      margin: 0;
      padding: 24px;
      background: var(--bg);
      color: var(--text);
      font-family: "Microsoft YaHei UI", "Segoe UI", system-ui, sans-serif;
    }}
    header {{
      display: flex;
      flex-wrap: wrap;
      justify-content: space-between;
      align-items: center;
      gap: 16px;
      padding: 18px 22px;
      background: var(--panel);
      border: 1px solid var(--border);
      border-radius: 14px;
      margin-bottom: 24px;
    }}
    h1 {{ margin: 0 0 6px; font-size: 22px; }}
    .meta {{ color: var(--muted); font-size: 13px; margin: 0; }}
    .controls {{ display: flex; gap: 10px; align-items: center; }}
    .toggle-btn {{
      background: #2b3140;
      color: var(--text);
      border: 1px solid var(--border);
      border-radius: 8px;
      padding: 8px 14px;
      cursor: pointer;
      font-size: 13px;
    }}
    .toggle-btn:hover {{ border-color: var(--accent); }}
    .cat-section {{
      background: var(--panel);
      border: 1px solid var(--border);
      border-radius: 14px;
      padding: 18px 20px;
      margin-bottom: 24px;
    }}
    .section-head {{
      display: flex;
      justify-content: space-between;
      align-items: baseline;
      margin-bottom: 14px;
    }}
    .section-head h2 {{ margin: 0; font-size: 19px; color: var(--accent); }}
    .traits {{ margin: 4px 0 0; font-size: 13px; color: var(--muted); }}
    .scroll-tip {{ font-size: 12px; color: var(--muted); }}
    .cat-row {{
      display: flex;
      flex-direction: row;
      gap: 16px;
      overflow-x: auto;
      padding-bottom: 10px;
    }}
    body.wrap-grid .cat-row {{
      flex-wrap: wrap;
      overflow-x: visible;
    }}
    .card {{
      flex: 0 0 546px;
      background: var(--card);
      border: 1px solid var(--border);
      border-radius: 12px;
      padding: 12px;
    }}
    .card-head {{
      display: flex;
      justify-content: space-between;
      align-items: center;
      margin-bottom: 8px;
    }}
    .badge {{
      display: inline-block;
      background: var(--accent);
      color: #16181d;
      font-weight: 700;
      font-size: 14px;
      padding: 2px 10px;
      border-radius: 999px;
    }}
    .hint {{ font-size: 12px; color: var(--muted); }}
    .full-btn {{
      display: block;
      width: 100%;
      padding: 0;
      border: 0;
      background: transparent;
      cursor: zoom-in;
      border-radius: 8px;
      overflow: hidden;
    }}
    .full-img {{
      display: block;
      width: 100%;
      aspect-ratio: 16 / 9;
      object-fit: cover;
      border-radius: 8px;
    }}
    .cutouts {{
      display: flex;
      gap: 10px;
      margin-top: 10px;
      justify-content: space-between;
    }}
    .swatch {{
      margin: 0;
      width: 256px;
      text-align: center;
    }}
    .swatch img {{
      display: block;
      width: 256px;
      height: 256px;
      border-radius: 8px;
      border: 1px solid var(--border);
    }}
    .swatch figcaption {{
      margin-top: 5px;
      font-size: 12px;
      color: var(--muted);
    }}
    .modal {{
      display: none;
      position: fixed;
      inset: 0;
      background: rgba(8, 10, 14, 0.9);
      z-index: 999;
      align-items: center;
      justify-content: center;
      flex-direction: column;
      padding: 24px;
    }}
    .modal.open {{ display: flex; }}
    .modal img {{
      max-width: 94vw;
      max-height: 86vh;
      border-radius: 10px;
      box-shadow: 0 12px 48px rgba(0, 0, 0, 0.65);
    }}
    .modal-caption {{
      margin-top: 10px;
      font-size: 16px;
      font-weight: 600;
      color: var(--accent);
    }}
  </style>
</head>
<body>
  <header>
    <div>
      <h1>{page_title}</h1>
      <p class="meta">
        模型：{model} · Flow 实际消耗：{flow_used} 点（余 {flow_balance} 点） · 失败重来：{retries} 次 · Colab：{colab_ccu} CCU · 下方小图为简单抠图 256×256 实寸预览
      </p>
    </div>
    <div class="controls">
      <button class="toggle-btn" type="button" onclick="document.body.classList.toggle('wrap-grid')">切换：单行横滑 / 自动换行</button>
    </div>
  </header>
  {''.join(rows_html)}
  <div class="modal" id="zoomModal" onclick="this.classList.remove('open')">
    <img id="zoomImg" src="" alt="" />
    <div class="modal-caption" id="zoomCaption"></div>
  </div>
  <script>
    function openZoom(src, id) {{
      document.getElementById('zoomImg').src = src;
      document.getElementById('zoomCaption').textContent = id + ' · 点击任意处关闭';
      document.getElementById('zoomModal').classList.add('open');
    }}
  </script>
</body>
</html>
"""
    out_html.write_text(html, encoding="utf-8")


def build_all(candidates_dir: Path, review_dir: Path, meta: dict[str, object]) -> None:
    full_dir = review_dir / "assets" / "full"
    cutout_dir = review_dir / "assets" / "cutout_256"
    dark_dir = review_dir / "assets" / "dark_256"
    light_dir = review_dir / "assets" / "light_256"
    for d in (full_dir, cutout_dir, dark_dir, light_dir):
        d.mkdir(parents=True, exist_ok=True)

    for code, title, _traits, ids in CAT_GROUPS:
        for cid in ids:
            src = candidates_dir / f"{cid}.png"
            if not src.exists():
                raise FileNotFoundError(f"Missing candidate image: {src}")
            with Image.open(src) as im:
                rgb_im = im.convert("RGB")
                rgb_im.save(full_dir / f"{cid}.jpg", format="JPEG", quality=92)
                matted = matte_studio_grey(rgb_im)
                cutout_256 = normalize_cutout_256(matted, target_size=256)
                cutout_256.save(cutout_dir / f"{cid}.png", format="PNG")
                composite_wallpaper(cutout_256, DARK_BG).save(dark_dir / f"{cid}.png", format="PNG")
                composite_wallpaper(cutout_256, LIGHT_BG).save(light_dir / f"{cid}.png", format="PNG")

        build_inspect_sheet(
            group_title=title,
            ids=ids,
            full_dir=full_dir,
            dark_dir=dark_dir,
            light_dir=light_dir,
            out_path=review_dir / f"inspect_{code}.png",
        )

    render_html(review_dir / "index.html", meta)


def _export_candidate_assets(
    sources: dict[str, Path],
    review_dir: Path,
) -> tuple[Path, Path, Path]:
    """Process each candidate image into full JPG + 256px cutout/dark/light PNGs."""
    full_dir = review_dir / "assets" / "full"
    cutout_dir = review_dir / "assets" / "cutout_256"
    dark_dir = review_dir / "assets" / "dark_256"
    light_dir = review_dir / "assets" / "light_256"
    for d in (full_dir, cutout_dir, dark_dir, light_dir):
        d.mkdir(parents=True, exist_ok=True)

    for cid, src in sources.items():
        if not src.exists():
            raise FileNotFoundError(f"Missing candidate image: {src}")
        with Image.open(src) as im:
            rgb_im = im.convert("RGB")
            rgb_im.save(full_dir / f"{cid}.jpg", format="JPEG", quality=92)
            matted = matte_studio_grey(rgb_im)
            cutout_256 = normalize_cutout_256(matted, target_size=256)
            cutout_256.save(cutout_dir / f"{cid}.png", format="PNG")
            composite_wallpaper(cutout_256, DARK_BG).save(dark_dir / f"{cid}.png", format="PNG")
            composite_wallpaper(cutout_256, LIGHT_BG).save(light_dir / f"{cid}.png", format="PNG")
    return full_dir, dark_dir, light_dir


def build_round2_british(review_dir: Path, meta: dict[str, object]) -> None:
    """Build B3 (Round 1) vs B9–B14 (Round 2 cute styles) comparison page and sheet."""
    r2_cand = ROOT / "build" / "cats_v1" / "stage1_round2" / "candidates"
    sources = {
        "B3": ROOT / "build" / "cats_v1" / "stage1" / "candidates" / "B3.png",
        **{f"B{i}": r2_cand / f"B{i}.png" for i in range(9, 15)},
    }
    labels = {
        "B3": "第一轮标准成猫",
        "B9": "幼态大眼 ①",
        "B10": "幼态大眼 ②",
        "B11": "发腮毛球团子 ①",
        "B12": "发腮毛球团子 ②",
        "B13": "微歪头灵动萌感 ①",
        "B14": "微歪头灵动萌感 ②",
    }
    ids = ["B3", "B9", "B10", "B11", "B12", "B13", "B14"]
    full_dir, dark_dir, light_dir = _export_candidate_assets(sources, review_dir)

    groups = [
        (
            "B_R2",
            "英短蓝猫 · 风格梯度对比（第一轮 B3 vs 第二轮 B9–B14）",
            "B3 标准成猫 · B9/B10 幼态大眼 · B11/B12 超圆发腮团子 · B13/B14 微歪头灵动萌感",
            ids,
        )
    ]
    build_inspect_sheet(
        group_title=groups[0][1],
        ids=ids,
        full_dir=full_dir,
        dark_dir=dark_dir,
        light_dir=light_dir,
        out_path=review_dir / "british_styles.png",
        labels=labels,
    )
    render_html(
        review_dir / "british_styles.html",
        meta,
        groups=groups,
        labels=labels,
        page_title="LayPaw V1 第二轮 · 英短蓝猫「更萌/婴儿感」梯度对比",
    )


def build_round2_all(review_dir: Path, meta: dict[str, object]) -> None:
    """Build complete 3-cat Round 2 comparison page (index.html) and inspect_{B,R,O}2.png."""
    r1_cand = ROOT / "build" / "cats_v1" / "stage1" / "candidates"
    r2_cand = ROOT / "build" / "cats_v1" / "stage1_round2" / "candidates"

    b_ids = ["B3", "B9", "B10", "B11", "B12", "B13", "B14"]
    r_ids = ["R4", "R9", "R10", "R11", "R12", "R13", "R14"]
    o_ids = ["O6", "O9", "O11", "O13", "O14"]

    sources = {
        "B3": r1_cand / "B3.png",
        "R4": r1_cand / "R4.png",
        "O6": r1_cand / "O6.png",
        **{cid: r2_cand / f"{cid}.png" for cid in b_ids[1:] + r_ids[1:] + o_ids[1:]},
    }
    labels = {
        "B3": "第一轮标准成猫",
        "B9": "幼态大眼 ①",
        "B10": "幼态大眼 ②",
        "B11": "发腮毛球团子 ①",
        "B12": "发腮毛球团子 ②",
        "B13": "微歪头灵动萌感 ①",
        "B14": "微歪头灵动萌感 ②",
        "R4": "第一轮标准成猫",
        "R9": "幼态大眼 ①",
        "R10": "幼态大眼 ②",
        "R11": "发腮毛球团子 ①",
        "R12": "发腮毛球团子 ②",
        "R13": "微歪头灵动萌感 ①",
        "R14": "微歪头灵动萌感 ②",
        "O6": "第一轮标准成猫",
        "O9": "幼态大眼",
        "O11": "发腮毛球团子",
        "O13": "微歪头灵动萌感 ①",
        "O14": "微歪头灵动萌感 ②",
    }
    groups = [
        (
            "B2",
            "英短蓝猫（第一轮 B3 vs 第二轮 B9–B14）",
            "B3 标准成猫 · B9/B10 幼态大眼 · B11/B12 发腮毛球团子 · B13/B14 微歪头萌感（均来自 Flow Nano Banana 3）",
            b_ids,
        ),
        (
            "R2",
            "布偶猫（第一轮 R4 vs 第二轮 R9–R14）",
            "R4 标准成猫 · R9/R10 幼态大眼（Flow） · R11/R12 发腮团子 & R13/R14 微歪头（内置 Nano Banana）",
            r_ids,
        ),
        (
            "O2",
            "橘猫（第一轮 O6 vs 第二轮 O9, O11, O13, O14）",
            "O6 标准成猫 · O9 幼态大眼 · O11 发腮团子 · O13/O14 微歪头（内置 Nano Banana；O10/O12 因临时 503/429 配额略过）",
            o_ids,
        ),
    ]
    full_dir, dark_dir, light_dir = _export_candidate_assets(sources, review_dir)
    for code, title, _traits, ids in groups:
        build_inspect_sheet(
            group_title=title,
            ids=ids,
            full_dir=full_dir,
            dark_dir=dark_dir,
            light_dir=light_dir,
            out_path=review_dir / f"inspect_{code}.png",
            labels=labels,
        )
    render_html(
        review_dir / "index.html",
        meta,
        groups=groups,
        labels=labels,
        page_title="LayPaw V1 第二轮 · 三只代表猫「更萌/婴儿感」梯度对比",
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Build Stage 1 review page and 256px cutouts.")
    parser.add_argument("--candidates-dir", type=Path, default=DEFAULT_CANDIDATES_DIR)
    parser.add_argument("--review-dir", type=Path, default=DEFAULT_REVIEW_DIR)
    parser.add_argument("--meta-json", type=Path, default=None)
    parser.add_argument("--round2-british", action="store_true")
    parser.add_argument("--round2-all", action="store_true")
    args = parser.parse_args()

    meta: dict[str, object] = {
        "model": "Flow Nano Banana 3 + 内置 Nano Banana" if args.round2_all else "Nano Banana 3",
        "flow_credits_used": 0,
        "flow_credits_after": 1050 if (args.round2_british or args.round2_all) else "-",
        "retries": 2 if args.round2_all else (1 if args.round2_british else 0),
        "colab_ccu": 0,
    }
    if args.meta_json and args.meta_json.exists():
        meta.update(json.loads(args.meta_json.read_text(encoding="utf-8")))

    r2_dir = ROOT / "build" / "cats_v1" / "review_round2"
    if args.round2_british:
        build_round2_british(r2_dir, meta)
        print(f"ROUND2_BRITISH_OK  html={r2_dir / 'british_styles.html'}")
        return 0
    if args.round2_all:
        build_round2_all(r2_dir, meta)
        print(f"ROUND2_ALL_OK  html={r2_dir / 'index.html'}")
        return 0

    build_all(args.candidates_dir, args.review_dir, meta)
    print(f"STAGE1_REVIEW_OK  html={args.review_dir / 'index.html'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
