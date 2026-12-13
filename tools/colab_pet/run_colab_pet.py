"""Local orchestrator: Free CPU cache to Google Drive + L4 GPU photo matting/stylization + mandatory cleanup."""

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
WORKER_PATH = Path(__file__).resolve().parent / "colab_worker.py"
GPU_CCU_RATES = {
    "T4": 1.17,
    "L4": 1.71,
    "A100": 7.12,
    "G4": 8.71,
    "H100": 9.93,
}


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


def _list_sessions_raw() -> str:
    proc = _run(["colab", "sessions"], timeout=30, check=False)
    return (proc.stdout + "\n" + proc.stderr).strip()


def _exec_py(session: str, py_code: str, timeout: int = 60) -> str:
    with tempfile.NamedTemporaryFile("w", suffix=".py", delete=False, encoding="utf-8") as tmp:
        tmp.write(py_code)
        tmp_path = tmp.name
    try:
        proc = _run(["colab", "exec", "-s", session, "-f", tmp_path, "--timeout", str(float(timeout))], timeout=timeout + 15, check=True)
        return proc.stdout
    finally:
        try:
            os.unlink(tmp_path)
        except OSError:
            pass


def _run_nohup_and_poll(session: str, worker_args: list[str], log_path: str, done_marker: str, timeout_s: int = 420) -> str:
    argv_json = json.dumps(["python3", "-u", "/tmp/colab_worker.py", *worker_args])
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
        "ps = subprocess.run(['pgrep', '-f', 'colab_worker.py'], capture_output=True, text=True)\n"
        "print('STATE:', 'RUNNING' if ps.returncode == 0 else 'NO_WORKER')\n"
        "print('\\n'.join(text.splitlines()[-30:]))\n"
    )
    read_full_py = (
        "from pathlib import Path\n"
        f"p = Path({log_path!r})\n"
        "print(p.read_text(errors='replace') if p.is_file() else '')\n"
    )
    t0 = time.time()
    poll_failures = 0
    while time.time() - t0 < timeout_s:
        time.sleep(10)
        try:
            tail = _exec_py(session, poll_py, timeout=35)
            poll_failures = 0
        except Exception as exc:
            poll_failures += 1
            print(f"[poll] transient poll warning ({poll_failures}/3): {exc}", flush=True)
            if poll_failures >= 3:
                raise
            continue
        if done_marker in tail:
            return _exec_py(session, read_full_py, timeout=35)
        if "Traceback" in tail and "NO_WORKER" in tail:
            full_log = _exec_py(session, read_full_py, timeout=35)
            raise RuntimeError(f"Remote worker failed on {session}:\n{full_log}")
        if "NO_WORKER" in tail:
            full_log = _exec_py(session, read_full_py, timeout=35)
            if done_marker in full_log:
                return full_log
            raise RuntimeError(f"Remote worker exited unexpectedly on {session}:\n{full_log}")
    raise TimeoutError(f"Timed out after {timeout_s}s waiting for {done_marker} on {session}")


def _stop_session_safe(session: str) -> None:
    try:
        _run(["colab", "stop", "-s", session], timeout=45, check=False)
    except Exception as exc:
        print(f"[warn] Failed stopping {session}: {exc}", file=sys.stderr)


def run_pipeline(image_path: Path, out_dir: Path, skip_cache: bool = False, gpu: str = "L4") -> dict:
    gpu = gpu.upper()
    ccu_rate = GPU_CCU_RATES.get(gpu, 1.71)
    out_dir.mkdir(parents=True, exist_ok=True)
    bal_before, rate_before, act_before = _get_ccu_usage()
    print(f"[meter] Before: balance={bal_before} CCU, rate={rate_before}/h, active={act_before}", flush=True)

    # Phase 1: Free CPU runtime (0 CCU/h) to check/cache BiRefNet & SDXL-Turbo to 20TB Drive
    if not skip_cache:
        dl_session = "laypaw-dl"
        print(f"[phase 1] Starting FREE CPU session '{dl_session}' (0 CCU/h) for Drive model cache ...", flush=True)
        try:
            _run(["colab", "new", "-s", dl_session], timeout=90)
            _run(["colab", "dfs", "mount", "-s", dl_session], timeout=90)
            _run(["colab", "upload", "-s", dl_session, str(WORKER_PATH), "/tmp/colab_worker.py"], timeout=60)
            cache_log = _run_nohup_and_poll(
                dl_session,
                ["--mode", "cache"],
                "/tmp/laypaw_cache.log",
                "CACHE_OK",
                timeout_s=600,
            )
            print("[phase 1] CPU Drive cache ready.", flush=True)
            verify_py = (
                "from pathlib import Path\n"
                "root = Path('/content/drive/MyDrive/LayPaw-Dev/models_25d')\n"
                "for rel in ('BiRefNet/config.json', 'sdxl-turbo/model_index.json', 'sdxl-turbo/unet/diffusion_pytorch_model.fp16.safetensors'):\n"
                "    fp = root / rel\n"
                "    print(rel, fp.is_file(), fp.stat().st_size if fp.is_file() else 0)\n"
            )
            ls_out = _exec_py(dl_session, verify_py, timeout=30)
            print(ls_out.strip(), flush=True)
        finally:
            _stop_session_safe(dl_session)
            print(f"[phase 1] Stopped CPU session '{dl_session}'.", flush=True)

    # Phase 2: GPU session for BiRefNet matting + SDXL-Turbo plush stylization
    gpu_session = f"laypaw-{gpu.lower()}"
    t_gpu_start = time.time()
    print(f"[phase 2] Starting {gpu} GPU session '{gpu_session}' ({ccu_rate} CCU/h) ...", flush=True)
    try:
        _run(["colab", "new", "-s", gpu_session, "--gpu", gpu], timeout=240)
        _run(["colab", "dfs", "mount", "-s", gpu_session, "--readonly"], timeout=90)
        _run(["colab", "upload", "-s", gpu_session, str(WORKER_PATH), "/tmp/colab_worker.py"], timeout=60)
        _run(["colab", "upload", "-s", gpu_session, str(image_path), "/tmp/input_photo.png"], timeout=60)

        proc_log = _run_nohup_and_poll(
            gpu_session,
            ["--mode", "process", "--input", "/tmp/input_photo.png", "--out-dir", "/tmp/laypaw_out"],
            "/tmp/laypaw_proc.log",
            "PROCESS_OK",
            timeout_s=600,
        )
        print("[phase 2] Inference finished; downloading outputs ...", flush=True)
        for fname in ("raw_matted.png", "plush_idle.png", "colab_meta.json"):
            _run(["colab", "download", "-s", gpu_session, f"/tmp/laypaw_out/{fname}", str(out_dir / fname)], timeout=60)
        _run(["colab", "download", "-s", gpu_session, "/tmp/laypaw_out/plush_pet.png", str(out_dir / "plush_pet.png")], timeout=30, check=False)
    finally:
        _stop_session_safe(gpu_session)
        t_gpu_elapsed = time.time() - t_gpu_start
        print(f"[phase 2] Stopped {gpu} GPU session '{gpu_session}' (runtime={t_gpu_elapsed:.1f}s).", flush=True)

    bal_after, rate_after, act_after = _get_ccu_usage()
    theo_ccu = round((t_gpu_elapsed / 3600.0) * ccu_rate, 4)
    actual_delta = round(bal_before - bal_after, 4) if (bal_before is not None and bal_after is not None) else None
    meta_path = out_dir / "colab_meta.json"
    meta = json.loads(meta_path.read_text(encoding="utf-8")) if meta_path.is_file() else {}
    report = {
        "gpu_session": gpu_session,
        "gpu_tier": f"{gpu} ({ccu_rate} CCU/h)",
        "runtime_seconds": round(t_gpu_elapsed, 1),
        "theoretical_ccu": theo_ccu,
        "balance_before": bal_before,
        "balance_after": bal_after,
        "api_balance_delta": actual_delta,
        "active_assignments_after": act_after,
        "rate_after": rate_after,
        "colab_meta": meta,
    }
    (out_dir / "billing_report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print("[meter] Report:", json.dumps(report, indent=2), flush=True)
    return report


def main() -> int:
    parser = argparse.ArgumentParser(description="Run LayPaw real-photo matting & plush stylization on Colab GPU")
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--out-dir", type=Path, default=ROOT / "build" / "colab_pet_test")
    parser.add_argument("--skip-cache", action="store_true")
    parser.add_argument("--gpu", choices=list(GPU_CCU_RATES.keys()), default="L4")
    args = parser.parse_args()

    run_pipeline(args.image, args.out_dir, skip_cache=args.skip_cache, gpu=args.gpu)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
