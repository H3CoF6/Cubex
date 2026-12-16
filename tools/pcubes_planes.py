"""Translate pCubes convex stock, plane operations and layered axes into Cubex."""
from collections import Counter
import math
import re
from xml.etree import ElementTree as ET

from pcubes_expr import Environment, Unsupported, integer, number


def check(node, attrs="", children=""):
    extra = sorted((set(node.attrib) - set(attrs.split())) |
                   {c.tag for c in node if c.tag not in children.split()})
    if extra:
        raise Unsupported(f"unsupported {node.tag} parameters: {', '.join(extra)}")


def components(text):
    values = text.strip().rstrip(";").split(";")
    if len(values) != 3:
        raise Unsupported("expected three components")
    return values


def vector(env, text):
    x, y, z = map(env.scalar, components(text))
    return [x, z, -y]


def vectors(env, text):
    dims = components(text)
    arrays = [env.array(d) for d in dims]
    length = min((len(a) for a in arrays if a), default=1)
    xs, ys, zs = [a or [env.scalar(d)]*length for d, a in zip(dims, arrays)]
    return [[x, z, -y] for x, y, z in zip(xs, ys, zs)]


def unit(v):
    length = number(math.hypot(*v))
    if not length:
        raise Unsupported("zero normal")
    return [x/length for x in v]


def plane(normal, pivot, distance):
    return {"normal": normal, "point": [number(p+d*distance) for p, d in zip(pivot, normal)]}


def stops(angle, extra, jumble):
    count = round(math.tau / angle)
    if count < 1 or abs(count * angle - math.tau) > 1e-6:
        raise Unsupported("turning increment does not divide a full turn")
    values = [i * angle for i in range(count)] + extra
    if jumble:
        for i in range(count):
            values.extend([i * angle - jumble, i * angle + jumble])
    result = []
    for v in sorted(a % math.tau for a in values):
        if not result or (v-result[-1] > 1e-4 and math.tau-v > 1e-4):
            result.append(v)
    return [math.degrees(v) for v in result]


def axes(env, group, planes, rules, selections):
    params = ("TurningAngles PlaneDistances FixedLayers AvailableAngles JumbleAngle "
              "TurnAxesWithLayer TurnAxesWithPartNo")
    check(group, params + " NormVectors", "Axis")
    entries = []
    if "NormVectors" in group.attrib:
        for normal in vectors(env, group.get("NormVectors")):
            entries.append((normal, [0, 0, 0], group.attrib))
    for axis in group:
        check(axis, params + " NormVector BaseVector")
        entries.append((vector(env, axis.get("NormVector", "1;0;0")),
                        vector(env, axis.get("BaseVector", "0;0;0")),
                        {**group.attrib, **axis.attrib}))
    for normal, pivot, attrs in entries:
        normal = unit(normal)
        distances = []
        for expr in attrs.get("PlaneDistances", "").split(";"):
            if expr.strip():
                distances.extend(env.array(expr) or [env.scalar(expr)])
        distances.sort()
        ds = [d for i, d in enumerate(distances) if not i or d-distances[i-1] > 1e-4]
        angles = [env.scalar(e) for e in attrs.get("TurningAngles", "").split(";")]
        if len(angles) == 1:
            angles *= len(ds)+1
        if len(angles) != len(ds)+1:
            raise Unsupported("wrong number of layer angles")
        fixed = {integer(env.scalar(e)) for e in attrs.get("FixedLayers", "").split(";") if e.strip()}
        if any(i < 0 or i >= len(angles) for i in fixed):
            raise Unsupported("invalid fixed layer")
        if not ds:
            raise Unsupported("axis without cuts")
        extra = [env.scalar(e) for e in attrs.get("AvailableAngles", "").split(";") if e.strip()]
        jumble = env.scalar(attrs.get("JumbleAngle", "0"))
        rule = {"normal": normal, "pivot": pivot, "distances": ds, "stops": [], "connected": []}
        for key, field in (("TurnAxesWithLayer", "follow_layer"), ("TurnAxesWithPartNo", "follow_part")):
            index = integer(env.scalar(attrs.get(key, "-1")))
            if index < -1 or (field == "follow_layer" and index >= len(angles)):
                raise Unsupported("invalid axis anchor")
            if index >= 0:
                rule[field] = index
        for i, angle in enumerate(angles):
            if i in fixed or abs(angle) < 1e-4:
                rule["stops"].append([])
                continue
            row = stops(angle, extra, jumble)
            rule["stops"].append(row)
            if len(row) < 2:
                continue
            name = f"A{len(planes)}L{i}"
            move = {"axis": len(planes), "layers": [i]}
            # A full-turn increment is used to specify only irregular stops.
            for suffix, sign in (("", -1), ("'", 1)):
                if abs(angle - math.tau) < 1e-6:
                    selections[name+suffix] = dict(move, steps=sign)
                else:
                    selections[name+suffix] = dict(move, degrees=sign*math.degrees(angle))
                    if extra or jumble:
                        selections[name+"~"+suffix] = dict(move, steps=sign)
        rules.append(rule)
        planes.append([plane(normal, pivot, d) for d in ds])


def cut_planes(env, node, planes):
    split = node.tag == "Split"
    attrs = "Color1 Color2" if split else "Color"
    if "Axis" in node.attrib:
        check(node, attrs + (" Axis From" if split else " Axis From To"))
        axis = integer(env.scalar(node.get("Axis")))
        if not 0 <= axis < len(planes) or not ("From" in node.attrib or "To" in node.attrib):
            raise Unsupported("invalid cutting axis")
        for key in ("From", "To"):
            if key in node.attrib:
                index = integer(env.scalar(node.get(key))) - 1
                if not 0 <= index < len(planes[axis]):
                    raise Unsupported("invalid cutting plane")
                yield planes[axis][index], key == "From"
    else:
        check(node, attrs, "Plane")
        if len(node) != 1:
            raise Unsupported("expected a single Plane")
        p = node[0]
        check(p, "NormVector BaseVector NormDistance")
        yield plane(unit(vector(env, p.get("NormVector", "0;0;1"))),
                    vector(env, p.get("BaseVector", "0;0;0")),
                    env.scalar(p.get("NormDistance", "0"))), True


def sub(a, b):
    return [x-y for x, y in zip(a, b)]


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    x, y, z = a
    u, v, w = b
    return [y*w-z*v, z*u-x*w, x*v-y*u]


def mesh(vertices, faces, stickers):
    # Figure includes can overwrite just a prefix of an existing coordinate array.
    used = sorted({i for face in faces for i in face})
    remap = {old: new for new, old in enumerate(used)}
    vs = [vertices[i] for i in used]
    fs = [[remap[i] for i in face] for face in faces]

    # Reject unsupported source geometry before it can invalidate a whole catalog.
    # Rust also validates standalone definitions and normalizes face winding.
    edges = Counter()
    for ids in fs:
        if len(set(ids)) != len(ids):
            raise Unsupported("repeated face vertex")
        a = vs[ids[0]]
        pairs = list(zip(ids, ids[1:]+ids[:1]))
        areas = [cross(sub(vs[i], a), sub(vs[j], a)) for i, j in pairs]
        n = unit([sum(dim) for dim in zip(*areas)])
        ds = [dot(n, sub(v, a)) for v in vs]
        if any(abs(ds[i]) > 1e-9 for i in ids):
            raise Unsupported("non-planar face")
        if (min(ds) < -1e-9 and max(ds) > 1e-9) or max(map(abs, ds)) <= 1e-9:
            raise Unsupported("non-convex or flat mesh")
        for i, j in pairs:
            edges[tuple(sorted((i, j)))] += 1
            inward = unit(cross(n, sub(vs[j], vs[i])))
            if any(dot(inward, sub(vs[k], vs[i])) < -1e-9 for k in ids):
                raise Unsupported("non-convex face")
    if any(n != 2 for n in edges.values()) or len(vs)+len(fs) != len(edges)+2:
        raise Unsupported("open or non-manifold mesh")
    return {"vertices": vs, "faces": fs, "stickers": stickers}


def part(env, node, color):
    check(node, children="Vertices Faces")
    if not node.findall("Vertices") or len(node.findall("Faces")) != 1:
        raise Unsupported("missing vertices or faces")
    vs, fs, stickers = [], [], []
    for block in node.findall("Vertices"):
        check(block, "Vectors", "Add")
        if "Vectors" in block.attrib:
            vs.extend(vectors(env, block.get("Vectors")))
        for item in block:
            check(item, "Vector")
            vs.append(vector(env, item.get("Vector", "")))
    faces = node.find("Faces")
    check(faces, children="Face")
    for face in faces:
        check(face, "Color VertexIndexes")
        ids = [integer(env.scalar(e)) for e in face.get("VertexIndexes", "").split(";")]
        if len(set(ids)) < 3 or min(ids) < 0 or max(ids) >= len(vs):
            raise Unsupported("invalid polygon indices")
        fs.append(ids)
        stickers.append(color(face.get("Color")))
    if len(fs) < 4:
        raise Unsupported("expected closed polyhedron")
    return mesh(vs, fs, stickers)


def solved_rule(root):
    procedures = root.findall("Procedures")
    if len(procedures) > 1:
        raise Unsupported("multiple Procedures")
    name = ""
    if procedures:
        check(procedures[0], "CheckSolved")
        name = procedures[0].get("CheckSolved", "").strip().lower()
    rules = {
        "": "color_directions",
        "eachcolorhassamedirection": "color_directions",
        "eachcolorhassameoroppositedirection": "color_axes",
        "eachplanehasonecolor": "monochrome_planes",
        "eachfaceconsistsofdifferentcolors": "distinct_colors",
        "checksavedstates": "color_pattern",
    }
    if name in rules:
        return rules[name]
    match = re.fullmatch(r"(eachcolorhassamedirectionor)?countuniqueplanes\s*=\s*(\d+)", name)
    if match and 0 < int(match[2]) <= 2**32-1:
        return {"directions_or_plane_count" if match[1] else "plane_count": int(match[2])}
    raise Unsupported(f"unsupported CheckSolved: {name}")


def translate(root, figures):
    if root.find("Figure") is None or not any(
            n.tag in ("SplitByAxes", "Cut", "Split") for n in root.find("Figure")):
        return None
    check(root, "Data_Version", "Interface Script Axes Figure Macros Procedures")
    solved = solved_rule(root)
    if len(root.findall("Figure")) != 1:
        raise Unsupported("multiple figures")

    def include(name):
        path = figures / "Scripts" / name
        if path.resolve().parent != figures.resolve() / "Scripts":
            raise Unsupported("invalid include")
        return path.read_text(encoding="utf-8-sig")

    env = Environment(include)
    planes, rules, selections, cuts, palette = [], [], {}, [], []

    def color(expr):
        if expr is None:
            return None
        rgb = expr.strip().upper()
        if not re.fullmatch("[0-9A-F]{6}", rgb):
            rgb = env.value(expr)
        if not isinstance(rgb, str):
            raise Unsupported("invalid face color")
        if rgb not in palette:
            palette.append(rgb)
        return palette.index(rgb)

    shape = None
    remove_bare = False
    saved = False
    for section in root:
        if section.tag == "Script":
            check(section)
            env.script(section.text or "")
        elif section.tag == "Axes":
            axes(env, section, planes, rules, selections)
        elif section.tag == "Figure":
            check(section, children="LoadFrom Part Script SplitByAxes Split Cut "
                                    "RemoveGrayParts Connect SaveSolvedState")
            for node in section:
                if node.tag == "SaveSolvedState":
                    check(node)
                    if solved != "color_pattern" or not shape:
                        raise Unsupported("unexpected SaveSolvedState")
                    saved = True
                    continue
                if node.tag == "Connect":
                    check(node, "Axis Layers")
                    axis = integer(env.scalar(node.get("Axis", "-1")))
                    layers = [int(v) for v in node.get("Layers", "").split(";")]
                    if not -1 <= axis < len(rules) or len(layers) < 2:
                        raise Unsupported("invalid Connect")
                    for rule in rules if axis == -1 else [rules[axis]]:
                        if min(layers) < 0 or max(layers) >= len(rule["stops"]):
                            raise Unsupported("connected layer out of range")
                        rule["connected"].append(layers)
                    continue
                if saved and node.tag != "RemoveGrayParts":
                    raise Unsupported("geometry after SaveSolvedState")
                if remove_bare:
                    raise Unsupported("operations after RemoveGrayParts")
                if node.tag == "LoadFrom":
                    check(node, "File")
                    path = node.get("File", "")
                    if not re.fullmatch(r"Figures\\[\w ]+\.xml", path, re.I):
                        raise Unsupported("custom figure include")
                    file = figures / path.split("\\")[-1]
                    if file.resolve().parent != figures.resolve():
                        raise Unsupported("invalid figure")
                    template = ET.parse(file).getroot()
                    if [n.tag for n in template] != ["Script", "Part"]:
                        raise Unsupported("custom figure template")
                    check(template[0])
                    env.script(template[0].text or "")
                    node = template[1]
                if node.tag == "Script":
                    check(node)
                    env.script(node.text or "")
                elif node.tag == "Part":
                    if shape is not None:
                        raise Unsupported("multiple source parts")
                    shape = part(env, node, color)
                elif shape is None:
                    raise Unsupported("cut before source part")
                elif node.tag == "SplitByAxes":
                    check(node)
                    cuts.extend(p for group in planes for p in group)
                elif node.tag == "RemoveGrayParts":
                    check(node)
                    remove_bare = True
                else:
                    for p, positive in cut_planes(env, node, planes):
                        if node.tag == "Split":
                            stickers = [color(node.get("Color2")), color(node.get("Color1"))]
                            cuts.append(dict(p, stickers=stickers))
                        else:
                            cuts.append(dict(p, keep="positive" if positive else "negative",
                                             stickers=[color(node.get("Color"))]*2))
    if not shape or not selections or not cuts:
        raise Unsupported("missing solid, cuts or turns")
    if solved == "color_pattern":
        if not saved:
            raise Unsupported("missing SaveSolvedState")
        if len(rules) < 2 or abs(sum(a*b for a, b in zip(
                rules[0]["normal"], rules[1]["normal"]))) > 1-5e-9:
            raise Unsupported("saved state requires two independent axes")
    body = {"surface": [shape], "cuts": cuts, "remove_bare": remove_bare}
    return {"version": 1, "parts": [body], "axes": rules, "selections": selections,
            "solved": solved}, palette


def planar(root, figures):
    try:
        return translate(root, figures)
    except Unsupported:
        raise
    except (ValueError, ArithmeticError, RecursionError, OSError, ET.ParseError) as exc:
        raise Unsupported(f"invalid geometry source: {exc}") from exc
