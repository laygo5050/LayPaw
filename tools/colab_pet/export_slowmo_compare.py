"""Export side-by-side slow-motion comparison video (before vs after) on dark wallpaper."""

from __future__ import annotations

import argparse
import shutil
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont


def _resolve_ffmpeg() -> str:
    exe = shutil.which("ffmpeg")
    if exe:
        return exe
    try:
        import imageio_ffmpeg

        return imageio_ffmpeg.get_ffmpeg_exe()
    except Exception as exc:
        raise RuntimeError(
            "ffmpeg not found on PATH and imageio_ffmpeg is unavailable"
        ) from exc


def _resolve_clip_dir(root: Path, clip: str) -> Path:
    direct = root / clip
    if direct.is_dir():
        return direct
    nested = root / "clips" / clip
    if nested.is_dir():
        return nested
    raise FileNotFoundError(f"Clip directory '{clip}' not found under {root}")


def _parse_hex_rgb(hex_color: str) -> tuple[int, int, int]:
    cleaned = hex_color.strip().lstrip("#")
    if len(cleaned) != 6:
        raise ValueError(f"Expected 6-digit hex color, got {hex_color!r}")
    return (
        int(cleaned[0:2], 16),
        int(cleaned[2:4], 16),
        int(cleaned[4:6], 16),
    )


def _load_rgba_fitted(path: Path, size: int) -> Image.Image:
    im = Image.open(path).convert("RGBA")
    if im.size != (size, size):
        im = im.resize((size, size), Image.Resampling.LANCZOS)
    return im


def export_slowmo_compare(
    before_dir: Path,
    after_dir: Path,
    out_mp4: Path,
    clips: list[str] | None = None,
    fps: int = 4,
    size: int = 384,
    bg_hex: str = "181c24",
) -> Path:
    """Render side-by-side slow-motion MP4 comparing before/after matted clip folders."""
    clip_names = clips or ["play_pounce", "walk_cycle"]
    bg_rgb = _parse_hex_rgb(bg_hex)
    ffmpeg_exe = _resolve_ffmpeg()
    font = ImageFont.load_default()

    header_h = 44
    pad = 24
    gap = 20
    canvas_w = pad * 2 + size * 2 + gap
    canvas_h = header_h + size + pad
    # H.264 yuv420p requires even dimensions
    canvas_w += canvas_w % 2
    canvas_h += canvas_h % 2

    out_mp4.parent.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="laypaw_slowmo_") as tmp:
        tmp_dir = Path(tmp)
        frame_idx = 0

        for clip in clip_names:
            b_dir = _resolve_clip_dir(before_dir, clip)
            a_dir = _resolve_clip_dir(after_dir, clip)
            b_frames = sorted(b_dir.glob("*.png"))
            a_frames = sorted(a_dir.glob("*.png"))
            if not b_frames or not a_frames:
                raise RuntimeError(
                    f"Missing PNG frames for clip '{clip}' (before={len(b_frames)}, after={len(a_frames)})"
                )
            count = min(len(b_frames), len(a_frames))
            for i in range(count):
                canvas = Image.new("RGB", (canvas_w, canvas_h), bg_rgb)
                draw = ImageDraw.Draw(canvas)

                # Subtle divider between Before and After panels
                mid_x = pad + size + gap // 2
                draw.line([(mid_x, 10), (mid_x, canvas_h - 10)], fill=(54, 62, 78), width=2)

                draw.text(
                    (pad + 8, 14),
                    f"BEFORE | {clip} [{i + 1}/{count}]",
                    fill=(235, 165, 155),
                    font=font,
                )
                draw.text(
                    (pad + size + gap + 8, 14),
                    f"AFTER  | {clip} [{i + 1}/{count}]",
                    fill=(155, 230, 185),
                    font=font,
                )

                b_img = _load_rgba_fitted(b_frames[i], size)
                a_img = _load_rgba_fitted(a_frames[i], size)
                canvas.paste(b_img, (pad, header_h), b_img)
                canvas.paste(a_img, (pad + size + gap, header_h), a_img)

                canvas.save(tmp_dir / f"frame_{frame_idx:05d}.png")
                frame_idx += 1

        if frame_idx == 0:
            raise RuntimeError("No frames rendered for slow-motion comparison")

        cmd = [
            ffmpeg_exe,
            "-y",
            "-framerate",
            str(max(1, fps)),
            "-i",
            str(tmp_dir / "frame_%05d.png"),
            "-an",
            "-c:v",
            "libx264",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            str(out_mp4),
        ]
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if proc.returncode != 0:
            raise RuntimeError(
                f"ffmpeg failed ({proc.returncode}):\n{proc.stdout}\n{proc.stderr}"
            )
    return out_mp4


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Export side-by-side slow-motion comparison MP4 on dark wallpaper"
    )
    parser.add_argument("--before-dir", type=Path, required=True)
    parser.add_argument("--after-dir", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument(
        "--clips",
        nargs="+",
        default=["play_pounce", "walk_cycle"],
        help="Clip names to compare in sequence",
    )
    parser.add_argument("--fps", type=int, default=4, help="Slow-motion playback FPS (default 4)")
    parser.add_argument("--size", type=int, default=384, help="Square sprite size in px")
    parser.add_argument("--bg-hex", default="181c24", help="Dark wallpaper hex color")
    args = parser.parse_args()

    out = export_slowmo_compare(
        args.before_dir,
        args.after_dir,
        args.out,
        clips=args.clips,
        fps=args.fps,
        size=args.size,
        bg_hex=args.bg_hex,
    )
    print(f"SLOWMO_COMPARE_OK out={out} bytes={out.stat().st_size}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
