"""Export pCubes XML headers into a portable Cubex catalog with Python 3."""
import argparse
import json
import sys
from pathlib import Path
from xml.etree import ElementTree as ET


def extract_bagua_centers(root):
    """Only the standard Bagua center markings have a desktop renderer."""
    textures = root.findall("Textures")
    bindings = root.findall("SetTextures")
    if root.findtext("Interface/Name") != "Bagua" or len(textures) != 1 or len(bindings) != 1:
        return None
    group, binding = textures[0], bindings[0]
    if (group.attrib or len(group) != 1 or group[0].tag != "Texture" or len(group[0])
            or group[0].attrib != {"Name": "Bagua", "File": r"Puzzles\Other cubes\OctoCube\Bagua.vec"}
            or binding.attrib or len(binding)):
        return None
    name, _, values = (binding.text or "").partition("=")
    if name.strip() != "Bagua" or "".join(values.split()) != "22,0,3,56,0,7,70,0,3,75,0,1,89,0,5,123,0,1":
        return None
    root.remove(group)
    root.remove(binding)
    return "bagua_centers"


def catalog(directory, geometry=False):
    if geometry:
        from pcubes_geometry import bandaged, Unsupported
        from pcubes_planes import planar
    puzzles = []
    skipped = []
    errors = []
    files = sorted(p for p in directory.rglob("*") if p.suffix.lower() == ".xml" and p.is_file())
    if not files:
        raise ValueError(f"No XML files in {directory}")
    for path in files:
        source = path.relative_to(directory).as_posix()
        try:
            from pcubes_planes import parse_xml_file
            root = parse_xml_file(path)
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
        record = {"source": source, "version": root.get("Data_Version"), "fields": fields}
        if geometry:
            try:
                appearance = extract_bagua_centers(root)
                if appearance:
                    record["appearance"] = appearance
                try:
                    definition = bandaged(root)
                except Unsupported:
                    definition = None
                if definition:
                    record["definition"] = definition
                elif result := planar(root, directory.parent / "Figures", path.parent):
                    record["definition"], record["palette"] = result
            except Unsupported as error:
                record["geometry_skip"] = str(error)
        puzzles.append(record)
    return {"schema": 1, "puzzles": puzzles, "skipped": skipped, "errors": errors}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="pCubes Puzzles directory")
    parser.add_argument("--geometry", action="store_true", help="include supported bandaged and plane-cut models")
    args = parser.parse_args()
    try:
        result = catalog(args.directory, args.geometry)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    sys.stdout.reconfigure(encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, indent=None if args.geometry else 2))
    print(", ".join(f"{len(result[key])} {key}" for key in ("puzzles", "skipped", "errors")),
          file=sys.stderr)
    if args.geometry:
        print(sum("definition" in p for p in result["puzzles"]), "models", file=sys.stderr)
    return int(bool(result["errors"]))


if __name__ == "__main__":
    sys.exit(main())
