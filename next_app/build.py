"""Create a reproducible Windows onedir bundle for the next app workspace."""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parent
DIST = ROOT / "dist"
WORK = ROOT / "build"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--clean", action="store_true", help="remove previous output")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if args.clean:
        shutil.rmtree(DIST, ignore_errors=True)
        shutil.rmtree(WORK, ignore_errors=True)

    separator = ";" if sys.platform == "win32" else ":"
    data_files = [
        (ROOT / "prototype", "prototype"),
        (ROOT / "src" / "ui" / "templates", "src/ui/templates"),
        (ROOT / "src" / "data", "src/data"),
        (ROOT / "src" / "config" / "llm_providers.yaml", "src/config"),
    ]

    command = [
        sys.executable,
        "-m",
        "PyInstaller",
        str(ROOT / "src" / "main_webview.py"),
        "--name",
        "CareerCraftAgentNext",
        "--onedir",
        "--windowed",
        "--noconfirm",
        "--distpath",
        str(DIST),
        "--workpath",
        str(WORK),
        "--specpath",
        str(WORK),
        "--exclude-module",
        "playwright",
        "--exclude-module",
        "pytest",
        "--exclude-module",
        "tkinter",
        "--hidden-import",
        "aiosqlite",
        "--hidden-import",
        "keyring.backends.Windows",
    ]
    for source, destination in data_files:
        if source.exists():
            command.extend(["--add-data", f"{source}{separator}{destination}"])

    print("Building CareerCraftAgentNext as an onedir bundle")
    return subprocess.call(command, cwd=ROOT)


if __name__ == "__main__":
    raise SystemExit(main())
