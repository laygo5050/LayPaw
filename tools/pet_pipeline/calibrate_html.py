"""Generate a lightweight offline single-file HTML calibrator for manual rig fine-tuning."""

from __future__ import annotations

import argparse
from pathlib import Path


HTML_TEMPLATE = """<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<title>LayPaw 特征点校准器</title>
<style>
  body { font-family: "Segoe UI", "Microsoft YaHei", sans-serif; background: #f4ece1; color: #4d392b; margin: 20px; }
  .wrap { max-width: 900px; margin: 0 auto; display: grid; grid-template-columns: 520px 1fr; gap: 20px; }
  canvas { background: #fffaf3; border: 1px solid #d7c5b2; border-radius: 12px; cursor: crosshair; }
  .card { background: #fffaf3; border: 1px solid #d7c5b2; border-radius: 12px; padding: 14px; }
  button { background: #5c4636; color: #fff; border: 0; padding: 8px 14px; border-radius: 8px; cursor: pointer; margin-right: 6px; }
  pre { background: #f2e8da; padding: 10px; border-radius: 8px; font-size: 12px; overflow: auto; }
  label { display: block; margin: 8px 0; font-size: 13px; }
</style>
</head>
<body>
<h2>LayPaw 2.5D 特征点快速校准器（离线单页）</h2>
<div class="wrap">
  <canvas id="cv" width="512" height="512"></canvas>
  <div class="card">
    <label>1. 选择宠物立绘/照片：<input id="file" type="file" accept="image/*"></label>
    <label>2. 当前拖拽点：
      <select id="mode">
        <option value="eye_l">左眼中心（绿）</option>
        <option value="eye_r">右眼中心（蓝）</option>
        <option value="neck">头颈分界线（橙）</option>
      </select>
    </label>
    <label>3. 尾巴方向：
      <select id="tail">
        <option value="left">左侧 (left)</option>
        <option value="right">右侧 (right)</option>
        <option value="none">无长尾 (none)</option>
      </select>
    </label>
    <label>眼睛半径：<input id="rad" type="range" min="0.025" max="0.085" step="0.002" value="0.05"></label>
    <p>导入时传入 <code>--override overrides.json</code> 即可微调任意特殊花色。</p>
    <button id="dl">下载 overrides.json</button>
    <pre id="out"></pre>
  </div>
</div>
<script>
const cv = document.getElementById('cv'), ctx = cv.getContext('2d');
let img = null;
const st = { eye_l_x: 0.42, eye_l_y: 0.36, eye_l_rx: 0.05, eye_l_ry: 0.05, eye_r_x: 0.62, eye_r_y: 0.36, eye_r_rx: 0.05, eye_r_ry: 0.05, neck_y: 0.58, tail_side: 'left' };
function draw() {
  ctx.clearRect(0, 0, 512, 512);
  if (img) ctx.drawImage(img, 0, 0, 512, 512);
  ctx.strokeStyle = '#22c55e'; ctx.lineWidth = 2;
  ctx.beginPath(); ctx.ellipse(st.eye_l_x*512, st.eye_l_y*512, st.eye_l_rx*512, st.eye_l_ry*512, 0, 0, Math.PI*2); ctx.stroke();
  ctx.strokeStyle = '#3b82f6';
  ctx.beginPath(); ctx.ellipse(st.eye_r_x*512, st.eye_r_y*512, st.eye_r_rx*512, st.eye_r_ry*512, 0, 0, Math.PI*2); ctx.stroke();
  ctx.strokeStyle = '#f97316';
  ctx.beginPath(); ctx.moveTo(20, st.neck_y*512); ctx.lineTo(492, st.neck_y*512); ctx.stroke();
  document.getElementById('out').textContent = JSON.stringify(st, null, 2);
}
cv.addEventListener('pointerdown', (e) => {
  const r = cv.getBoundingClientRect(), x = (e.clientX - r.left)/512, y = (e.clientY - r.top)/512;
  const m = document.getElementById('mode').value;
  if (m === 'eye_l') { st.eye_l_x = +x.toFixed(4); st.eye_l_y = +y.toFixed(4); }
  else if (m === 'eye_r') { st.eye_r_x = +x.toFixed(4); st.eye_r_y = +y.toFixed(4); }
  else { st.neck_y = +y.toFixed(4); }
  draw();
});
document.getElementById('rad').oninput = (e) => {
  const v = +e.target.value; st.eye_l_rx = st.eye_l_ry = st.eye_r_rx = st.eye_r_ry = v; draw();
};
document.getElementById('tail').onchange = (e) => { st.tail_side = e.target.value; draw(); };
document.getElementById('file').onchange = (e) => {
  const f = e.target.files[0]; if (!f) return;
  const im = new Image(); im.onload = () => { img = im; draw(); }; im.src = URL.createObjectURL(f);
};
document.getElementById('dl').onclick = () => {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([JSON.stringify(st, null, 2)], {type: 'application/json'}));
  a.download = 'overrides.json'; a.click();
};
draw();
</script>
</body>
</html>
"""


def main() -> int:
    parser = argparse.ArgumentParser(description="Write offline HTML rig calibrator")
    parser.add_argument("--out", type=Path, default=Path("build/laypaw_win/calibrate.html"))
    args = parser.parse_args()
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(HTML_TEMPLATE, encoding="utf-8")
    print(f"wrote {args.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
