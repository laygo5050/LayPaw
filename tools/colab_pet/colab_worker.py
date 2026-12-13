"""Remote Colab worker for BiRefNet fur-level matting and SDXL-Turbo plush stylization."""

from __future__ import annotations

import argparse
import gc
import json
import os
import time
from pathlib import Path


BIREFNET_REPO = "ZhengPeng7/BiRefNet"
SDXL_TURBO_REPO = "stabilityai/sdxl-turbo"
CACHE_ROOT = Path("/content/drive/MyDrive/LayPaw-Dev/models_25d")


def _ensure_deps(mode: str) -> None:
    import importlib
    import subprocess
    import sys

    if mode == "cache":
        needed = ["huggingface_hub"]
    else:
        needed = [
            "huggingface_hub",
            "PIL",
            "numpy",
            "torchvision",
            "transformers",
            "diffusers",
            "accelerate",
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
        print(f"[colab_worker] Installing missing packages: {missing}", flush=True)
        subprocess.check_call([sys.executable, "-m", "pip", "install", "-q", *missing])


def mode_cache() -> None:
    _ensure_deps("cache")
    from huggingface_hub import snapshot_download

    CACHE_ROOT.mkdir(parents=True, exist_ok=True)
    biref_dir = CACHE_ROOT / "BiRefNet"
    sdxl_dir = CACHE_ROOT / "sdxl-turbo"

    if not (biref_dir / "config.json").is_file():
        print(f"[cache] Downloading {BIREFNET_REPO} to {biref_dir} ...", flush=True)
        snapshot_download(
            repo_id=BIREFNET_REPO,
            local_dir=str(biref_dir),
            ignore_patterns=["*.onnx", "*.onnx_data"],
        )
    else:
        print(f"[cache] Reusing cached {biref_dir}", flush=True)

    need_sdxl = not all(
        (sdxl_dir / p).is_file()
        for p in (
            "model_index.json",
            "text_encoder_2/model.fp16.safetensors",
            "unet/diffusion_pytorch_model.fp16.safetensors",
            "vae/diffusion_pytorch_model.fp16.safetensors",
        )
    )
    if need_sdxl:
        print(f"[cache] Downloading {SDXL_TURBO_REPO} (fp16 components) to {sdxl_dir} ...", flush=True)
        snapshot_download(
            repo_id=SDXL_TURBO_REPO,
            local_dir=str(sdxl_dir),
            allow_patterns=[
                "model_index.json",
                "scheduler/*",
                "tokenizer/*",
                "tokenizer_2/*",
                "*/config.json",
                "*/*.fp16.safetensors",
            ],
        )
    else:
        print(f"[cache] Reusing cached {sdxl_dir}", flush=True)

    print("CACHE_OK", flush=True)


def _run_birefnet(model, img_rgb, device: str, torch):
    import numpy as np
    from PIL import Image
    from torchvision import transforms

    orig_w, orig_h = img_rgb.size
    tfm = transforms.Compose([
        transforms.Resize((1024, 1024)),
        transforms.ToTensor(),
        transforms.Normalize([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]),
    ])
    inp = tfm(img_rgb).unsqueeze(0).to(device=device, dtype=torch.float16 if device == "cuda" else torch.float32)
    with torch.no_grad():
        preds = model(inp)[-1].sigmoid().cpu()
    pred = preds[0].squeeze().numpy()
    alpha = Image.fromarray((np.clip(pred, 0.0, 1.0) * 255.0).astype(np.uint8), mode="L").resize(
        (orig_w, orig_h), Image.Resampling.LANCZOS
    )
    out = img_rgb.convert("RGBA")
    out.putalpha(alpha)
    return out


def mode_process(input_path: Path, out_dir: Path, prompt: str, pet_prompt: str) -> None:
    _ensure_deps("process")
    import torch
    from PIL import Image
    from diffusers import AutoPipelineForImage2Image
    from transformers import AutoModelForImageSegmentation

    out_dir.mkdir(parents=True, exist_ok=True)
    device = "cuda" if torch.cuda.is_available() else "cpu"
    gpu_name = torch.cuda.get_device_name(0) if device == "cuda" else "CPU"
    if device == "cuda":
        torch.cuda.reset_peak_memory_stats()

    t_start = time.time()
    biref_src = str(CACHE_ROOT / "BiRefNet") if (CACHE_ROOT / "BiRefNet" / "config.json").is_file() else BIREFNET_REPO
    sdxl_src = str(CACHE_ROOT / "sdxl-turbo") if (CACHE_ROOT / "sdxl-turbo" / "model_index.json").is_file() else SDXL_TURBO_REPO

    print(f"[process] Device={device} ({gpu_name}), loading BiRefNet from {biref_src} ...", flush=True)
    t0 = time.time()
    biref = AutoModelForImageSegmentation.from_pretrained(biref_src, trust_remote_code=True)
    if device == "cuda":
        biref = biref.to("cuda", dtype=torch.float16)
    biref.eval()
    t_biref_load = time.time() - t0

    src_img = Image.open(input_path).convert("RGB")
    t1 = time.time()
    raw_matted = _run_birefnet(biref, src_img, device, torch)
    raw_matted.save(out_dir / "raw_matted.png")
    t_mat = time.time() - t1
    print(f"[process] Saved raw_matted.png in {t_mat:.2f}s", flush=True)

    # Free BiRefNet before loading SDXL-Turbo so standard 12.7GB RAM / 15GB VRAM runtimes never OOM
    del biref
    gc.collect()
    if device == "cuda":
        torch.cuda.empty_cache()

    # Composite cleanly onto pure white studio canvas for SDXL-Turbo plush stylization
    white_bg = Image.new("RGBA", raw_matted.size, (255, 255, 255, 255))
    white_comp = Image.alpha_composite(white_bg, raw_matted).convert("RGB").resize((512, 512), Image.Resampling.LANCZOS)

    print(f"[process] Loading SDXL-Turbo from {sdxl_src} ...", flush=True)
    t2 = time.time()
    dtype = torch.float16 if device == "cuda" else torch.float32
    has_local = Path(sdxl_src).exists()
    try:
        pipe = AutoPipelineForImage2Image.from_pretrained(
            sdxl_src,
            torch_dtype=dtype,
            variant="fp16" if device == "cuda" else None,
            local_files_only=has_local,
            low_cpu_mem_usage=True,
        )
    except Exception as exc:
        print(f"[process] Local fp16 load fallback: {exc}", flush=True)
        pipe = AutoPipelineForImage2Image.from_pretrained(
            sdxl_src,
            torch_dtype=dtype,
            variant="fp16" if device == "cuda" else None,
            low_cpu_mem_usage=True,
        )
    pipe = pipe.to(device)
    pipe.enable_attention_slicing()
    pipe.vae.enable_slicing()
    pipe.set_progress_bar_config(disable=True)
    t_sdxl_load = time.time() - t2

    gen = torch.Generator(device=device).manual_seed(42)
    t3 = time.time()
    plush_idle_rgb = pipe(
        prompt=prompt,
        image=white_comp,
        strength=0.40,
        num_inference_steps=5,
        guidance_scale=0.0,
        generator=gen,
    ).images[0]

    del pipe
    gc.collect()
    if device == "cuda":
        torch.cuda.empty_cache()

    print("[process] Re-loading BiRefNet for clean stylized cutout ...", flush=True)
    biref = AutoModelForImageSegmentation.from_pretrained(biref_src, trust_remote_code=True)
    if device == "cuda":
        biref = biref.to("cuda", dtype=torch.float16)
    biref.eval()
    _run_birefnet(biref, plush_idle_rgb, device, torch).save(out_dir / "plush_idle.png")
    t_infer = time.time() - t3

    peak_vram_mb = (
        round(torch.cuda.max_memory_allocated() / (1024 * 1024), 1)
        if device == "cuda"
        else 0.0
    )
    meta = {
        "device": device,
        "gpu_name": gpu_name,
        "peak_vram_mb": peak_vram_mb,
        "biref_repo": BIREFNET_REPO,
        "sdxl_repo": SDXL_TURBO_REPO,
        "biref_load_s": round(t_biref_load, 2),
        "raw_matting_s": round(t_mat, 2),
        "sdxl_load_s": round(t_sdxl_load, 2),
        "stylize_s": round(t_infer, 2),
        "total_s": round(time.time() - t_start, 2),
    }
    (out_dir / "colab_meta.json").write_text(json.dumps(meta, indent=2), encoding="utf-8")
    print("PROCESS_OK", json.dumps(meta), flush=True)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["cache", "process"], required=True)
    parser.add_argument("--input", type=Path, default=None)
    parser.add_argument("--out-dir", type=Path, default=Path("/tmp/laypaw_out"))
    parser.add_argument(
        "--prompt",
        default=(
            "cute kawaii 2.5D studio pet portrait illustration of the exact same animal, soft fluffy fur, "
            "bright studio lighting, keeping identical face shape, eye color, nose, and exact asymmetrical fur coat pattern, "
            "pure solid white background, no shadow"
        ),
    )
    parser.add_argument(
        "--pet-prompt",
        default=(
            "same 3D chibi plush pet figurine, happy closed smiling curved eyes, cute rosy cheeks, "
            "preserving exact coat colors and markings, pure solid white studio background, no shadow"
        ),
    )
    args = parser.parse_args()

    if args.mode == "cache":
        mode_cache()
    else:
        if args.input is None or not args.input.is_file():
            raise FileNotFoundError(f"Missing input photo: {args.input}")
        mode_process(args.input, args.out_dir, args.prompt, args.pet_prompt)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
