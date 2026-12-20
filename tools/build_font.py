#!/usr/bin/env python3
"""Rebuild assets/cubex-cn.otf from Source Han Sans CN Regular.

Bundle the complete upstream font for arbitrary agent output.

Usage:
    python3 tools/build_font.py [path/to/SourceHanSansCN-Regular.otf]
"""

import shutil
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUTPUT = os.path.join(ROOT, "assets", "cubex-cn.otf")
DEFAULT_SOURCES = [
    os.environ.get("CUBEX_FONT_SOURCE", ""),
    "/usr/share/fonts/adobe-source-han-sans/SourceHanSansCN-Regular.otf",
    "/usr/share/fonts/opentype/source-han-sans/SourceHanSansCN-Regular.otf",
]


def find_source() -> str:
    candidates = [sys.argv[1]] if len(sys.argv) > 1 else DEFAULT_SOURCES
    for path in candidates:
        if path and os.path.isfile(path):
            return path
    raise SystemExit(
        "SourceHanSansCN-Regular.otf not found; pass its path or set CUBEX_FONT_SOURCE"
    )


def main() -> None:
    shutil.copyfile(find_source(), OUTPUT)
    print(f"wrote {OUTPUT} ({os.path.getsize(OUTPUT)} bytes)")


if __name__ == "__main__":
    main()
