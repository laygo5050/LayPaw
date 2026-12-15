"""Unit tests for motion-aware temporal alpha smoothing, unified group scale, and slow-mo comparison export."""

from __future__ import annotations

import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
if str(ROOT / "tools" / "colab_pet") not in sys.path:
    sys.path.insert(0, str(ROOT / "tools" / "colab_pet"))

from export_slowmo_compare import export_slowmo_compare  # noqa: E402
from matte_clips_worker import _compute_group_layouts, _temporal_smooth_alphas  # noqa: E402


def test_motion_aware_temporal_smoothing() -> None:
    # 3 frames, 16x16:
    # - top-left quadrant is static (200 across all frames, small noise 200->204->200) -> smoothed
    # - moving block moves from x=0..4 in f0 -> x=4..8 in f1 -> x=8..12 in f2 -> diff >= 24, keep raw a_cur
    f0 = np.zeros((16, 16), dtype=np.uint8)
    f1 = np.zeros((16, 16), dtype=np.uint8)
    f2 = np.zeros((16, 16), dtype=np.uint8)

    # Static region: diff is 4 (< 24)
    f0[0:4, 0:4] = 200
    f1[0:4, 0:4] = 204
    f2[0:4, 0:4] = 200

    # Moving bar in bottom half: 0 -> 255 -> 0 at cols 4..8 in f1, and ghost sources at cols 0..4 (f0) & 8..12 (f2)
    f0[8:12, 0:4] = 255
    f1[8:12, 4:8] = 255
    f2[8:12, 8:12] = 255

    smoothed = _temporal_smooth_alphas([f0, f1, f2])
    assert len(smoothed) == 3

    # Static region uses 0.15*200 + 0.70*204 + 0.15*200 = 202.8 -> round 203
    assert int(smoothed[1][1, 1]) == 203, f"expected 203, got {smoothed[1][1, 1]}"

    # Moving region in f1: empty pixels adjacent to f0/f2 bars must stay 0 (NO 15% ghost halo!)
    assert int(smoothed[1][9, 1]) == 0, f"ghost halo from prev frame: {smoothed[1][9, 1]}"
    assert int(smoothed[1][9, 9]) == 0, f"ghost halo from next frame: {smoothed[1][9, 9]}"
    # Moving foreground in f1 must remain full 255 (NOT dimmed to 70% = 179)
    assert int(smoothed[1][9, 5]) == 255, f"moving foreground attenuated: {smoothed[1][9, 5]}"

    # Non-circular smoothing for transition clips must NOT bleed end frame into start frame
    t0 = np.zeros((16, 16), dtype=np.uint8)
    t1 = np.zeros((16, 16), dtype=np.uint8)
    t2 = np.zeros((16, 16), dtype=np.uint8)
    t0[2:6, 2:6] = 200
    t1[2:6, 2:6] = 204
    t2[2:6, 2:6] = 208
    # Only ends differ by <= 24 if wrapped, so set slight difference on static patch at f0=200 vs f2=220 (diff=20 < 24)
    # Without clamping (circular=True), f0 would blend with f2=220; with circular=False, f0 clamps prev=f0=200.
    t2[2:6, 2:6] = 220
    # Keep t1 close to t0 only at (0,0) -> diff(t0, t1)=4 < 24; diff(t0, t2)=20 < 24
    non_circ = _temporal_smooth_alphas([t0, t1, t2], circular=False)
    circ = _temporal_smooth_alphas([t0, t1, t2], circular=True)
    # circular=False: 0.15*200 + 0.70*200 + 0.15*204 = 200.6 -> 201
    assert int(non_circ[0][3, 3]) == 201, f"expected clamped 201, got {non_circ[0][3, 3]}"
    # circular=True: 0.15*220 + 0.70*200 + 0.15*204 = 203.6 -> 204
    assert int(circ[0][3, 3]) == 204, f"expected wrapped 204, got {circ[0][3, 3]}"


def test_unified_group_scale_and_ground_alignment() -> None:
    w0, h0 = 1280, 720
    # Sit group (e.g. play_pounce): tall bounding box (height ~500, width ~300)
    sit_alpha = np.zeros((h0, w0), dtype=np.uint8)
    sit_alpha[150:650, 490:790] = 255

    # Walk group: shorter bounding box (height ~250, width ~300)
    walk_alpha = np.zeros((h0, w0), dtype=np.uint8)
    walk_alpha[400:650, 490:790] = 255

    # Sleep group: loaf bounding box (shortest height ~180, width ~320), same ground baseline y=650
    sleep_alpha = np.zeros((h0, w0), dtype=np.uint8)
    sleep_alpha[470:650, 480:800] = 255

    all_clips = {
        "idle": [(Path("sit_0.png"), sit_alpha)],
        "yawn": [(Path("yawn_0.png"), sit_alpha)],
        "walk": [(Path("walk_0.png"), walk_alpha)],
        "sleep": [(Path("sleep_0.png"), sleep_alpha)],
    }

    out_size = 384
    layouts, group_meta, unified_scale = _compute_group_layouts(all_clips, w0, h0, out_size)

    sit_meta = group_meta["sit"]
    walk_meta = group_meta["walk"]
    sleep_meta = group_meta["sleep"]
    assert sit_meta["raw_scale"] < min(walk_meta["raw_scale"], sleep_meta["raw_scale"])
    assert sit_meta["scale"] == walk_meta["scale"] == sleep_meta["scale"] == round(unified_scale, 6)

    # Verify all 3 groups fit inside usable out_size - 24 and share identical ground baseline out_size - 12
    for name in ("sit", "walk", "sleep"):
        px, py, dw, dh = group_meta[name]["paste"]
        assert dw <= out_size - 24 and dh <= out_size - 24
        assert py + dh == out_size - 12
        assert px >= 12
    assert layouts["yawn"][1] != layouts["walk"][1]
    assert layouts["sleep"][1] != layouts["yawn"][1]

    # When sit has a lower transient paw (y=690) than walk (y=650), walk must shift up so source y=650 maps to same dest y
    sit_lower = np.zeros((h0, w0), dtype=np.uint8)
    sit_lower[150:690, 490:790] = 255
    _, g_meta2, u_scale2 = _compute_group_layouts(
        {"idle": [(Path("s.png"), sit_lower)], "walk": [(Path("w.png"), walk_alpha)]},
        w0,
        h0,
        out_size,
    )
    sit_y650 = g_meta2["sit"]["paste"][1] + (650 - g_meta2["sit"]["crop"][1]) * u_scale2
    walk_y650 = g_meta2["walk"]["paste"][1] + (650 - g_meta2["walk"]["crop"][1]) * u_scale2
    assert abs(sit_y650 - walk_y650) <= 1.0, f"ground mismatch across groups: {sit_y650} vs {walk_y650}"


def test_slowmo_compare_export_synthetic() -> None:
    with tempfile.TemporaryDirectory(prefix="laypaw_test_slowmo_") as tmp:
        root = Path(tmp)
        before = root / "before"
        after = root / "after"
        for clip, offset_x in (("play_pounce", 40), ("walk_cycle", 80)):
            (before / clip).mkdir(parents=True, exist_ok=True)
            (after / clip).mkdir(parents=True, exist_ok=True)
            for idx in range(3):
                b_img = Image.new("RGBA", (384, 384), (0, 0, 0, 0))
                a_img = Image.new("RGBA", (384, 384), (0, 0, 0, 0))
                # Draw simple sprites (before has faint trailing ghost box)
                for y in range(180, 280):
                    for x in range(offset_x + idx * 20, offset_x + idx * 20 + 60):
                        b_img.putpixel((x, y), (200, 210, 220, 255))
                        a_img.putpixel((x, y), (200, 210, 220, 255))
                    if idx > 0:
                        for x in range(offset_x + (idx - 1) * 20, offset_x + (idx - 1) * 20 + 60):
                            b_img.putpixel((x, y), (180, 190, 200, 40))
                b_img.save(before / clip / f"f_{idx:03d}.png")
                a_img.save(after / clip / f"f_{idx:03d}.png")

        out_mp4 = root / "compare_slowmo.mp4"
        res = export_slowmo_compare(before, after, out_mp4, fps=4, size=384)
        assert res.is_file() and res.stat().st_size > 1000, "expected non-empty MP4 output"


def main() -> int:
    test_motion_aware_temporal_smoothing()
    test_unified_group_scale_and_ground_alignment()
    test_slowmo_compare_export_synthetic()
    print("MATTE_CLIPS_TESTS_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
