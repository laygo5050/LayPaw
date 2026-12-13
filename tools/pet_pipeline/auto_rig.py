"""Generic silhouette and eye-pair auto-rigging for arbitrary cat/dog pet images."""

from __future__ import annotations

from collections import deque
from typing import Any

import numpy as np


def _connected_components(mask: np.ndarray, min_area: int = 12, max_area: int = 25000) -> list[dict[str, Any]]:
    """Fast 4-connected component labeling on a small 2D boolean mask."""
    h, w = mask.shape
    visited = np.zeros((h, w), dtype=bool)
    comps: list[dict[str, Any]] = []
    ys_all, xs_all = np.where(mask)
    for sy, sx in zip(ys_all.tolist(), xs_all.tolist()):
        if visited[sy, sx]:
            continue
        q = deque([(sy, sx)])
        visited[sy, sx] = True
        pts_y = []
        pts_x = []
        while q:
            cy, cx = q.popleft()
            pts_y.append(cy)
            pts_x.append(cx)
            for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
                if 0 <= ny < h and 0 <= nx < w and mask[ny, nx] and not visited[ny, nx]:
                    visited[ny, nx] = True
                    q.append((ny, nx))
        area = len(pts_x)
        if min_area <= area <= max_area:
            arr_x = np.array(pts_x, dtype=np.float32)
            arr_y = np.array(pts_y, dtype=np.float32)
            x0, x1 = float(arr_x.min()), float(arr_x.max())
            y0, y1 = float(arr_y.min()), float(arr_y.max())
            comps.append({
                "area": area,
                "cx": float(arr_x.mean()),
                "cy": float(arr_y.mean()),
                "x0": x0,
                "y0": y0,
                "x1": x1,
                "y1": y1,
                "rx": max(4.0, (x1 - x0 + 1.0) * 0.5),
                "ry": max(4.0, (y1 - y0 + 1.0) * 0.5),
            })
    return comps


def _detect_tail(fg: np.ndarray, top_y: int, bot_y: int, neck_y: int, head_cx: float) -> dict[str, Any]:
    """Detect whether a tail protrudes on left, right, or neither side of the lower body."""
    h, w = fg.shape
    sub_h = max(1, bot_y - top_y)
    # Inspect middle-lower band where seated tails curl up beside the hip/body
    y_start = max(top_y + int(0.32 * sub_h), neck_y - int(0.14 * sub_h))
    y_end = min(bot_y - int(0.08 * sub_h), h)
    if y_end <= y_start + 10:
        return {"tail_side": "none", "tail_side_int": 0}

    band = fg[y_start:y_end, :]
    # Measure lateral reach and disconnected side islands
    left_reach = []
    right_reach = []
    left_gap_rows = 0
    right_gap_rows = 0
    cx_i = int(round(head_cx))

    for r in range(band.shape[0]):
        row = band[r]
        xs = np.where(row)[0]
        if xs.size == 0:
            continue
        lx = int(xs[0])
        rx = int(xs[-1])
        left_reach.append(head_cx - lx)
        right_reach.append(rx - head_cx)
        # Check if there's an air gap between main body and tail on left or right
        if lx < cx_i - 30:
            if not np.all(row[lx : min(cx_i, lx + 120)]):
                # Look for gap > 3px between lx and cx_i
                seg = row[lx:cx_i]
                false_runs = np.where(~seg)[0]
                if false_runs.size > 3 and np.any(seg[: false_runs[0]]):
                    left_gap_rows += 1
        if rx > cx_i + 30:
            seg = row[cx_i : rx + 1]
            false_runs = np.where(~seg)[0]
            if false_runs.size > 3 and np.any(seg[false_runs[-1] + 1 :]):
                right_gap_rows += 1

    if not left_reach:
        return {"tail_side": "none", "tail_side_int": 0}

    l_p90 = float(np.percentile(left_reach, 90))
    r_p90 = float(np.percentile(right_reach, 90))
    l_med = float(np.percentile(left_reach, 35))
    r_med = float(np.percentile(right_reach, 35))

    # A curled tail creates either an air gap on that side or an asymmetric bulge > 34px wider than core
    l_score = (l_p90 - r_p90) + left_gap_rows * 2.2 + max(0.0, l_p90 - l_med - 42.0) * 0.5
    r_score = (r_p90 - l_p90) + right_gap_rows * 2.2 + max(0.0, r_p90 - r_med - 42.0) * 0.5

    if left_gap_rows >= 8 and l_score > r_score + 8.0:
        side = "left"
    elif right_gap_rows >= 8 and r_score > l_score + 8.0:
        side = "right"
    elif l_score > 34.0 and l_score > r_score + 16.0:
        side = "left"
    elif r_score > 34.0 and r_score > l_score + 16.0:
        side = "right"
    else:
        return {"tail_side": "none", "tail_side_int": 0}

    # Find exact tail bounding box in fg on that side
    if side == "left":
        tx_limit = max(0, int(head_cx - min(r_p90 * 0.85, l_med * 0.95)))
        t_mask = fg[y_start:y_end, :tx_limit]
        x_off = 0
    else:
        tx_limit = min(w - 1, int(head_cx + min(l_p90 * 0.85, r_med * 0.95)))
        t_mask = fg[y_start:y_end, tx_limit:]
        x_off = tx_limit

    tys, txs = np.where(t_mask)
    if tys.size < 40:
        return {"tail_side": "none", "tail_side_int": 0}

    tx0 = float(txs.min() + x_off)
    tx1 = float(txs.max() + x_off)
    ty0 = float(tys.min() + y_start)
    ty1 = float(tys.max() + y_start)
    root_x = tx1 if side == "left" else tx0
    root_y = ty1 - 0.12 * (ty1 - ty0)

    return {
        "tail_side": side,
        "tail_side_int": -1 if side == "left" else 1,
        "tail_bbox": [tx0 / w, ty0 / h, tx1 / w, ty1 / h],
        "tail_pivot_x": root_x / w,
        "tail_pivot_y": root_y / h,
    }


def detect_pet_rig(rgba_512: np.ndarray, overrides: dict[str, Any] | None = None) -> dict[str, Any]:
    """Automatically detect eyes, head/neck boundary, and tail side on a 512x512 normalized RGBA pet."""
    h, w, _ = rgba_512.shape
    fg = rgba_512[:, :, 3] > 32
    ys, xs = np.where(fg)
    if ys.size < 100:
        raise ValueError("Cannot auto-rig empty silhouette")

    top_y, bot_y = int(ys.min()), int(ys.max())
    left_x, right_x = int(xs.min()), int(xs.max())
    sub_h = max(1, bot_y - top_y)
    sub_w = max(1, right_x - left_x)

    # Estimate head center x & head width from upper 45% of silhouette (ignoring ears/tail)
    upper_y0 = top_y + int(0.18 * sub_h)
    upper_y1 = top_y + int(0.46 * sub_h)
    upper_xs = np.where(fg[upper_y0:upper_y1, :])[1]
    head_cx = float(np.median(upper_xs)) if upper_xs.size else (left_x + right_x) * 0.5
    head_left = float(np.percentile(upper_xs, 3)) if upper_xs.size else float(left_x)
    head_right = float(np.percentile(upper_xs, 97)) if upper_xs.size else float(right_x)
    head_w = max(80.0, head_right - head_left)

    # Estimate neck_y by finding minimum central width pinch in [0.46 .. 0.66] of subject height
    pinch_y0 = top_y + int(0.46 * sub_h)
    pinch_y1 = top_y + int(0.66 * sub_h)
    best_neck_y = top_y + int(0.56 * sub_h)
    min_core_w = 1e9
    cx_i = int(round(head_cx))
    for y in range(pinch_y0, min(h, pinch_y1)):
        row = fg[y]
        if not row[max(0, min(w - 1, cx_i))]:
            continue
        # Walk left & right from center while contiguous
        lx = cx_i
        while lx > 0 and row[lx - 1]:
            lx -= 1
        rx = cx_i
        while rx < w - 1 and row[rx + 1]:
            rx += 1
        cw = rx - lx
        if cw < min_core_w and cw > head_w * 0.32:
            min_core_w = cw
            best_neck_y = y

    neck_y = best_neck_y
    head_h = max(60.0, float(neck_y - top_y))

    # --- Generic Eye-Pair Detector ---
    rgb = rgba_512[:, :, :3].astype(np.float32)
    lum = 0.299 * rgb[:, :, 0] + 0.587 * rgb[:, :, 1] + 0.114 * rgb[:, :, 2]

    # Facial search box (excludes outer ears & lower chin/collar)
    fy0 = max(0, top_y + int(0.24 * head_h))
    fy1 = min(h, neck_y - int(0.14 * head_h))
    fx0 = max(0, int(head_cx - 0.36 * head_w))
    fx1 = min(w, int(head_cx + 0.36 * head_w))

    face_fg = np.zeros((h, w), dtype=bool)
    face_fg[fy0:fy1, fx0:fx1] = fg[fy0:fy1, fx0:fx1]

    # Candidate dark eye cores (iris + pupil + dark lash)
    face_lums = lum[face_fg]
    face_med = float(np.median(face_lums)) if face_lums.size else 150.0
    dark_thresh = min(98.0, max(56.0, face_med * 0.62))
    dark_mask = face_fg & (lum < dark_thresh)

    # Also locate bright specular catchlights inside/adjacent to dark pixels (helps on dark fur patches!)
    bright_mask = face_fg & (lum > 185.0)
    bright_comps = _connected_components(bright_mask, min_area=2, max_area=220)
    dark_comps = _connected_components(dark_mask, min_area=45, max_area=4800)

    candidates: list[dict[str, Any]] = []
    for dc in dark_comps:
        aspect = dc["rx"] / max(1.0, dc["ry"])
        if aspect < 0.38 or aspect > 2.4:
            continue
        if dc["rx"] > head_w * 0.17 or dc["ry"] > head_h * 0.24:
            continue
        # Count nearby catchlights inside dark box
        has_catchlight = any(
            (dc["x0"] - 6.0 <= bc["cx"] <= dc["x1"] + 6.0)
            and (dc["y0"] - 6.0 <= bc["cy"] <= dc["y1"] + 6.0)
            for bc in bright_comps
        )
        # Compact circularity score
        bbox_area = max(1.0, (2.0 * dc["rx"]) * (2.0 * dc["ry"]))
        fill_ratio = dc["area"] / bbox_area
        size_prior = np.exp(-(((dc["rx"] / w) - 0.052) / 0.032) ** 2)
        score = (1.8 if has_catchlight else 0.7) * (0.4 + fill_ratio) * size_prior
        candidates.append({**dc, "score": float(score), "has_catchlight": has_catchlight})

    # If a dark fur patch merged an eye with fur, allow tight catchlight pairs with local dark rings
    for bc in bright_comps:
        bx, by = int(round(bc["cx"])), int(round(bc["cy"]))
        r_chk = 18
        sub_l = lum[max(0, by - r_chk) : min(h, by + r_chk), max(0, bx - r_chk) : min(w, bx + r_chk)]
        if sub_l.size > 0 and np.mean(sub_l < 85.0) > 0.25:
            if not any(abs(c["cx"] - bc["cx"]) < 24 and abs(c["cy"] - bc["cy"]) < 24 for c in candidates):
                candidates.append({
                    "area": 320,
                    "cx": bc["cx"],
                    "cy": bc["cy"] + 4.0,
                    "x0": bc["cx"] - 20.0,
                    "y0": bc["cy"] - 16.0,
                    "x1": bc["cx"] + 20.0,
                    "y1": bc["cy"] + 24.0,
                    "rx": 21.0,
                    "ry": 22.0,
                    "score": 0.95,
                    "has_catchlight": True,
                })

    best_pair: tuple[dict[str, Any], dict[str, Any]] | None = None
    best_pair_score = -1.0

    for i in range(len(candidates)):
        a = candidates[i]
        for j in range(i + 1, len(candidates)):
            b = candidates[j]
            left, right = (a, b) if a["cx"] < b["cx"] else (b, a)
            # Must straddle facial center reasonably
            if left["cx"] >= head_cx + 12.0 or right["cx"] <= head_cx - 12.0:
                continue
            dx = right["cx"] - left["cx"]
            dy = right["cy"] - left["cy"]
            if dx < head_w * 0.20 or dx > head_w * 0.60:
                continue
            if abs(dy) / max(1.0, dx) > 0.42:
                continue
            ratio = left["rx"] / max(1.0, right["rx"])
            if ratio < 0.55 or ratio > 1.80:
                continue
            mid_err = abs(((left["cx"] + right["cx"]) * 0.5) - head_cx) / head_w
            if mid_err > 0.16:
                continue
            sym_score = (1.0 - mid_err * 3.0) * (1.0 - abs(1.0 - ratio) * 0.4)
            total = (left["score"] + right["score"]) * max(0.2, sym_score)
            if total > best_pair_score:
                best_pair_score = total
                best_pair = (left, right)

    if best_pair is not None:
        el, er = best_pair
        # Clamp detected eye radii to plausible plush proportions so lashes/brows don't over-inflate
        def clean_eye(c: dict[str, Any]) -> dict[str, float]:
            rx = float(np.clip(c["rx"], 0.038 * w, 0.068 * w))
            ry = float(np.clip(c["ry"], 0.038 * h, 0.068 * h))
            return {"cx": c["cx"] / w, "cy": c["cy"] / h, "rx": rx / w, "ry": ry / h}

        eye_l = clean_eye(el)
        eye_r = clean_eye(er)
        confidence = float(np.clip(best_pair_score / 2.2, 0.45, 0.98))
    else:
        # Safe anatomical fallback
        eye_y = (top_y + 0.52 * head_h) / h
        eye_l = {"cx": (head_cx - 0.165 * head_w) / w, "cy": eye_y, "rx": 0.052, "ry": 0.052}
        eye_r = {"cx": (head_cx + 0.165 * head_w) / w, "cy": eye_y, "rx": 0.052, "ry": 0.052}
        confidence = 0.25

    tail_info = _detect_tail(fg, top_y, bot_y, neck_y, head_cx)

    rig: dict[str, Any] = {
        "version": 2,
        "size": w,
        "head_pivot_x": round(head_cx / w, 4),
        "head_pivot_y": round(neck_y / h, 4),
        "tail_pivot_x": round(float(tail_info.get("tail_pivot_x", 0.22)), 4),
        "tail_pivot_y": round(float(tail_info.get("tail_pivot_y", 0.72)), 4),
        "tail_side": tail_info["tail_side"],
        "tail_side_int": tail_info["tail_side_int"],
        "tail_bbox": tail_info.get("tail_bbox"),
        "bell_pivot_x": round(head_cx / w, 4),
        "bell_pivot_y": round(min(0.85, (neck_y + 0.06 * sub_h) / h), 4),
        "paws_ground_y": round(min(0.95, bot_y / h), 4),
        "eye_l_x": round(eye_l["cx"], 4),
        "eye_l_y": round(eye_l["cy"], 4),
        "eye_l_rx": round(eye_l["rx"], 4),
        "eye_l_ry": round(eye_l["ry"], 4),
        "eye_r_x": round(eye_r["cx"], 4),
        "eye_r_y": round(eye_r["cy"], 4),
        "eye_r_rx": round(eye_r["rx"], 4),
        "eye_r_ry": round(eye_r["ry"], 4),
        "max_gaze_shift": round(float(min(eye_l["rx"], eye_r["rx"]) * 0.28), 4),
        "neck_y": round(neck_y / h, 4),
        "head_cx": round(head_cx / w, 4),
        "top_y": round(top_y / h, 4),
        "auto_confidence": round(confidence, 3),
    }

    if overrides:
        for k in (
            "eye_l_x", "eye_l_y", "eye_l_rx", "eye_l_ry",
            "eye_r_x", "eye_r_y", "eye_r_rx", "eye_r_ry",
            "neck_y", "head_pivot_x", "head_pivot_y", "tail_side",
        ):
            if k in overrides and overrides[k] is not None:
                rig[k] = overrides[k]
        if rig["tail_side"] == "left":
            rig["tail_side_int"] = -1
        elif rig["tail_side"] == "right":
            rig["tail_side_int"] = 1
        else:
            rig["tail_side_int"] = 0

    return rig
