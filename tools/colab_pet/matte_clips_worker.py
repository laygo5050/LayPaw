"""Remote Colab worker: hair-level BiRefNet batch matting + temporal smoothing for desktop pet video clips."""

from __future__ import annotations

import argparse
import importlib
import json
import os
import subprocess
import sys
import time
import zipfile
from pathlib import Path


BIREFNET_REPO = "ZhengPeng7/BiRefNet"


def _ensure_deps() -> None:
    needed = [
        "huggingface_hub",
        "PIL",
        "numpy",
        "torchvision",
        "transformers",
        "timm",
        "einops",
        "kornia",
    ]
    missing = []
    for mod in needed:
        try:
            importlib.import_module(mod)
        except Exception:
            missing.append(mod if mod != "PIL" else "pillow")
    if missing:
        print(f"[matte_worker] Installing: {missing}", flush=True)
        subprocess.check_call([sys.executable, "-m", "pip", "install", "-q", *missing])


def _estimate_corner_bg(rgb_arr) -> tuple[float, float, float]:
    import numpy as np

    h, w, _ = rgb_arr.shape
    patch = min(24, h // 10, w // 10)
    corners = np.concatenate(
        [
            rgb_arr[:patch, :patch].reshape(-1, 3),
            rgb_arr[:patch, w - patch :].reshape(-1, 3),
            rgb_arr[h - patch :, :patch].reshape(-1, 3),
            rgb_arr[h - patch :, w - patch :].reshape(-1, 3),
        ],
        axis=0,
    )
    med = np.median(corners, axis=0)
    return float(med[0]), float(med[1]), float(med[2])


def _decontaminate_and_pack(rgb_arr, alpha_u8, bg_rgb: tuple[float, float, float]):
    import numpy as np
    from PIL import Image

    alpha_clean = alpha_u8.copy()
    alpha_clean[alpha_clean <= 8] = 0

    edge = (alpha_clean > 8) & (alpha_clean < 236)
    out_rgb = rgb_arr.astype(np.float32)
    if np.any(edge):
        a = np.maximum(alpha_clean[edge].astype(np.float32) / 255.0, 0.22)[:, None]
        bg = np.array(bg_rgb, dtype=np.float32)[None, :]
        # Reverse studio grey mixing along fur whiskers/fringe
        fg = (out_rgb[edge] - (1.0 - a) * bg) / a
        # Blend 75% decontaminated RGB to avoid harsh ringing
        out_rgb[edge] = np.clip(0.25 * out_rgb[edge] + 0.75 * fg, 0.0, 255.0)
    out_rgb[alpha_clean == 0] = 0.0

    rgba = np.dstack([out_rgb.astype(np.uint8), alpha_clean])
    return Image.fromarray(rgba, mode="RGBA")


def _temporal_smooth_alphas(raw_alphas: list) -> list:
    import numpy as np

    n = len(raw_alphas)
    if n == 0:
        return []
    smooth_alphas: list[np.ndarray] = []
    for idx in range(n):
        a_prev = raw_alphas[(idx - 1) % n].astype(np.float32)
        a_cur = raw_alphas[idx].astype(np.float32)
        a_next = raw_alphas[(idx + 1) % n].astype(np.float32)
        still = (np.abs(a_prev - a_cur) < 24.0) & (np.abs(a_next - a_cur) < 24.0)
        blended = 0.15 * a_prev + 0.70 * a_cur + 0.15 * a_next
        sm = np.clip(np.where(still, blended, a_cur) + 0.5, 0.0, 255.0).astype(np.uint8)
        smooth_alphas.append(sm)
    return smooth_alphas


def _compute_group_crop(
    all_clips: dict[str, list[tuple[Path, object]]],
    group_names: list[str],
    w0: int,
    h0: int,
) -> tuple[int, int, int, int]:
    import numpy as np

    gx0, gy0, gx1, gy1 = w0, h0, 0, 0
    for cname in group_names:
        for _, alpha in all_clips[cname]:
            ys, xs = np.where(alpha >= 28)
            if ys.size == 0:
                continue
            gx0 = min(gx0, int(xs.min()))
            gx1 = max(gx1, int(xs.max()))
            gy0 = min(gy0, int(ys.min()))
            gy1 = max(gy1, int(ys.max()))
    if gx1 <= gx0 or gy1 <= gy0:
        raise RuntimeError(f"Empty foreground bounding box for group {group_names}")
    bw = gx1 - gx0 + 1
    bh = gy1 - gy0 + 1
    pad_x = max(16, int(bw * 0.08))
    pad_top = max(16, int(bh * 0.08))
    pad_bot = 12
    cx0 = max(0, gx0 - pad_x)
    cx1 = min(w0, gx1 + 1 + pad_x)
    cy0 = max(0, gy0 - pad_top)
    cy1 = min(h0, gy1 + 1 + pad_bot)
    return (cx0, cy0, cx1, cy1)


def _compute_group_layouts(
    all_clips: dict[str, list[tuple[Path, object]]],
    w0: int,
    h0: int,
    out_size: int,
) -> tuple[dict[str, tuple[tuple[int, int, int, int], tuple[int, int, int, int]]], dict[str, dict], float]:
    walk_names = [c for c in all_clips if "walk" in c]
    sit_names = [c for c in all_clips if "walk" not in c]
    usable = float(out_size - 24)

    pending: list[tuple[str, list[str], tuple[int, int, int, int], float]] = []
    for gname, names in (("sit", sit_names), ("walk", walk_names)):
        if not names:
            continue
        crop_box = _compute_group_crop(all_clips, names, w0, h0)
        crop_w = crop_box[2] - crop_box[0]
        crop_h = crop_box[3] - crop_box[1]
        raw_scale = min(usable / float(crop_w), usable / float(crop_h))
        pending.append((gname, names, crop_box, raw_scale))

    if not pending:
        raise RuntimeError("No non-empty clip groups to layout")

    unified_scale = min(item[3] for item in pending)
    layouts: dict[str, tuple[tuple[int, int, int, int], tuple[int, int, int, int]]] = {}
    group_meta: dict[str, dict] = {}
    for gname, names, crop_box, raw_scale in pending:
        crop_w = crop_box[2] - crop_box[0]
        crop_h = crop_box[3] - crop_box[1]
        dst_w = max(2, int(round(crop_w * unified_scale)))
        dst_h = max(2, int(round(crop_h * unified_scale)))
        paste_x = (out_size - dst_w) // 2
        paste_y = (out_size - 12) - dst_h
        paste_rect = (paste_x, paste_y, dst_w, dst_h)
        for cname in names:
            layouts[cname] = (crop_box, paste_rect)
        group_meta[gname] = {
            "crop": list(crop_box),
            "paste": list(paste_rect),
            "raw_scale": round(raw_scale, 6),
            "scale": round(unified_scale, 6),
            "clips": names,
        }
        print(
            f"[matte_worker] Group '{gname}' crop={crop_box} raw_scale={raw_scale:.6f} unified_scale={unified_scale:.6f} -> paste={paste_rect}",
            flush=True,
        )
    return layouts, group_meta, unified_scale


def run_batch_matte(input_zip: Path, out_zip: Path, meta_path: Path, out_size: int = 320, batch_size: int = 2) -> None:
    _ensure_deps()
    os.environ.setdefault("HF_HOME", "/tmp/hf_cache")

    import numpy as np
    import torch
    from PIL import Image
    from torchvision import transforms
    from transformers import AutoModelForImageSegmentation

    t0 = time.time()
    work_in = Path("/tmp/laypaw_rgb_in")
    work_out = Path("/tmp/laypaw_matted_out")
    work_in.mkdir(parents=True, exist_ok=True)
    work_out.mkdir(parents=True, exist_ok=True)

    with zipfile.ZipFile(input_zip, "r") as zf:
        zf.extractall(work_in)

    clip_dirs = sorted([d for d in work_in.iterdir() if d.is_dir()])
    if not clip_dirs:
        raise RuntimeError(f"No clip folders extracted from {input_zip}")

    device = "cuda" if torch.cuda.is_available() else "cpu"
    gpu_name = torch.cuda.get_device_name(0) if device == "cuda" else "CPU"
    if device == "cuda":
        torch.cuda.reset_peak_memory_stats()

    print(f"[matte_worker] Device={device} ({gpu_name}), loading {BIREFNET_REPO} into ephemeral cache...", flush=True)
    t_load0 = time.time()
    model = AutoModelForImageSegmentation.from_pretrained(BIREFNET_REPO, trust_remote_code=True)
    dtype = torch.float16 if device == "cuda" else torch.float32
    model = model.to(device=device, dtype=dtype)
    model.eval()
    t_load = time.time() - t_load0

    tfm = transforms.Compose([
        transforms.Resize((1024, 1024)),
        transforms.ToTensor(),
        transforms.Normalize([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]),
    ])

    t_infer0 = time.time()
    all_clips: dict[str, list[tuple[Path, np.ndarray]]] = {}
    orig_size: tuple[int, int] | None = None
    total_frames = 0

    for cdir in clip_dirs:
        paths = sorted(list(cdir.glob("*.png")) + list(cdir.glob("*.jpg")))
        if not paths:
            continue
        raw_alphas: list[np.ndarray] = []
        bg_rgbs: list[tuple[float, float, float]] = []

        for i in range(0, len(paths), batch_size):
            batch_paths = paths[i : i + batch_size]
            tensors = []
            for p in batch_paths:
                im = Image.open(p).convert("RGB")
                if orig_size is None:
                    orig_size = im.size
                if not bg_rgbs or len(bg_rgbs) < i + len(tensors) + 1:
                    bg_rgbs.append(_estimate_corner_bg(np.asarray(im)))
                tensors.append(tfm(im))
            inp = torch.stack(tensors, dim=0).to(device=device, dtype=dtype)
            with torch.no_grad():
                preds = model(inp)[-1].sigmoid().cpu().float().numpy()
            w0, h0 = orig_size
            for j in range(len(batch_paths)):
                pred_2d = np.clip(preds[j].squeeze(), 0.0, 1.0)
                a_im = Image.fromarray((pred_2d * 255.0).astype(np.uint8), mode="L").resize(
                    (w0, h0), Image.Resampling.BILINEAR
                )
                raw_alphas.append(np.asarray(a_im, dtype=np.uint8))
            total_frames += len(batch_paths)
            if (i + len(batch_paths)) % 24 == 0 or (i + len(batch_paths)) == len(paths):
                print(f"[matte_worker] {cdir.name}: {i + len(batch_paths)}/{len(paths)}", flush=True)

        # Motion-aware circular 3-frame temporal alpha smoothing (Start == End seamless loop)
        smooth_alphas = _temporal_smooth_alphas(raw_alphas)

        all_clips[cdir.name] = list(zip(paths, smooth_alphas))

    t_infer = time.time() - t_infer0

    # Group bounding boxes: sit and walk share a unified pixel scale so cat size stays consistent
    assert orig_size is not None
    w0, h0 = orig_size
    layouts, group_meta, unified_scale = _compute_group_layouts(all_clips, w0, h0, out_size)

    sample_bg = _estimate_corner_bg(np.asarray(Image.open(next(iter(all_clips.values()))[0][0]).convert("RGB")))
    max_border_alpha = 0
    for cname, entries in all_clips.items():
        (cx0, cy0, cx1, cy1), (paste_x, paste_y, dst_w, dst_h) = layouts[cname]
        c_out = work_out / cname
        c_out.mkdir(parents=True, exist_ok=True)
        for idx, (src_path, alpha) in enumerate(entries):
            rgb = np.asarray(Image.open(src_path).convert("RGB"))
            rgba_full = _decontaminate_and_pack(rgb, alpha, sample_bg)
            cropped = rgba_full.crop((cx0, cy0, cx1, cy1)).resize((dst_w, dst_h), Image.Resampling.LANCZOS)
            canvas = Image.new("RGBA", (out_size, out_size), (0, 0, 0, 0))
            canvas.paste(cropped, (paste_x, paste_y))
            arr_out = np.asarray(canvas)
            border_max = int(max(arr_out[0, :, 3].max(), arr_out[-1, :, 3].max(), arr_out[:, 0, 3].max(), arr_out[:, -1, 3].max()))
            if border_max > max_border_alpha:
                max_border_alpha = border_max
            canvas.save(c_out / f"f_{idx:03d}.png", optimize=True)

    with zipfile.ZipFile(out_zip, "w", compression=zipfile.ZIP_STORED) as zf:
        for p in sorted(work_out.rglob("*.png")):
            zf.write(p, p.relative_to(work_out).as_posix())

    peak_vram_mb = round(torch.cuda.max_memory_allocated() / (1024 * 1024), 1) if device == "cuda" else 0.0
    meta = {
        "device": device,
        "gpu_name": gpu_name,
        "peak_vram_mb": peak_vram_mb,
        "total_frames": total_frames,
        "out_size": out_size,
        "unified_scale": round(unified_scale, 6),
        "groups": group_meta,
        "max_border_alpha": max_border_alpha,
        "load_s": round(t_load, 2),
        "infer_s": round(t_infer, 2),
        "total_s": round(time.time() - t0, 2),
        "zip_bytes": out_zip.stat().st_size,
    }
    meta_path.write_text(json.dumps(meta, indent=2), encoding="utf-8")
    print("MATTE_OK", json.dumps(meta), flush=True)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--input-zip", type=Path, required=True)
    parser.add_argument("--out-zip", type=Path, required=True)
    parser.add_argument("--meta", type=Path, default=Path("/tmp/matte_meta.json"))
    parser.add_argument("--out-size", type=int, default=320)
    parser.add_argument("--batch-size", type=int, default=2)
    args = parser.parse_args()
    run_batch_matte(args.input_zip, args.out_zip, args.meta, out_size=args.out_size, batch_size=args.batch_size)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
