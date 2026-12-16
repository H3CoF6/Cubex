"""Export pCubes XML headers into a portable Cubex catalog with Python 3."""
import argparse
import json
import sys
from pathlib import Path
from xml.etree import ElementTree as ET


def catalog(directory):
    puzzles = []
    skipped = []
    errors = []
    files = sorted(p for p in directory.rglob("*") if p.suffix.lower() == ".xml" and p.is_file())
    if not files:
        raise ValueError(f"No XML files in {directory}")
    for path in files:
        source = path.relative_to(directory).as_posix()
        try:
            root = ET.parse(path).getroot()
        except (ET.ParseError, OSError, LookupError, ValueError) as error:
            errors.append({"source": source, "reason": str(error)})
            continue
        header = root.find("Interface")
        if header is None:
            skipped.append({"source": source, "reason": "missing Interface"})
            continue

        # Keep repeated fields and historical spellings without overwriting values.
        fields = {}
        for node in header:
            key = node.tag.lower()
            if key == "alias":
                key = "aliases"
            value = "".join(node.itertext()).strip()
            if value:
                fields.setdefault(key, []).append(value)
        if not fields.get("menu"):
            skipped.append({"source": source, "reason": "missing Menu", "fields": fields})
            continue
        puzzles.append({"source": source, "version": root.get("Data_Version"), "fields": fields})
    return {"schema": 1, "puzzles": puzzles, "skipped": skipped, "errors": errors}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="pCubes Puzzles directory")
    args = parser.parse_args()
    try:
        result = catalog(args.directory)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    sys.stdout.reconfigure(encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, indent=2))
    print(", ".join(f"{len(result[key])} {key}" for key in ("puzzles", "skipped", "errors")),
          file=sys.stderr)
    return int(bool(result["errors"]))


if __name__ == "__main__":
    sys.exit(main())
