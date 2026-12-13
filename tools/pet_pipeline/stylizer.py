"""Pluggable photo-to-plush stylizer contract (offline passthrough + authorized cloud hook)."""

from __future__ import annotations

import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol


STYLE_PROMPTS = {
    "idle": (
        "Restyle this real pet photo into an adorable 3D-plush chibi desktop pet illustration "
        "on a pure solid white (#FFFFFF) background with no ground shadow. Preserve exact face shape, "
        "asymmetric fur patches, eye color, chest markings, and tail position. Soft fluffy fur, glossy eyes."
    ),
    "pet": (
        "Edit the stylized idle pet keeping identical pose, camera framing, fur markings, and pure white "
        "background; change ONLY the expression to happy closed curved eyes (^ ^), soft blush, and a small smile."
    ),
    "letter": (
        "Edit the stylized idle pet keeping identical pose, camera framing, fur markings, and pure white "
        "background; add a small cream envelope with a red heart seal held gently in the mouth."
    ),
}


@dataclass
class StylizedSet:
    idle_path: Path
    pet_path: Path | None = None
    letter_path: Path | None = None


class StylizerProvider(Protocol):
    def stylize(self, source_photo: Path, work_dir: Path) -> StylizedSet:
        ...


class OfflinePassthroughStylizer:
    """Offline zero-network stylizer: uses the user's supplied image directly."""

    def stylize(self, source_photo: Path, work_dir: Path) -> StylizedSet:
        return StylizedSet(idle_path=source_photo, pet_path=None, letter_path=None)


class CloudStylizerPlaceholder:
    """Explicit placeholder for future user-authorized cloud image generation (requires user API key/budget)."""

    def __init__(self, endpoint: str | None = None, api_key: str | None = None) -> None:
        self.endpoint = endpoint
        self.api_key = api_key

    def stylize(self, source_photo: Path, work_dir: Path) -> StylizedSet:
        if not self.api_key or not self.endpoint:
            raise RuntimeError(
                "Cloud stylization is disabled: requires explicit user authorization, endpoint, and API key."
            )
        raise NotImplementedError("Cloud stylizer request adapter not configured in offline build")


class ColabL4Stylizer:
    """User-authorized Google Colab GPU stylizer (BiRefNet matting + SDXL-Turbo plush restyle)."""

    def __init__(self, gpu: str = "L4", skip_cache: bool = False) -> None:
        self.gpu = gpu.upper()
        self.skip_cache = skip_cache

    def stylize(self, source_photo: Path, work_dir: Path) -> StylizedSet:
        runner = Path(__file__).resolve().parents[1] / "colab_pet" / "run_colab_pet.py"
        if not runner.is_file():
            raise FileNotFoundError(f"Colab orchestrator missing: {runner}")
        work_dir.mkdir(parents=True, exist_ok=True)
        cmd = [
            sys.executable,
            "-B",
            "-X",
            "utf8",
            str(runner),
            "--image",
            str(source_photo),
            "--out-dir",
            str(work_dir),
            "--gpu",
            self.gpu,
        ]
        if self.skip_cache:
            cmd.append("--skip-cache")
        subprocess.run(cmd, check=True)
        idle_path = work_dir / "plush_idle.png"
        if not idle_path.is_file():
            raise FileNotFoundError(f"Expected Colab output missing: {idle_path}")
        pet_path = work_dir / "plush_pet.png"
        return StylizedSet(
            idle_path=idle_path,
            pet_path=pet_path if pet_path.is_file() else None,
        )
