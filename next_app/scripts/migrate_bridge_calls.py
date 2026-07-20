"""Route legacy page calls through the desktop adapter compatibility facade."""

from __future__ import annotations

from pathlib import Path


APP_JS = Path(__file__).resolve().parents[1] / "prototype" / "assets" / "js" / "app.js"


def main() -> None:
    source = APP_JS.read_text(encoding="utf-8")
    source = source.replace("window.pybridge.", "window.careerApi.legacy.")
    source = source.replace("window.pybridge", "window.careerApi.ready")
    APP_JS.write_text(source, encoding="utf-8")
    print("migrated direct window.pybridge references to window.careerApi")


if __name__ == "__main__":
    main()
