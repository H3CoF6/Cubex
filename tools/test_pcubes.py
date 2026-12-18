import math
from pathlib import Path
import unittest
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET

from pcubes_expr import Environment, Unsupported
from pcubes_planes import expand, planar, round_part, part


class Geometry(unittest.TestCase):
    def test_bagua_macro_counter(self):
        env = Environment()
        env.script("Id := 0; Inc(Id);")
        self.assertEqual(env.scalar("Id"), 1)
        with self.assertRaises(Unsupported):
            env.script("Inc(Unknown);")

    def test_round_parts(self):
        env = Environment()
        env.script("R := 2;")
        cylinder = ET.fromstring("""
            <Cylinder Radius="R/2" Base="0;1;0" Color="red">
              <Base Color="blue"/><Top X="1" Z="R" Color="white"/>
            </Cylinder>""")
        self.assertEqual(round_part(env, cylinder, lambda c: c),
                         dict(radius=1, base=[0, 0, -1], top=[1, 2, 0],
                              caps=["blue", "white"], sticker="red"))
        disk = ET.fromstring('<Circle Radius="R" Center="0;0;-1"/>')
        self.assertEqual(round_part(env, disk, lambda c: c)["center"], [0, -1, 0])
        for key, value in (("Radius", "0"), ("Center", "0;0;0")):
            with self.assertRaises(Unsupported):
                round_part(env, ET.Element("Circle", {"Radius": "1", key: value}), lambda c: c)
        # pCubes ignores unknown Circle attributes such as Texture.
        self.assertEqual(round_part(env, ET.Element("Circle", {
            "Radius": "1", "Texture": "1"}), lambda c: c)["radius"], 1)

    def test_uncolored_stock_faces(self):
        root = ET.fromstring("""
          <xml>
            <Axes PlaneDistances="0" TurningAngles="Pi/2">
              <Axis NormVector="0;0;1"/>
            </Axes>
            <Figure><Part><Vertices>
              <Add Vector="0;0;0"/><Add Vector="1;0;0"/>
              <Add Vector="0;1;0"/><Add Vector="0;0;1"/>
            </Vertices><Faces>
              <Face Color="-1" VertexIndexes="0;1;2"/>
              <Face Color="-1" VertexIndexes="0;1;3"/>
              <Face Color="-1" VertexIndexes="0;2;3"/>
              <Face Color="-1" VertexIndexes="1;2;3"/>
            </Faces></Part></Figure>
          </xml>""")
        definition, colors = planar(root, Path("."))
        self.assertEqual(colors, [])
        self.assertEqual(definition["parts"][0]["surface"][0]["stickers"],
                         [None, None, None, None])

    def test_face_masks(self):
        node = ET.fromstring("""
            <Part><Vertices>
              <Add Vector="0;0;0"/><Add Vector="1;0;0"/>
              <Add Vector="0;1;0"/><Add Vector="0;0;1"/>
            </Vertices><Faces>
              <Face VertexIndexes="0;1;2" InvisibleEdges="1+4"/>
              <Face VertexIndexes="0;1;3" InvisibleEdges="-1"/>
              <Face VertexIndexes="0;2;3"/><Face VertexIndexes="1;2;3"/>
            </Faces></Part>""")
        shape = part(Environment(), node, lambda c: c)
        self.assertEqual(shape["hidden_edges"], [[0, 2], [0, 1, 2], [], []])


class Expressions(unittest.TestCase):
    def test_custom_figure_paths_and_nested_arguments(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            folder = root / "Puzzles" / "Family"
            folder.mkdir(parents=True)
            figures = root / "Figures"
            (folder / "part.xml").write_text(
                r'<xml><Programmer>Test</Programmer><LoadFrom File="Puzzles\shared.xml" D="W*2"/></xml>')
            (folder.parent / "shared.xml").write_text('<xml><Part/></xml>')
            include = ET.fromstring('<Figure><LoadFrom File="part.xml" W="3"/></Figure>')
            env = Environment()
            nodes = list(expand(include, env, figures, {}, puzzle_dir=folder))
            self.assertEqual([node.tag for node in nodes], ["Part"])
            self.assertEqual(env.scalar("D"), 6)
            (root / "outside.xml").write_text('<xml><Part/></xml>')
            include[0].set("File", "../../outside.xml")
            with self.assertRaises(Unsupported):
                list(expand(include, env, figures, {}, puzzle_dir=folder))

    def test_repeated_template_dimensions_and_colors(self):
        with TemporaryDirectory() as directory:
            figures = Path(directory)
            (figures / "Box.xml").write_text(
                '<xml><Script>extent := width * 2;</Script><Part/></xml>',
                encoding="utf-8")
            env = Environment()
            env.script("D := 0.25; red := 'FF0000';")
            figure = ET.fromstring(r"""
                <Figure>
                  <LoadFrom File="Figures\Box.xml" Width="D" Color="red"/>
                  <LoadFrom File="Figures\Box.xml" Width="D * 3" Color="'FFFFFF'"/>
                </Figure>""")
            boxes = [(env.scalar("extent"), env.value("color"))
                     for _ in expand(figure, env, figures, {})]
            self.assertEqual(boxes, [(0.5, "FF0000"), (1.5, "FFFFFF")])
            figure[0].set("Width", "undefined")
            with self.assertRaises(Unsupported):
                list(expand(figure, env, figures, {}))

    def test_levels_and_arrays(self):
        env = Environment()
        env.script("""
            W := sqrt(2); // comment
            if not VarExists('w') then W := 4;
            for i := 0 to 2 do begin
                v[2*i] := W * cos(Pi/4*i);
                v[2*i+1] := sin(Pi/2*i);
            end;
        """)
        self.assertAlmostEqual(env.scalar("V[1+1]"), 1)
        self.assertAlmostEqual(env.scalar("arctan2(v[3], -1)"), math.pi*3/4)
        self.assertEqual(env.scalar("-2^3^2 + 7 div 3 + 5 mod 2"), -61)

    def test_rejects_unknown_syntax_and_unbounded_work(self):
        for script in ["x := unknown;", "x := 1; run();", "x := 2 garbage;",
                       "for i := 0 to 999999 do x := i;", r"include '..\test.inc';"]:
            with self.subTest(script=script), self.assertRaises(Unsupported):
                Environment().script(script)


PUZZLE = """
<xml>
  <Script>D := 1/4; c := 'ff0000';</Script>
  <Axes PlaneDistances="D;-D;D" TurningAngles="Pi/3;Pi;Pi/2" FixedLayers="1">
    <Axis NormVector="0;0;2" BaseVector="0;1;D" />
  </Axes>
  <Figure>
    <Part>
      <Vertices>
        <Add Vector="1;1;1"/><Add Vector="-1;-1;1"/>
        <Add Vector="-1;1;-1"/><Add Vector="1;-1;-1"/>
        <Add Vector="9;9;9"/>
      </Vertices>
      <Faces>
        <Face Color="c" VertexIndexes="0;1;2"/>
        <Face Color="C" VertexIndexes="0;1;3"/>
        <Face VertexIndexes="0;2;3"/>
        <Face VertexIndexes="1;2;3"/>
      </Faces>
    </Part>
    <Split Axis="0" From="1" Color1="c" Color2="0000ff"/>
    <Cut Axis="0" To="2" />
    <Cut Color="ffffff"><Plane NormVector="0;1;0" NormDistance="-D"/></Cut>
    <SplitByAxes/>
  </Figure>
</xml>
"""


class PlaneImport(unittest.TestCase):
    def test_axis_units_indices_and_signs(self):
        definition, colors = planar(ET.fromstring(PUZZLE), Path("."))
        self.assertEqual(colors, ["FF0000", "0000FF", "FFFFFF"])
        body = definition["parts"][0]
        self.assertEqual(len(body["surface"][0]["vertices"]), 4)
        axis, = definition["axes"]
        moves = definition["selections"]
        self.assertAlmostEqual(moves["A0L0"]["degrees"], -60)
        self.assertEqual(axis["pivot"], [0, 0.25, -1])
        self.assertEqual(axis["distances"], [-0.25, 0.25])
        self.assertEqual(axis["stops"][1], [])
        self.assertEqual(moves["A0L2'"]["degrees"], 90)
        split, upper, clip, low, high = body["cuts"]
        self.assertEqual(split["stickers"], [1, 0])
        self.assertEqual(low["point"], [0, 0, -1])
        self.assertEqual(high["point"], [0, 0.5, -1])
        self.assertEqual(upper["keep"], "negative")
        self.assertEqual(clip["keep"], "positive")
        self.assertEqual(clip["point"], [0, 0, 0.25])

    def test_absolute_stops_wrap_and_layer_coupling(self):
        source = PUZZLE.replace('FixedLayers="1"', 'TurnAxesWithLayer="1" JumbleAngle="Pi/6"')
        source = source.replace('</Figure>', '<Connect Layers="0;2"/></Figure>')
        definition, _ = planar(ET.fromstring(source), Path("."))
        axis, = definition["axes"]
        self.assertEqual(axis["connected"], [[0, 2]])
        self.assertEqual(axis["follow_layer"], 1)
        self.assertEqual([round(a) for a in axis["stops"][1]], [0, 30, 150, 180, 210, 330])
        self.assertEqual(definition["selections"]["A0L1~"]["steps"], -1)
        self.assertEqual(definition["selections"]["A0L1'"]["degrees"], 180)

    def test_refuses_partial_translations(self):
        for xml in [PUZZLE.replace('TurningAngles="Pi/3;Pi;Pi/2"', 'TurningAngles="missing"'),
                    PUZZLE.replace("<SplitByAxes/>", "<SetSpike/>"),
                    PUZZLE.replace('From="1"', 'From="9"'),
                    PUZZLE.replace('<Face VertexIndexes="1;2;3"/>', '<Face VertexIndexes="1;2;9"/>')]:
            with self.assertRaises(Unsupported):
                planar(ET.fromstring(xml), Path("."))

    def test_solved_rules_and_unknown_procedures(self):
        for name, goal in [
            ("", "color_directions"),
            ("EachColorHasSameOrOppositeDirection", "color_axes"),
            ("EachPlaneHasOneColor", "monochrome_planes"),
            ("EachFaceConsistsOfDifferentColors", "distinct_colors"),
            ("CountUniquePlanes = 6", {"plane_count": 6}),
            ("EachColorHasSameDirectionOrCountUniquePlanes=12", {"directions_or_plane_count": 12}),
        ]:
            root = ET.fromstring(PUZZLE)
            if name:
                ET.SubElement(root, "Procedures", CheckSolved=name)
            self.assertEqual(planar(root, Path("."))[0]["solved"], goal)
        for name, goal in [("CheckSavedStates", "never"),
                           ("CountUniquePlanes = 0", "never"),
                           ("CustomGoal", "color_directions")]:
            root = ET.fromstring(PUZZLE)
            ET.SubElement(root, "Procedures", CheckSolved=name)
            self.assertEqual(planar(root, Path("."))[0]["solved"], goal)

    def test_saved_pattern_needs_a_frame_and_final_geometry(self):
        root = ET.fromstring(PUZZLE)
        ET.SubElement(root, "Procedures", CheckSolved="CheckSavedStates")
        figure = root.find("Figure")
        ET.SubElement(figure, "SaveSolvedState")
        with self.assertRaises(Unsupported):
            planar(root, Path("."))
        ET.SubElement(root.find("Axes"), "Axis", NormVector="1;0;0")
        self.assertEqual(planar(root, Path("."))[0]["solved"], "color_pattern")
        ET.SubElement(figure, "Turn", NormVector="0;1;0", Angle="Pi/2")
        self.assertEqual(planar(root, Path("."))[0]["builder"][-1]["rotate"]["degrees"], 90)
        ET.SubElement(figure, "SplitByAxes")
        definition, _ = planar(root, Path("."))
        self.assertEqual(definition["solved"], "saved_patterns")
        self.assertIn("save_solved_state", definition["builder"])
        # A saved state without CheckSolved is ignored, matching default pCubes.
        plain, _ = planar(ET.fromstring(PUZZLE.replace(
            "</Figure>", "<SaveSolvedState/></Figure>")), Path("."))
        self.assertEqual(plain["solved"], "color_directions")
        self.assertNotIn("save_solved_state", plain.get("builder", []))

    def test_angle_limits(self):
        source = PUZZLE.replace('TurningAngles="Pi/3;Pi;Pi/2"',
                                'TurningAngles="Pi/2" MinAngles="-Pi/4;0" MaxAngles="Pi/4;Pi"')
        definition, _ = planar(ET.fromstring(source), Path("."))
        axis, = definition["axes"]
        self.assertEqual(axis["limits"], [[-45, 45], [0, 180], None])

    def test_macro_arguments_are_bound_once_per_call(self):
        source = PUZZLE.replace('<SplitByAxes/>', '''
          <Macro Name="step">
            <Hide Axis="0" Layer="i"/>
            <Script>i := i + 1;</Script>
          </Macro>
          <Macro Name="outer"><ExecMacro MacroName="STEP"/></Macro>
          <ExecMacro MacroName="outer" i="0" Repeat="2"/>
          <SplitByAxes/><ShowAll/>
        ''')
        definition, _ = planar(ET.fromstring(source), Path("."))
        ops = definition["builder"]
        self.assertEqual([op["hide_layers"]["layers"] for op in ops
                          if isinstance(op, dict) and "hide_layers" in op], [[0], [1]])
        self.assertEqual(ops[-1], "show_all")

    def test_bounded_expansion_and_turn_order(self):
        # Unknown macro names are a no-op in pCubes LoadFigure.
        definition = planar(ET.fromstring(PUZZLE.replace("<SplitByAxes/>",
            '<ExecMacro MacroName="unknown"/>')), Path("."))[0]
        self.assertTrue("parts" in definition or "builder" in definition)
        for macro in ['<Macro Name="m"><ExecMacro MacroName="m"/></Macro><ExecMacro MacroName="m"/>',
                      '<Macro Name="m"/><ExecMacro MacroName="m" Repeat="1000000"/>']:
            with self.assertRaises(Unsupported):
                planar(ET.fromstring(PUZZLE.replace("<SplitByAxes/>", macro)), Path("."))
        source = PUZZLE.replace('<SplitByAxes/>', '''
          <Turn Axis="0" Angle="Pi/2" Layer="2"/>
          <Split Axis="0" From="2"/><Undo/>
          <HideContaining Vector="0;1;2"/><InvertVisibility/><RemoveAllVisible/><ShowAll/>
        ''')
        ops = planar(ET.fromstring(source), Path("."))[0]["builder"]
        self.assertEqual(ops[-7]["turn"], {"axis": 0, "layers": [2], "degrees": 90, "snap": True})
        self.assertEqual(ops[-6]["cut_axis"]["plane"], 1)
        self.assertEqual(ops[-5], {"undo_up_to": 1})
        self.assertEqual(ops[-4], {"hide_containing": [[0, 2, -1]]})

    def test_script_language_functions_and_controls(self):
        env = Environment()
        env.script("""
            function Add(a, b);
            begin
                Result := a + b;
            end;
            function Factorial(n);
            begin
                Result := 1;
                while n > 1 do begin
                    Result := Result * n;
                    n := n - 1;
                end;
            end;
            procedure Bump(var V);
            begin
                V := V + 2;
            end;
            X := 1;
            Bump(X);
            case Add(2, 3) of
                4: Y := 1;
                5: Y := 2;
            else
                Y := 3;
            end;
            Z := Factorial(4);
            W := 0;
            for i := 3 downto 1 do W := W * 10 + i;
        """)
        self.assertEqual(env.values["x"], 1)
        self.assertEqual(env.values["y"], 2)
        self.assertEqual(env.values["z"], 24)
        self.assertEqual(env.values["w"], 321)

    def test_script_string_helpers_and_var_remove(self):
        env = Environment()
        env.script("""
            S := '0;1;2;';
            R := Copy(S, 1, 3);
            P := Pos(';', S);
            L := Length(S);
            T := Trim('  hi  ');
            H := HexToInt('2A');
            I := IntToStr(42);
            V := 'x';
            VarRemove('V');
        """)
        self.assertEqual(env.values["r"], "0;1")
        self.assertEqual(env.values["p"], 2)
        self.assertEqual(env.values["l"], 6)
        self.assertEqual(env.values["t"], "hi")
        self.assertEqual(env.values["h"], 42)
        self.assertEqual(env.values["i"], "42")
        self.assertNotIn("v", env.values)

    def test_escaped_semicolon_expression_and_vector_children(self):
        env = Environment()
        rgb = env.value("IntToStr(0) + '';'' + IntToStr(1)")
        self.assertEqual(rgb, "0;1")
        root = ET.fromstring("""
          <xml>
            <Axes TurningAngles="Pi/2" PlaneDistances="-0.5; 0.5">
              <Axis NormVector="0;0;1"/>
            </Axes>
            <Figure>
              <Part>
                <Vertices>
                  <Vector X="1" Y="-1" Z="0"/>
                  <Vector X="-1" Y="-1" Z="0"/>
                  <Vector X="-1" Y="1" Z="0"/>
                  <Vector X="1" Y="1" Z="0"/>
                  <Vector X="1" Y="-1" Z="1"/>
                  <Vector X="-1" Y="-1" Z="1"/>
                  <Vector X="-1" Y="1" Z="1"/>
                  <Vector X="1" Y="1" Z="1"/>
                </Vertices>
                <Faces>
                  <Face Color="FF0000" VertexIndexes="0;1;2;3"/>
                  <Face Color="FF0000" VertexIndexes="4;5;6;7"/>
                  <Face Color="FF0000" VertexIndexes="0;1;5;4"/>
                  <Face Color="FF0000" VertexIndexes="1;2;6;5"/>
                  <Face Color="FF0000" VertexIndexes="2;3;7;6"/>
                  <Face Color="FF0000" VertexIndexes="3;0;4;7"/>
                </Faces>
              </Part>
            </Figure>
          </xml>""")
        definition, colors = planar(root, Path("."))
        self.assertEqual(colors, ["FF0000"])
        self.assertEqual(len(definition["parts"][0]["surface"][0]["vertices"]), 8)
