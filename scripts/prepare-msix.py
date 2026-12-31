#!/usr/bin/env python3
"""Stage the Trundle Windows application for an unsigned Microsoft Store MSIX.

Ported from home-energy-manager's scripts/prepare-msix.py. The frontend is
embedded in the executable by Tauri, so unlike HEM there is no dist/ to copy
— just the executable, its DLLs, the Store icons and a rendered manifest.
"""

from __future__ import annotations

import argparse
import html
import os
import re
import shutil
from pathlib import Path

ASSET_NAMES = (
    "StoreLogo.png",
    "Square44x44Logo.png",
    "Square71x71Logo.png",
    "Square150x150Logo.png",
)
TARGET_ARCHITECTURES = {
    "x86_64": "x64",
    "aarch64": "arm64",
    "i686": "x86",
}


# The Store has 2.2.0.0 from when its numbers were one higher.
FIRST_MATCHING = (2, 3, 0)


def msix_version(version: str) -> str:
    """Convert semver (optionally prefixed with v) to MSIX's four-part version.

    The Store has the same number as Trundle, with a zero after it that is the
    Store's own. Up to 1.2.0 it was one major number higher, because the Store
    takes no 0.x: 1.2.0 is 2.2.0.0 there. Anything lower than that would never
    reach those who have it, so the first version with matching numbers is 2.3.0.
    """
    core = re.split(r"[-+]", version.removeprefix("v"), maxsplit=1)[0]
    parts = core.split(".")
    if len(parts) < 3 or len(parts) > 4 or any(not part.isdigit() for part in parts):
        raise ValueError(f"version must contain 3 or 4 numeric components: {version}")
    numbers = [int(part) for part in parts]
    if any(number > 65535 for number in numbers):
        raise ValueError(f"MSIX version components must be at most 65535: {version}")
    if len(numbers) == 4 and numbers[3] != 0:
        raise ValueError("MSIX version fourth component is reserved for Store: " + version)
    if tuple(numbers[:3]) < FIRST_MATCHING:
        raise ValueError(f"the Store already has 2.2.0.0, which {version} would not replace")
    return ".".join(str(number) for number in (*numbers, 0, 0, 0, 0)[:4])


def target_architecture(target: str) -> str:
    prefix = target.split("-", maxsplit=1)[0]
    try:
        return TARGET_ARCHITECTURES[prefix]
    except KeyError as error:
        raise ValueError(f"unsupported Windows target: {target}") from error


def render_manifest(template: str, replacements: dict[str, str]) -> str:
    rendered = template
    for token, value in replacements.items():
        rendered = rendered.replace(f"__{token}__", html.escape(value, quote=True))
    unresolved = sorted(set(re.findall(r"__[A-Z_]+__", rendered)))
    if unresolved:
        raise ValueError(f"unresolved manifest tokens: {', '.join(unresolved)}")
    return rendered


def stage_msix(
    repo_root: Path,
    target: str,
    version: str,
    identity_name: str,
    publisher: str,
    publisher_display_name: str,
) -> tuple[Path, Path]:
    # The cargo workspace root is the repo root, so bundles and binaries
    # land under <repo>/target, not src-tauri/target.
    release_dir = repo_root / "target" / target / "release"
    executable = release_dir / "trundle.exe"
    template_path = repo_root / "src-tauri" / "msix" / "Package.appxmanifest"
    icons_dir = repo_root / "src-tauri" / "icons"

    required = (executable, template_path)
    missing = [str(path) for path in required if not path.exists()]
    missing.extend(str(icons_dir / name) for name in ASSET_NAMES if not (icons_dir / name).is_file())
    if missing:
        raise FileNotFoundError("required MSIX inputs are missing: " + ", ".join(missing))

    bundle_dir = release_dir / "bundle" / "msix"
    stage_dir = bundle_dir / "stage"
    if stage_dir.exists():
        shutil.rmtree(stage_dir)
    (stage_dir / "Assets").mkdir(parents=True)

    shutil.copy2(executable, stage_dir / executable.name)
    for dll in release_dir.glob("*.dll"):
        shutil.copy2(dll, stage_dir / dll.name)
    for name in ASSET_NAMES:
        shutil.copy2(icons_dir / name, stage_dir / "Assets" / name)

    manifest = render_manifest(
        template_path.read_text(encoding="utf-8"),
        {
            "IDENTITY_NAME": identity_name,
            "PUBLISHER": publisher,
            "PUBLISHER_DISPLAY_NAME": publisher_display_name,
            "VERSION": msix_version(version),
            "ARCHITECTURE": target_architecture(target),
        },
    )
    (stage_dir / "Package.appxmanifest").write_text(manifest, encoding="utf-8")

    output = bundle_dir / f"Trundle_{msix_version(version)}_{target_architecture(target)}.msix"
    return stage_dir, output


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--target", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--repo-root", type=Path, default=Path(__file__).resolve().parent.parent)
    args = parser.parse_args()

    stage_dir, output = stage_msix(
        args.repo_root.resolve(),
        args.target,
        args.version,
        os.environ.get("MSIX_IDENTITY_NAME") or "StuartHarding.Trundle",
        os.environ.get("MSIX_PUBLISHER") or "CN=5F21AFC6-B49A-4018-B7C6-75196B097C16",
        os.environ.get("MSIX_PUBLISHER_DISPLAY_NAME") or "Stuart Harding",
    )
    print(f"MSIX_STAGE={stage_dir}")
    print(f"MSIX_OUTPUT={output}")


if __name__ == "__main__":
    main()