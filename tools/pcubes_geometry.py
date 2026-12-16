"""Translate the declarative subset of pCubes Cubic_Bandaged without running Pascal."""
from itertools import product
import re


class Unsupported(ValueError):
    pass


def bandaged(root):
    script = root.findtext("Script", "")
    if "Cubic_Bandaged.inc" not in script:
        return None
    if [node.tag for node in root] not in (
        ["Interface", "Script", "Axes", "Figure"],
        ["Interface", "Script", "Axes", "Figure", "Macros"],
    ):
        raise Unsupported("custom puzzle structure")
    figure = root.find("Figure")
    if any(node.tag != "LoadFrom" or len(node) or set(node.attrib) != {"File"} for node in figure):
        raise Unsupported("additional geometry operations")
    files = [node.get("File") for node in figure]
    base = r"Figures\Cubic_Bandaged.xml"
    autofill = files == [r"Figures\Cubic_Bandaged_Autofill.xml", base]
    if not autofill and files != [base]:
        raise Unsupported("custom figure includes")
    axes = root.find("Axes")
    attrs = {k: "".join(v.split()) for k, v in axes.attrib.items()}
    normals = ["".join(a.get("NormVector", "").split()) for a in axes]
    if (attrs != {"TurningAngles": "Pi/2", "PlaneDistances": "D"}
            or normals != ["1;0;0", "0;1;0", "0;0;1"]
            or any(a.tag != "Axis" or len(a.attrib) != 1 or len(a) for a in axes)):
        raise Unsupported("custom axes")

    script = re.sub(r"//[^\n]*", "", script).strip()
    header = re.match(r"W\s*:=\s*0\.5\s*;\s*N\s*:=\s*(\d{1,2})\s*;\s*"
                      r"include\s+'Figures\\Scripts\\Cubic_Bandaged\.inc'\s*;\s*", script)
    if not header or not 2 <= int(header[1]) <= 15:
        raise Unsupported("unsupported header")
    n = int(header[1])
    boxes = []
    offset = header.end()
    while offset < len(script):
        call = re.compile(r"ParseTxt\s*\(\s*'([^']*)'\s*\)\s*;\s*").match(script, offset)
        if not call or not re.fullmatch(r"\s*[\da-fA-F]{3}\s*=\s*[\da-fA-F]{3}"
                                        r"(?:\s*,\s*[\da-fA-F]{3})*\s*,?\s*", call[1]):
            raise Unsupported("custom script or invalid box list")
        size, origins = call[1].split("=")
        extent = tuple(int(v, 16) for v in size.strip())
        for origin in origins.rstrip().rstrip(",").split(","):
            boxes.append((tuple(int(v, 16) for v in origin.strip()), extent))
        offset = call.end()
    return model(n, boxes, autofill)


def model(n, boxes, autofill):
    parts = []
    occupied = set()

    def add(origin, size):
        end = tuple(a + b for a, b in zip(origin, size))
        if min(size) < 1 or max(end) > n:
            raise Unsupported("box outside grid")
        for cell in product(*(range(a, b) for a, b in zip(origin, end))):
            if cell in occupied:
                raise Unsupported("overlapping boxes")
            occupied.add(cell)
        # pCubes is Z-up, front at -Y. Rotate into Cubex (+Y up, +Z front).
        x, y, z = origin
        u, v, w = end
        lo, hi = (x, z, n-v), (u, w, n-y)
        colors = [1 if u == n else None, 0 if x == 0 else None,
                  2 if w == n else None, 3 if z == 0 else None,
                  5 if y == 0 else None, 4 if v == n else None]
        body = {"surface": [{"min": [a-n/2 for a in lo], "max": [b-n/2 for b in hi],
                             "stickers": colors}]}
        if size == (1, 1, 1) and colors.count(None) == 5:
            center = [a+b-n for a, b in zip(lo, hi)]
            if center.count(0) == 2:
                body["unmarked_axis"] = center
        parts.append(body)

    for origin, size in boxes:
        add(origin, size)
    if autofill:
        for cell in product(range(n), repeat=3):
            if (0 in cell or n-1 in cell) and cell not in occupied:
                add(cell, (1, 1, 1))
    if not parts:
        raise Unsupported("empty model")

    turns = []
    for axis, faces in enumerate(("RL", "UD", "FB")):
        for sign, face in zip((1, -1), faces):
            direction = [0, 0, 0]
            direction[axis] = sign
            for first in range(1, n):
                for last in range(first, n):
                    if first == last:
                        name = face if first == 1 else f"{first}{face}"
                    elif first == 1:
                        name = face+"w" if last == 2 else f"{last}{face}w"
                    else:
                        name = f"{first}-{last}{face}"
                    turns.append({"axis": direction, "min": n/2-last, "max": n/2-first+1,
                                  "degrees": {name: -90, name+"'": 90, name+"2": -180, name+"2'": 180}})
    return {"version": 1, "parts": parts, "turns": turns}
