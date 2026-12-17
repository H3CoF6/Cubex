"""Translate pCubes convex stock, plane operations and layered axes into Cubex."""
from collections import Counter
from functools import lru_cache
from pathlib import Path
import math
import re
from xml.etree import ElementTree as ET

from pcubes_expr import Environment, Unsupported, integer, number


def canonical_tag(name):
    if not any(ch.isdigit() for ch in name):
        return name
    plain = "".join(ch for ch in name if not ch.isdigit())
    known = {"SplitByAxes", "Split", "Cut", "Turn", "Transfer", "Hide", "HideAll",
             "HideContaining", "ShowAll", "InvertVisibility", "RemoveAllVisible",
             "RemoveGrayParts", "RemoveContaining", "Connect", "SaveSolvedState",
             "ExecMacro", "LoadFrom", "Circle", "Cylinder", "Part", "Macro", "Script",
             "Axes", "Axis", "Procedures", "Face", "Vertices", "Faces", "Add", "Vector"}
    return plain if plain in known else name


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
    values = []
    if angle:
        count = round(math.tau / angle)
        if count < 1 or abs(count * angle - math.tau) > 1e-6:
            raise Unsupported("turning increment does not divide a full turn")
        values.extend(i * angle for i in range(count))
    values.extend(extra)
    if jumble:
        count = round(math.tau / jumble) if not angle else count
        if angle:
            for i in range(count):
                values.extend([i * angle - jumble, i * angle + jumble])
    result = []
    for v in sorted(a % math.tau for a in values):
        if not result or (v-result[-1] > 1e-4 and math.tau-v > 1e-4):
            result.append(v)
    return [math.degrees(v) for v in result]


def axes(env, group, planes, rules, selections, pivots):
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
        if len(angles) >= len(ds)+1:
            angles = angles[:len(ds)+1]
        else:
            angles += [0.] * (len(ds)+1 - len(angles))
        fixed = {integer(env.scalar(e)) for e in attrs.get("FixedLayers", "").split(";") if e.strip()}
        fixed = {i for i in fixed if 0 <= i < len(angles)}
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
        pivots.append(pivot)


def cut_planes(env, node, planes, pivots):
    split = node.tag == "Split"
    attrs = "Color1 Color2 InvisibleEdges1 InvisibleEdges2" if split else "Color InvisibleEdges"
    if "Axis" in node.attrib:
        check(node, attrs + " Axis From" + (" To" if "To" in node.attrib else ""))
        axis = integer(env.scalar(node.get("Axis")))
        if not 0 <= axis < len(planes) or not ("From" in node.attrib or "To" in node.attrib):
            raise Unsupported("invalid cutting axis")
        for key in ("From", "To"):
            if key in node.attrib:
                index = integer(env.scalar(node.get(key))) - 1
                count = len(planes[axis])
                if index < 0 or index > count:
                    raise Unsupported("invalid cutting plane")
                if index == count:
                    # Outermost layer boundary: pCubes INFINITE_LAYER_DISTANCE = 1000.
                    normal = planes[axis][0]["normal"] if count else [0., 0., 1.]
                    pivot = pivots[axis]
                    yield {"normal": normal,
                           "point": [pivot[j] + normal[j] * 1000. for j in range(3)]}, key == "From"
                    continue
                yield planes[axis][index], key == "From"
    else:
        check(node, attrs, "Plane")
        if len(node) != 1:
            raise Unsupported("expected a single Plane")
        p = node[0]
        normal = vector(env, p.get("NormVector", "0;0;1"))
        pivot = vector(env, p.get("BaseVector", "0;0;0"))
        if "NormVector" in p.attrib:
            check(p, "NormVector BaseVector NormDistance")
        else:
            # Nested form: <Plane><NormVector X=.. /><NormDistance>..</NormDistance></Plane>.
            check(p, "BaseVector", "NormVector NormDistance")
            nv = p.find("NormVector")
            if nv is None:
                normal = [0., 0., 1.]
            elif "X" in nv.attrib or "Y" in nv.attrib or "Z" in nv.attrib:
                check(nv, "X Y Z")
                normal = vector(env, ";".join(nv.get(k, "0") for k in "XYZ"))
            else:
                normal = vector(env, nv.text or nv.get("Vector", "0;0;1"))
            nd = p.find("NormDistance")
            if nd is not None:
                check(nd)
                distance = env.scalar(nd.text or "0")
            else:
                distance = env.scalar(p.get("NormDistance", "0"))
            yield plane(unit(normal), pivot, distance), True
            return
        yield plane(unit(normal), pivot, env.scalar(p.get("NormDistance", "0"))), True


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

    validate_mesh(tuple(map(tuple, vs)), tuple(map(tuple, fs)))
    return {"vertices": vs, "faces": fs, "stickers": stickers}


# The same geodesic mesh can be loaded hundreds of times with different colors.
@lru_cache(maxsize=32)
def validate_mesh(vs, fs):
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


def inline(nodes, env, macros, depth=0):
    """Expand ExecMacro and Script nodes inside a Part's Vertices or Faces."""
    if depth > 32:
        raise Unsupported("nested part macro limit exceeded")
    for node in nodes:
        env.consume()
        if node.tag == "Macro":
            if set(node.attrib) != {"Name"}:
                raise Unsupported("invalid part macro")
            macros[node.get("Name").strip().lower()] = node
        elif node.tag == "ExecMacro":
            names = node.get("MacroName", "").lower().split()
            if not names or len(node) or any(name not in macros for name in names):
                raise Unsupported("unknown part macro")
            repeat = integer(env.scalar(node.get("Repeat", "1")))
            bind_arguments(node, env, ("Repeat", "MacroName"))
            for _ in range(repeat):
                for name in names:
                    env.consume()
                    yield from inline(macros[name], env, macros, depth+1)
        elif node.tag == "Script":
            check(node)
            env.script(node.text or "")
        else:
            yield node


def index_list(env, text):
    """VertexIndexes may be numeric expressions or a string variable holding
    semicolon-separated indices, as pCubes recursively splits string results."""
    raw = text.strip()
    if not raw:
        return []
    try:
        value = env.value(text)
        if isinstance(value, str):
            return index_list(env, value)
    except (Unsupported, ValueError):
        pass
    try:
        values = [env.scalar(e) for e in raw.split(";") if e.strip()]
    except Unsupported:
        raise Unsupported("invalid polygon indices")
    return [integer(v) for v in values]


def part(env, node, color, macros=None):
    if macros is None:
        macros = {}
    check(node, children="Vertices Faces")
    if not node.findall("Vertices") or len(node.findall("Faces")) != 1:
        raise Unsupported("missing vertices or faces")
    vs, fs, stickers = [], [], []
    for block in node.findall("Vertices"):
        check(block, "Vectors", "Add ExecMacro Script Macro Vector")
        if "Vectors" in block.attrib:
            vs.extend(vectors(env, block.get("Vectors")))
        for item in inline(block, env, macros):
            if item.get("Vector") is not None:
                check(item, "Vector")
                vs.append(vector(env, item.get("Vector", "")))
            else:
                check(item, "X Y Z")
                vs.append([env.scalar(item.get("X", "0")), env.scalar(item.get("Z", "0")),
                           -env.scalar(item.get("Y", "0"))])
    faces = node.find("Faces")
    check(faces, children="Face ExecMacro Script Macro")
    hidden = []
    for face in inline(faces, env, macros):
        check(face, "Color VertexIndexes InvisibleEdges")
        mask = integer(env.scalar(face.get("InvisibleEdges", "0")))
        hidden.append(mask)
        ids = index_list(env, face.get("VertexIndexes", ""))
        if len(set(ids)) < 3 or min(ids) < 0 or max(ids) >= len(vs):
            raise Unsupported("invalid polygon indices")
        fs.append(ids)
        stickers.append(color(face.get("Color")))
    if len(fs) < 4:
        raise Unsupported("expected closed polyhedron")
    shape = mesh(vs, fs, stickers)
    if any(hidden):
        shape["hidden_edges"] = [[i for i in range(len(face)) if mask & (1 << i)]
                                 for mask, face in zip(hidden, fs)]
    return shape


def round_part(env, node, color):
    cylinder = node.tag == "Cylinder"
    check(node, "Radius Color Base " + ("Top BaseColor TopColor" if cylinder else "Center"),
          "Base Top" if cylinder else "Base Center")

    def endpoint(name, default):
        child = node.find(name)
        value = node.get(name, default)
        paint = node.get(name + "Color")
        if child is not None:
            check(child, "X Y Z Color" if cylinder else "X Y Z")
            if len(node.findall(name)) > 1 or (name in node.attrib and any(
                    axis in child.attrib for axis in "XYZ")):
                raise Unsupported("ambiguous endpoint")
            if name not in node.attrib:
                value = ";".join(child.get(axis, "0") for axis in "XYZ")
            if paint is None:
                paint = child.get("Color")
        return vector(env, value), color(paint)

    base, bottom = endpoint("Base", "" if cylinder else "0;0;0")
    end, top = endpoint("Top", "") if cylinder else endpoint("Center", "1;0;0")
    radius = env.scalar(node.get("Radius", "0"))
    if radius <= 1e-9 or math.dist(base, end) <= 1e-9:
        raise Unsupported("degenerate round part")
    shape = {"base": base, "radius": radius, "sticker": color(node.get("Color"))}
    if cylinder:
        shape.update(top=end, caps=[bottom, top])
    else:
        shape.update(center=end)
    return shape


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


def bind_arguments(node, env, reserved):
    for key, expr in node.attrib.items():
        if key in reserved:
            continue
        if not re.fullmatch(r"[A-Za-z_]\w*", key):
            raise Unsupported("invalid geometry argument")
        env.values[key.lower()] = env.value(expr)


def figure_file(name, figures, puzzle_dir):
    path = Path(name.strip().replace("\\", "/"))
    if path.is_absolute() or path.suffix.lower() != ".xml":
        raise Unsupported("invalid figure path")
    roots = [figures.resolve()]
    candidates = [figures.joinpath(*path.parts[1:])] if path.parts[0].lower() == "figures" else []
    if puzzle_dir is not None:
        roots.append((figures.parent / "Puzzles").resolve())
        candidates.extend([figures.parent / path, puzzle_dir / path])
    for candidate in candidates:
        file = candidate.resolve()
        if any(file.is_relative_to(root) for root in roots) and file.is_file():
            return file
    raise Unsupported("missing or inaccessible figure")


def expand(section, env, figures, macros, depth=0, puzzle_dir=None):
    """Inline geometry macros in source order, sharing variables as pCubes does."""
    if depth > 32:
        raise Unsupported("nested figure limit exceeded")
    for raw in section:
        node = raw
        env.consume()
        tag = canonical_tag(node.tag)
        if tag != node.tag:
            # pCubes ignores stray digits in tag names only when the XML has them;
            # treat the intended operation consistently with surrounding entries.
            node.tag = tag
        if node.tag == "Macro":
            if set(node.attrib) != {"Name"}:
                raise Unsupported("invalid geometry macro")
            macros[node.get("Name").strip().lower()] = node
        elif node.tag == "ExecMacro":
            names = node.get("MacroName", "").lower().split()
            if not names or len(node) or any(name not in macros for name in names):
                raise Unsupported("unknown geometry macro")
            repeat = integer(env.scalar(node.get("Repeat", "1")))
            bind_arguments(node, env, ("Repeat", "MacroName"))
            for _ in range(repeat):
                for name in names:
                    env.consume()
                    yield from expand(macros[name], env, figures, macros, depth+1, puzzle_dir)
        elif node.tag == "LoadFrom":
            if len(node):
                raise Unsupported("nested LoadFrom content")
            file = figure_file(node.get("File", ""), figures, puzzle_dir)
            bind_arguments(node, env, ("File",))
            template = ET.parse(file).getroot()
            yield from expand(template, env, figures, macros, depth+1, puzzle_dir)
        elif depth and node.tag in ("Programmer", "Added", "Link"):
            check(node)
        elif node.tag == "Script":
            check(node)
            env.script(node.text or "")
        else:
            yield node


def selection(env, node, rules):
    axis = integer(env.scalar(node.get("Axis", "0")))
    if not 0 <= axis < len(rules):
        raise Unsupported("invalid construction axis")
    n = len(rules[axis]["stops"])
    layers = set()

    def add(lo, hi):
        if hi < 0 or lo >= n or lo > hi:
            return
        layers.update(range(max(0, lo), min(n-1, hi)+1))

    if "From" in node.attrib or "To" in node.attrib:
        add(integer(env.scalar(node.get("From", "0"))),
            integer(env.scalar(node.get("To", str(n-1)))))
    if "Layer" in node.attrib:
        i = integer(env.scalar(node.get("Layer")))
        add(i, i)
    if "Layers" in node.attrib:
        if layers and node.tag == "Hide":
            raise Unsupported("combined hide selectors")
        for expr in node.get("Layers").split(";"):
            if expr.strip():
                bounds = [integer(env.scalar(x)) for x in expr.split("-", 1)]
                add(bounds[0], bounds[-1])
    return {"axis": axis, "layers": sorted(layers)}


def construction(env, node, rules):
    simple = {"HideAll": "hide_all", "ShowAll": "show_all",
              "InvertVisibility": "invert_visibility", "RemoveGrayParts": "remove_bare",
              "RemoveAllVisible": "remove_visible"}
    if node.tag in simple:
        check(node)
        return simple[node.tag]
    if node.tag in ("HideContaining", "RemoveContaining"):
        check(node, "Vectors Vector")
        points = [p for key in ("Vectors", "Vector") if key in node.attrib
                  for p in vectors(env, node.get(key))]
        if not points:
            raise Unsupported("missing construction points")
        return {("hide_containing" if node.tag == "HideContaining" else "remove_containing"): points}
    if node.tag == "Hide":
        if "Axis" in node.attrib:
            check(node, "Axis Layer Layers From To")
            return {"hide_layers": dict(selection(env, node, rules), any="Layers" in node.attrib)}
        check(node, children="Plane")
        if len(node) != 1:
            raise Unsupported("missing hide plane")
        p, _ = next(cut_planes(env, node, [], []))
        return {"hide_negative": p}
    if node.tag == "Undo":
        check(node, "Repeat")
        count = integer(env.scalar(node.get("Repeat", "1")))
        if count < 0:
            raise Unsupported("negative Undo")
        return {"undo_up_to": count}
    if node.tag == "Turn":
        angle = number(math.degrees(env.scalar(node.get("Angle", "0"))))
        if "NormVector" in node.attrib:
            check(node, "NormVector BaseVector Angle")
            return {"rotate": {"normal": unit(vector(env, node.get("NormVector"))),
                               "pivot": vector(env, node.get("BaseVector", "0;0;0")),
                               "degrees": angle}}
        check(node, "Axis Layer Layers From To Angle")
        return {"turn": dict(selection(env, node, rules), degrees=angle, snap=True)}
    if node.tag == "Transfer":
        check(node, "Vector")
        return {"translate": vector(env, node.get("Vector", ""))}
    raise Unsupported(f"unsupported Figure operation: {node.tag}")


def translate(root, figures, puzzle_dir=None):
    if root.find("Figure") is None:
        return None
    for section in root:
        section.tag = canonical_tag(section.tag)
    for child in root.iter():
        if child is not root:
            child.tag = canonical_tag(child.tag)
    check(root, "Data_Version", "Interface Script Axes Figure Macros Procedures Textures SetTextures")
    solved = solved_rule(root)
    if len(root.findall("Figure")) != 1:
        raise Unsupported("multiple figures")

    def include(name):
        relative = Path(name.strip().replace("\\", "/"))
        roots = [figures.resolve(), (figures.parent / "Puzzles").resolve()]
        candidates = []
        if relative.parts and relative.parts[0].lower() == "figures":
            candidates.append((figures / Path(*relative.parts[1:])).resolve())
        elif relative.parts and relative.parts[0].lower() == "puzzles":
            candidates.append((figures.parent / relative).resolve())
        else:
            candidates.append((figures / "Scripts" / relative).resolve())
        for candidate in candidates:
            if any(candidate.is_relative_to(root) for root in roots) and candidate.is_file():
                return candidate.read_text(encoding="utf-8-sig", errors="replace")
        raise Unsupported("invalid include")

    env = Environment(include)
    planes, rules, selections, ops, palette, pivots = [], [], {}, [], [], []

    def color(expr):
        if expr is None:
            return None
        rgb = expr.strip().upper()
        if not re.fullmatch("[0-9A-F]{6}", rgb):
            rgb = env.value(expr)
        if isinstance(rgb, str):
            text = rgb.strip()
            if re.fullmatch(r"-\d+", text):
                if int(text) in (-1, -2):
                    return None
                raise Unsupported("invalid face color")
        if isinstance(rgb, (int, float)):
            if int(rgb) in (-1, -2):
                return None
            if 0 <= rgb <= 0xFFFFFF:
                rgb = f"{int(rgb):06X}"
        if not isinstance(rgb, str):
            raise Unsupported("invalid face color")
        rgb = rgb.upper()
        if len(rgb) > 6 and re.fullmatch("[0-9A-F]+", rgb):
            # StrToColor reads the first six hexadecimal characters.
            rgb = rgb[:6]
        if not re.fullmatch("[0-9A-F]{6}", rgb):
            raise Unsupported("invalid face color")
        if rgb not in palette:
            palette.append(rgb)
        return palette.index(rgb)

    added = False
    dynamic = False
    saved = False
    macros = {}
    for section in root:
        section.tag = canonical_tag(section.tag)
        if section.tag == "Script":
            check(section)
            env.script(section.text or "")
        elif section.tag == "Axes":
            axes(env, section, planes, rules, selections, pivots)
        elif section.tag == "Figure":
            if section.attrib:
                raise Unsupported("custom Figure attributes")
            for node in expand(section, env, figures, macros, puzzle_dir=puzzle_dir):
                if node.tag == "SaveSolvedState":
                    check(node)
                    if solved != "color_pattern" or not added:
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
                # Rigid transforms move the goal and its reference axes together.
                rigid = node.tag == "Transfer" or (node.tag == "Turn" and "NormVector" in node.attrib)
                if saved and node.tag != "RemoveGrayParts" and not rigid:
                    raise Unsupported("geometry after SaveSolvedState")
                if node.tag in ("Part", "Cylinder", "Circle"):
                    if node.tag == "Part":
                        shape = part(env, node, color, macros)
                    else:
                        shape = round_part(env, node, color)
                    ops.append({"add": shape})
                    added = True
                elif node.tag == "SplitByAxes":
                    check(node)
                    if not added:
                        raise Unsupported("split before source part")
                    if dynamic:
                        ops.append("split_by_axes")
                    else:
                        ops.extend({"cut": p} for group in planes for p in group)
                elif node.tag in ("Cut", "Split"):
                    if not added:
                        raise Unsupported("cut before source part")
                    for p, positive in cut_planes(env, node, planes, pivots):
                        if node.tag == "Split":
                            args = {"stickers": [color(node.get("Color2")), color(node.get("Color1"))]}
                        else:
                            args = {"keep": "positive" if positive else "negative",
                                    "stickers": [color(node.get("Color"))]*2}
                        suffixes = ("2", "1") if node.tag == "Split" else ("", "")
                        masks = [integer(env.scalar(node.get("InvisibleEdges" + k, "0")))
                                 for k in suffixes]
                        if any(m < -1 or m > 0xffffffff for m in masks):
                            raise Unsupported("invalid cut edge mask")
                        if any(masks):
                            args["hide_rim"] = [bool(m) if m in (0, -1) else m for m in masks]
                        if dynamic and "Axis" in node.attrib:
                            axis = integer(env.scalar(node.get("Axis")))
                            index = next(
                                (i for i, item in enumerate(planes[axis]) if item is p),
                                None)
                            if index is None:
                                ops.append({"cut": dict(p, **args)})
                            else:
                                ops.append({"cut_axis": dict(args, axis=axis, plane=index)})
                        else:
                            ops.append({"cut": dict(p, **args)})
                else:
                    op = construction(env, node, rules)
                    if isinstance(op, dict) and ("hide_layers" in op or "turn" in op):
                        selected = op.get("hide_layers", op.get("turn"))
                        if not selected["layers"]:
                            continue
                    dynamic |= node.tag in ("Transfer", "Turn")
                    ops.append(op)
    if not added or not selections:
        raise Unsupported("missing solid or turns")
    if solved == "color_pattern":
        if not saved:
            raise Unsupported("missing SaveSolvedState")
        if len(rules) < 2 or abs(sum(a*b for a, b in zip(
                rules[0]["normal"], rules[1]["normal"]))) > 1-5e-9:
            raise Unsupported("saved state requires two independent axes")
    definition = {"version": 1, "axes": rules, "selections": selections, "solved": solved}
    # Preserve compact definitions for existing static stock.
    bare = ops[-1] == "remove_bare"
    middle = ops[1:-1] if bare else ops[1:]
    if "add" in ops[0] and all(isinstance(op, dict) and "cut" in op for op in middle):
        definition["parts"] = [{"surface": [ops[0]["add"]], "cuts": [op["cut"] for op in middle],
                                "remove_bare": bare}]
    else:
        definition["builder"] = ops
    return definition, palette


def planar(root, figures, puzzle_dir=None):
    try:
        return translate(root, figures, puzzle_dir)
    except Unsupported:
        raise
    except (ValueError, ArithmeticError, RecursionError, OSError, ET.ParseError) as exc:
        raise Unsupported(f"invalid geometry source: {exc}") from exc
