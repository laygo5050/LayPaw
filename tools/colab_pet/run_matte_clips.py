"""Local orchestrator: ephemeral Colab T4 batch BiRefNet matting for desktop pet video clips."""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
WORKER_PATH = Path(__file__).resolve().parent / "matte_clips_worker.py"
GPU_CCU_RATES = {"T4": 1.17, "L4": 1.71}


def _run(cmd: list[str], timeout: int = 120, check: bool = True) -> subprocess.CompletedProcess[str]:
    try:
        proc = subprocess.run(
            cmd,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=timeout,
            encoding="utf-8",
            errors="replace",
        )
    except subprocess.TimeoutExpired as exc:
        out = exc.stdout.decode("utf-8", errors="replace") if isinstance(exc.stdout, bytes) else (exc.stdout or "")
        err = exc.stderr.decode("utf-8", errors="replace") if isinstance(exc.stderr, bytes) else (exc.stderr or "")
        raise RuntimeError(f"Command timed out ({timeout}s): {' '.join(cmd)}\nSTDOUT:\n{out}\nSTDERR:\n{err}") from exc
    if check and proc.returncode != 0:
        raise RuntimeError(f"Command failed ({proc.returncode}): {' '.join(cmd)}\nSTDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}")
    return proc


def _run_retry(cmd: list[str], timeout: int = 180, attempts: int = 3, backoff_s: float = 3.0) -> subprocess.CompletedProcess[str]:
    last_exc: Exception | None = None
    for idx in range(attempts):
        try:
            return _run(cmd, timeout=timeout, check=True)
        except Exception as exc:
            last_exc = exc
            if idx + 1 < attempts:
                print(f"[retry {idx + 1}/{attempts - 1}] {' '.join(cmd[:3])} failed, waiting {backoff_s:.0f}s...", flush=True)
                time.sleep(backoff_s)
    assert last_exc is not None
    raise last_exc


def _upload_chunked(session: str, local_path: Path, remote_path: str, chunk_mb: int = 2) -> None:
    limit = chunk_mb * 1024 * 1024
    total = local_path.stat().st_size
    if total <= limit:
        _run_retry(["colab", "upload", "-s", session, str(local_path), remote_path], timeout=60)
        return

    n_parts = (total + limit - 1) // limit
    print(f"[upload] {local_path.name} is {total / (1024 * 1024):.1f} MB -> uploading in {n_parts} chunks...", flush=True)
    remote_parts: list[str] = []
    with tempfile.TemporaryDirectory(prefix="laypaw_up_") as tmp_dir:
        with local_path.open("rb") as src_f:
            for idx in range(n_parts):
                chunk = src_f.read(limit)
                part_file = Path(tmp_dir) / f"part_{idx:03d}.bin"
                part_file.write_bytes(chunk)
                r_part = f"/tmp/_up_part_{idx:03d}.bin"
                _run_retry(["colab", "upload", "-s", session, str(part_file), r_part], timeout=60)
                remote_parts.append(r_part)
                print(f"[upload] chunk {idx + 1}/{n_parts} done", flush=True)

    merge_py = (
        "import os\n"
        f"parts = {json.dumps(remote_parts)}\n"
        f"dst = {remote_path!r}\n"
        "with open(dst, 'wb') as out_f:\n"
        "    for p in parts:\n"
        "        with open(p, 'rb') as in_f:\n"
        "            while True:\n"
        "                buf = in_f.read(4 * 1024 * 1024)\n"
        "                if not buf: break\n"
        "                out_f.write(buf)\n"
        "        os.remove(p)\n"
        f"assert os.path.getsize(dst) == {total}, f'size mismatch: {{os.path.getsize(dst)}} != {total}'\n"
        "print('MERGE_OK', os.path.getsize(dst))\n"
    )
    _exec_py(session, merge_py, timeout=120)


def _download_chunked(session: str, remote_path: str, local_path: Path, chunk_mb: int = 2) -> None:
    limit = chunk_mb * 1024 * 1024
    prep_py = (
        "import json, os\n"
        f"src = {remote_path!r}\n"
        f"limit = {limit}\n"
        "total = os.path.getsize(src)\n"
        "parts = []\n"
        "if total > limit:\n"
        "    with open(src, 'rb') as in_f:\n"
        "        idx = 0\n"
        "        while True:\n"
        "            buf = in_f.read(limit)\n"
        "            if not buf: break\n"
        "            rp = f'/tmp/_dn_part_{idx:03d}.bin'\n"
        "            with open(rp, 'wb') as pf:\n"
        "                pf.write(buf)\n"
        "            parts.append(rp)\n"
        "            idx += 1\n"
        "print('CHUNK_META:' + json.dumps({'total': total, 'parts': parts}))\n"
    )
    out = _exec_py(session, prep_py, timeout=120)
    meta_line = next((ln for ln in out.splitlines() if ln.startswith("CHUNK_META:")), None)
    if not meta_line:
        raise RuntimeError(f"Failed to inspect remote size for {remote_path}:\n{out}")
    meta = json.loads(meta_line.split("CHUNK_META:", 1)[1])
    total = int(meta["total"])
    parts: list[str] = meta["parts"]

    if not parts:
        _run_retry(["colab", "download", "-s", session, remote_path, str(local_path)], timeout=60)
        return

    print(f"[download] {remote_path} is {total / (1024 * 1024):.1f} MB -> downloading {len(parts)} chunks...", flush=True)
    local_path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="laypaw_dn_") as tmp_dir:
        with local_path.open("wb") as out_f:
            for idx, r_part in enumerate(parts):
                l_part = Path(tmp_dir) / f"part_{idx:03d}.bin"
                _run_retry(["colab", "download", "-s", session, r_part, str(l_part)], timeout=60)
                out_f.write(l_part.read_bytes())
                print(f"[download] chunk {idx + 1}/{len(parts)} done", flush=True)
    got = local_path.stat().st_size
    if got != total:
        raise RuntimeError(f"Downloaded chunk mismatch for {local_path}: {got} != {total}")
    _exec_py(session, f"import os\nfor p in {json.dumps(parts)}:\n    if os.path.exists(p): os.remove(p)\n", timeout=30)


def _get_ccu_usage() -> tuple[float | None, float | None, int | None]:
    proc = _run(["colab", "usage"], timeout=30, check=False)
    txt = proc.stdout + "\n" + proc.stderr
    bal = re.search(r"Current balance:\s*([0-9.]+)", txt)
    rate = re.search(r"Usage rate:\s*([0-9.]+)", txt)
    act = re.search(r"Active assignments:\s*([0-9]+)", txt)
    return (
        float(bal.group(1)) if bal else None,
        float(rate.group(1)) if rate else None,
        int(act.group(1)) if act else None,
    )


def _exec_py(session: str, py_code: str, timeout: int = 45) -> str:
    with tempfile.NamedTemporaryFile("w", suffix=".py", delete=False, encoding="utf-8") as tmp:
        tmp.write(py_code)
        tmp_path = tmp.name
    try:
        proc = _run(
            ["colab", "exec", "-s", session, "-f", tmp_path, "--timeout", str(float(timeout))],
            timeout=timeout + 20,
            check=True,
        )
        return proc.stdout
    finally:
        try:
            os.unlink(tmp_path)
        except OSError:
            pass


def _run_background_and_poll(session: str, worker_args: list[str], log_path: str, done_marker: str, timeout_s: int = 600) -> str:
    argv_json = json.dumps(["python3", "-u", "/tmp/matte_clips_worker.py", *worker_args])
    launch_py = (
        "import subprocess\n"
        f"log_f = open({log_path!r}, 'wb')\n"
        f"p = subprocess.Popen({argv_json}, stdin=subprocess.DEVNULL, stdout=log_f, stderr=subprocess.STDOUT, start_new_session=True)\n"
        "log_f.close()\n"
        "print('LAUNCHED_PID', p.pid)\n"
    )
    _exec_py(session, launch_py, timeout=30)
    poll_py = (
        "from pathlib import Path\n"
        "import subprocess\n"
        f"p = Path({log_path!r})\n"
        "text = p.read_text(errors='replace') if p.is_file() else ''\n"
        "ps = subprocess.run(['pgrep', '-f', 'matte_clips_worker.py'], capture_output=True, text=True)\n"
        "print('STATE:', 'RUNNING' if ps.returncode == 0 else 'NO_WORKER')\n"
        "print('\\n'.join(text.splitlines()[-25:]))\n"
    )
    read_full_py = (
        "from pathlib import Path\n"
        f"p = Path({log_path!r})\n"
        "print(p.read_text(errors='replace') if p.is_file() else '')\n"
    )
    t0 = time.time()
    failures = 0
    while time.time() - t0 < timeout_s:
        time.sleep(10)
        try:
            tail = _exec_py(session, poll_py, timeout=35)
            failures = 0
        except Exception as exc:
            failures += 1
            print(f"[poll] warning ({failures}/3): {exc}", flush=True)
            if failures >= 3:
                raise
            continue
        if done_marker in tail:
            return _exec_py(session, read_full_py, timeout=35)
        if "NO_WORKER" in tail:
            full_log = _exec_py(session, read_full_py, timeout=35)
            if done_marker in full_log:
                return full_log
            raise RuntimeError(f"Matte worker exited unexpectedly:\n{full_log}")
    raise TimeoutError(f"Timed out after {timeout_s}s waiting for {done_marker}")


def run_matte_clips(
    input_zip: Path,
    out_zip: Path,
    billing_json: Path,
    gpu: str = "T4",
    out_size: int = 320,
    batch_size: int = 2,
) -> dict:
    gpu = gpu.upper()
    ccu_rate = GPU_CCU_RATES.get(gpu, 1.17)
    out_zip.parent.mkdir(parents=True, exist_ok=True)
    bal_before, rate_before, act_before = _get_ccu_usage()
    print(f"[meter] Before: balance={bal_before} CCU, rate={rate_before}/h, active={act_before}", flush=True)

    session = "laypaw-matte"
    meta_out = out_zip.with_name("matte_meta.json")
    t_start = time.time()
    print(f"[matte] Starting {gpu} GPU session '{session}' ({ccu_rate} CCU/h), NO Drive mount ...", flush=True)
    try:
        _run(["colab", "new", "-s", session, "--gpu", gpu], timeout=180)
        _run_retry(["colab", "upload", "-s", session, str(WORKER_PATH), "/tmp/matte_clips_worker.py"], timeout=60)
        _upload_chunked(session, input_zip, "/tmp/clips_rgb.zip")

        _run_background_and_poll(
            session,
            [
                "--input-zip", "/tmp/clips_rgb.zip",
                "--out-zip", "/tmp/clips_matted.zip",
                "--meta", "/tmp/matte_meta.json",
                "--out-size", str(out_size),
                "--batch-size", str(batch_size),
            ],
            "/tmp/laypaw_matte.log",
            "MATTE_OK",
            timeout_s=900,
        )
        print("[matte] Matting finished; downloading clips_matted.zip ...", flush=True)
        _download_chunked(session, "/tmp/clips_matted.zip", out_zip)
        _run_retry(["colab", "download", "-s", session, "/tmp/matte_meta.json", str(meta_out)], timeout=30)
    finally:
        try:
            _run(["colab", "stop", "-s", session], timeout=45, check=False)
        except Exception as exc:
            print(f"[warn] stop failed: {exc}", file=sys.stderr, flush=True)
        elapsed = time.time() - t_start
        print(f"[matte] Stopped '{session}' (runtime={elapsed:.1f}s).", flush=True)

    bal_after, rate_after, act_after = _get_ccu_usage()
    theo_ccu = round((elapsed / 3600.0) * ccu_rate, 4)
    delta = round(bal_before - bal_after, 4) if (bal_before is not None and bal_after is not None) else None
    meta = json.loads(meta_out.read_text(encoding="utf-8")) if meta_out.is_file() else {}
    report = {
        "session": session,
        "gpu_tier": f"{gpu} ({ccu_rate} CCU/h)",
        "runtime_seconds": round(elapsed, 1),
        "theoretical_ccu": theo_ccu,
        "balance_before": bal_before,
        "balance_after": bal_after,
        "api_balance_delta": delta,
        "active_assignments_after": act_after,
        "rate_after": rate_after,
        "matte_meta": meta,
    }
    billing_json.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("[meter] Report:", json.dumps(report, indent=2), flush=True)
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description="Batch BiRefNet video clip matting on ephemeral Colab GPU")
    parser.add_argument("--input-zip", type=Path, required=True)
    parser.add_argument("--out-zip", type=Path, required=True)
    parser.add_argument("--billing-json", type=Path, required=True)
    parser.add_argument("--gpu", choices=list(GPU_CCU_RATES.keys()), default="T4")
    parser.add_argument("--out-size", type=int, default=320)
    parser.add_argument("--batch-size", type=int, default=2)
    args = parser.parse_args()
    run_matte_clips(args.input_zip, args.out_zip, args.billing_json, gpu=args.gpu, out_size=args.out_size, batch_size=args.batch_size)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
