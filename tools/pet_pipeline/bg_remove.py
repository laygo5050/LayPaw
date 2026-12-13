"""Foreground extraction (transparent preservation + border-seeded matting) and canvas normalization."""

from __future__ import annotations

from collections import deque
from typing import Any

import numpy as np
from PIL import Image, ImageFilter


def extract_foreground(img: Image.Image) -> Image.Image:
    """Extract clean RGBA foreground from either a transparent PNG or a solid/casual photo."""
    rgba = img.convert("RGBA")
    arr = np.asarray(rgba, dtype=np.uint8).copy()
    h, w, _ = arr.shape
    alpha = arr[:, :, 3]

    # Check if image already has meaningful transparency
    border_alpha = np.concatenate([alpha[0, :], alpha[-1, :], alpha[:, 0], alpha[:, -1]])
    corner_alpha = np.array([alpha[0, 0], alpha[0, -1], alpha[-1, 0], alpha[-1, -1]])
    if np.mean(border_alpha < 25) > 0.35 and np.max(corner_alpha) < 40:
        # Clean faint near-zero alpha noise
        arr[:, :, 3] = np.where(alpha < 6, 0, alpha)
        return Image.fromarray(arr, mode="RGBA")

    # Otherwise perform border-seeded flood-fill background removal (preserves white fur inside!)
    rgb = arr[:, :, :3].astype(np.float32)

    # Sample border ring (4px deep) to estimate background color distribution
    ring = np.concatenate([
        rgb[:4, :, :].reshape(-1, 3),
        rgb[-4:, :, :].reshape(-1, 3),
        rgb[:, :4, :].reshape(-1, 3),
        rgb[:, -4:, :].reshape(-1, 3),
    ], axis=0)
    bg_med = np.median(ring, axis=0)
    bg_spread = float(np.percentile(np.linalg.norm(ring - bg_med[None, :], axis=1), 85))

    # Color distance from estimated background + local luminance gradient barrier
    dist_bg = np.linalg.norm(rgb - bg_med[None, None, :], axis=2)
    lum = 0.299 * rgb[:, :, 0] + 0.587 * rgb[:, :, 1] + 0.114 * rgb[:, :, 2]
    gx = np.abs(np.diff(lum, axis=1, prepend=lum[:, :1]))
    gy = np.abs(np.diff(lum, axis=0, prepend=lum[:1, :]))
    grad = np.maximum(gx, gy)

    # Adaptive thresholds: tight on uniform studio white so cream paws survive, tolerant on soft gradients
    if bg_spread < 10.0 and float(np.min(bg_med)) > 235.0:
        color_thresh = max(9.5, bg_spread * 1.2 + 6.5)
        grad_thresh = 10.0
        step_thresh = 4.0
    else:
        color_thresh = max(24.0, min(52.0, bg_spread * 1.45 + 22.0))
        grad_thresh = 20.0
        step_thresh = 8.5
    bg_candidate = (dist_bg <= color_thresh) & (grad <= grad_thresh)

    # 4-connected BFS flood fill starting ONLY from image borders
    visited = np.zeros((h, w), dtype=bool)
    q: deque[tuple[int, int]] = deque()

    for x in range(w):
        if bg_candidate[0, x] and not visited[0, x]:
            visited[0, x] = True
            q.append((0, x))
        if bg_candidate[h - 1, x] and not visited[h - 1, x]:
            visited[h - 1, x] = True
            q.append((h - 1, x))
    for y in range(h):
        if bg_candidate[y, 0] and not visited[y, 0]:
            visited[y, 0] = True
            q.append((y, 0))
        if bg_candidate[y, w - 1] and not visited[y, w - 1]:
            visited[y, w - 1] = True
            q.append((y, w - 1))

    # Allow flood fill to step through mildly-lit background shadows smoothly as long as adjacent diff is tiny
    while q:
        cy, cx = q.popleft()
        c_rgb = rgb[cy, cx]
        for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
            if 0 <= ny < h and 0 <= nx < w and not visited[ny, nx]:
                if bg_candidate[ny, nx]:
                    visited[ny, nx] = True
                    q.append((ny, nx))
                else:
                    # Gentle shadow relaxation only if very close to neighbor AND close to bg_med
                    step_d = float(np.linalg.norm(rgb[ny, nx] - c_rgb))
                    if step_d < step_thresh and dist_bg[ny, nx] < color_thresh * 1.38 and grad[ny, nx] < grad_thresh:
                        visited[ny, nx] = True
                        q.append((ny, nx))

    # Remove tiny isolated islands inside background or fill tiny background holes? Keep interior holes intact unless tiny
    fg_mask = (~visited).astype(np.uint8) * 255
    mask_img = Image.fromarray(fg_mask, mode="L")
    # Smooth 1.2px edge feathering to remove staircase pixelation
    soft_alpha = mask_img.filter(ImageFilter.GaussianBlur(radius=1.1))
    alpha_arr = np.asarray(soft_alpha, dtype=np.float32)
    # Keep solid interior firmly 255
    alpha_arr = np.where(fg_mask > 128, np.maximum(alpha_arr, 210.0), alpha_arr)
    alpha_arr = np.where(alpha_arr < 14.0, 0.0, alpha_arr)
    arr[:, :, 3] = np.clip(alpha_arr + 0.5, 0, 255).astype(np.uint8)
    return Image.fromarray(arr, mode="RGBA")


def normalize_pet_canvas(
    rgba: Image.Image,
    target_size: int = 512,
    transform: dict[str, Any] | None = None,
) -> tuple[np.ndarray, dict[str, Any]]:
    """Crop foreground tightly and place grounded at y ~ 0.92*target_size with headroom for hearts."""
    arr = np.asarray(rgba.convert("RGBA"), dtype=np.float32)
    h, w, _ = arr.shape

    if transform is None:
        alpha = arr[:, :, 3] > 24.0
        ys, xs = np.where(alpha)
        if ys.size < 32:
            raise ValueError("Foreground silhouette is empty or too small after background removal")
        x0, y0, x1, y1 = int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1
        bw = max(1, x1 - x0)
        bh = max(1, y1 - y0)

        # Leave ~11% headroom at top for floating hearts, ~8% side margin, grounded at 0.925*target_size
        usable_w = target_size * 0.84
        usable_h = target_size * 0.815
        scale = min(usable_w / bw, usable_h / bh)
        new_w = max(1, int(round(bw * scale)))
        new_h = max(1, int(round(bh * scale)))
        paste_x = (target_size - new_w) // 2
        paste_y = int(round(target_size * 0.925)) - new_h
        transform = {
            "src_w": w,
            "src_h": h,
            "crop": [x0, y0, x1, y1],
            "new_w": new_w,
            "new_h": new_h,
            "paste_x": paste_x,
            "paste_y": paste_y,
            "target_size": target_size,
        }
    else:
        # Handle slight resolution differences cleanly by scaling crop coordinates if needed
        sx = w / max(1, transform["src_w"])
        sy = h / max(1, transform["src_h"])
        cx0, cy0, cx1, cy1 = transform["crop"]
        x0 = max(0, min(w - 1, int(round(cx0 * sx))))
        y0 = max(0, min(h - 1, int(round(cy0 * sy))))
        x1 = max(x0 + 1, min(w, int(round(cx1 * sx))))
        y1 = max(y0 + 1, min(h, int(round(cy1 * sy))))
        new_w = transform["new_w"]
        new_h = transform["new_h"]
        paste_x = transform["paste_x"]
        paste_y = transform["paste_y"]
        transform = {**transform, "crop": [x0, y0, x1, y1]}

    # Premultiplied Lanczos downsample so edge halos never darken
    a = arr[:, :, 3:4] / 255.0
    premul = np.concatenate([arr[:, :, :3] * a, arr[:, :, 3:4]], axis=-1)
    premul_im = Image.fromarray(np.clip(premul + 0.5, 0, 255).astype(np.uint8), mode="RGBA")
    cropped = premul_im.crop(tuple(transform["crop"]))
    resized = cropped.resize((new_w, new_h), Image.Resampling.LANCZOS)

    canvas = Image.new("RGBA", (target_size, target_size), (0, 0, 0, 0))
    canvas.paste(resized, (paste_x, paste_y))

    res_arr = np.asarray(canvas, dtype=np.float32)
    ra = np.maximum(res_arr[:, :, 3:4] / 255.0, 1e-4)
    straight_rgb = np.where(res_arr[:, :, 3:4] > 0.5, np.clip(res_arr[:, :, :3] / ra, 0, 255), 0.0)
    out = np.concatenate([straight_rgb, res_arr[:, :, 3:4]], axis=-1)
    return np.clip(out + 0.5, 0, 255).astype(np.uint8), transform
