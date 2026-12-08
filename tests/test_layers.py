"""Contracts for the Rust layer boundary and the core dependency graph."""

from graphlib import CycleError, TopologicalSorter
from pathlib import Path
import re
import unittest


SOURCE = Path(__file__).resolve().parents[1] / "src"
EXTENSION = re.compile(
    r'\bext\s*::|\bmod\s+ext\b|#\s*\[\s*path\s*=\s*"([^"]*/)?ext(/[^"]*)?"'
    r'|\buse\s+crate\s*::\s*(?:ext\b|\{[^;{}]*\bext\b)'
)


def dependencies(text, prefix, modules):
    """Match both named paths and grouped imports from the given module."""
    found = set()
    for match in re.finditer(rf"\b{prefix}\s*::\s*(\w+|\{{)", text):
        name = match[1]
        if name != "{":
            found.add(name)
            continue
        # Collect the first segment of each item in a grouped use tree.
        depth = 1
        first = True
        for token in re.findall(r"\w+|[{},;]", text[match.end():]):
            if token == "}" and depth == 1 or token == ";":
                break
            if token == "{":
                depth += 1
            elif token == "}":
                depth -= 1
            elif depth == 1:
                if first and token.isidentifier():
                    found.add(token)
                first = token == ","
    return found & modules


def core_graph(files):
    modules = {path.parts[0].removesuffix(".rs") for path in files} - {"mod"}
    graph = {module: set() for module in modules}
    for path, text in files.items():
        module = path.parts[0].removesuffix(".rs")
        if module not in modules:
            continue
        targets = dependencies(text, r"crate\s*::\s*core", modules)
        # A file module and a directory's mod.rs have the same parent.
        depth = len(path.parts) - int(path.name == "mod.rs")
        targets.update(dependencies(text, r"\s*::\s*".join(["super"] * depth), modules))
        graph[module].update(targets - {module})
    return graph


class LayerTests(unittest.TestCase):
    def test_source_layout(self):
        self.assertEqual({p.name for p in SOURCE.iterdir()}, {"main.rs", "core", "ext"})
        self.assertTrue((SOURCE / "main.rs").is_file())
        for layer in ("core", "ext"):
            self.assertTrue((SOURCE / layer).is_dir())

    def test_core_does_not_use_extensions(self):
        for path in sorted((SOURCE / "core").rglob("*.rs")):
            with self.subTest(path=path):
                self.assertNotRegex(path.read_text(encoding="utf-8"), EXTENSION)

    def test_core_dependencies(self):
        core = SOURCE / "core"
        files = {p.relative_to(core): p.read_text(encoding="utf-8") for p in core.rglob("*.rs")}
        graph = core_graph(files)
        self.assertIn("policy", graph)
        self.assertNotIn("gate", graph["policy"])
        tuple(TopologicalSorter(graph).static_order())

    def test_extension_checker_rejects_counterexamples(self):
        for text in ("use crate::ext::task_note;", "mod ext;", '#[path = "../ext/hook.rs"]'):
            with self.subTest(text=text):
                self.assertRegex(text, EXTENSION)

    def test_cycle_checker_rejects_counterexample(self):
        graph = core_graph({
            Path("a.rs"): "use crate::core::b;",
            Path("b/mod.rs"): "use super::a;",
        })
        with self.assertRaises(CycleError):
            tuple(TopologicalSorter(graph).static_order())
