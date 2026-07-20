"""Split the legacy single-file UI into static assets for the next app workspace."""

from __future__ import annotations

import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
HTML_PATH = ROOT / "prototype" / "ui-prototype.html"
STYLE_PATH = ROOT / "prototype" / "assets" / "styles" / "app.css"
SCRIPT_PATH = ROOT / "prototype" / "assets" / "js" / "app.js"


def main() -> None:
    html = HTML_PATH.read_text(encoding="utf-8")

    style_match = re.search(r"(?s)  <style>\s*(.*?)\s*  </style>", html)
    if style_match is None:
        raise RuntimeError("Main style block was not found")

    script_matches = list(
        re.finditer(r"(?s)  <script(?![^>]*\bsrc=)[^>]*>\s*(.*?)\s*  </script>", html)
    )
    if not script_matches:
        raise RuntimeError("Inline application script was not found")
    script_match = script_matches[-1]

    STYLE_PATH.parent.mkdir(parents=True, exist_ok=True)
    SCRIPT_PATH.parent.mkdir(parents=True, exist_ok=True)
    STYLE_PATH.write_text(style_match.group(1).rstrip() + "\n", encoding="utf-8")
    SCRIPT_PATH.write_text(script_match.group(1).rstrip() + "\n", encoding="utf-8")

    html = html[: style_match.start()] + (
        '  <link rel="stylesheet" href="assets/styles/app.css">'
    ) + html[style_match.end() :]

    # Re-find after the first replacement because offsets changed.
    script_matches = list(
        re.finditer(r"(?s)  <script(?![^>]*\bsrc=)[^>]*>\s*(.*?)\s*  </script>", html)
    )
    script_match = script_matches[-1]
    html = html[: script_match.start()] + (
        '  <script src="assets/js/app.js"></script>'
    ) + html[script_match.end() :]

    HTML_PATH.write_text(html, encoding="utf-8")
    print(f"split {HTML_PATH.name} -> {STYLE_PATH.name}, {SCRIPT_PATH.name}")


if __name__ == "__main__":
    main()
