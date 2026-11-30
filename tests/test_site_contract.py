"""Public website contract for apk2."""

import hashlib
from html.parser import HTMLParser
from pathlib import Path
import re
import unittest
from urllib.parse import urlsplit


PAGE = Path(__file__).resolve().parents[1] / "docs" / "index.html"
SHA = r"[0-9a-f]{40}"
STATUSES = [
    "Partial: fixed states and exit codes; evidence lacks policy and checker hashes",
    "Holds for v0.1.0: apk2 calls no model",
    "Not started",
    "Not started; not measured",
    "Partial: the owner transfers proposals; not yet demonstrated on GitHub",
    "Not started; v0.1.0 is not a security boundary",
    "Partial: the checked tree is the proposed tree; writer and checker are not separated",
    "Partial: proposals use an expected old value and repeat as NOOP",
    "Not yet demonstrated: the CLI names no agent; no adapter exists",
    "Partial: gate and propose exist; no lock, no policy",
    "Within start budgets; not enforced",
    "Not measured; one private pilot reported",
    "Decision rule; no decision yet",
    "Method; no measurement yet",
]
TARGET = {
    "exists in v0.1.0": {"owner", "agent", "git-cli"},
    "partial in v0.1.0": {"resolve", "gate", "mutate", "check-evidence"},
    "planned": {
        "adapters", "hook", "allow-list", "lock", "policy", "task-view",
        "computed-state", "journal", "github",
    },
}


class Element:
    def __init__(self, tag, attrs=None):
        self.tag = tag
        self.attrs = dict(attrs or ())
        self.children = []

    def descendants(self, tag=None):
        for child in self.children:
            if isinstance(child, Element):
                if tag is None or child.tag == tag:
                    yield child
                yield from child.descendants(tag)

    def text(self):
        return "".join(
            child.text() if isinstance(child, Element) else child for child in self.children
        )


class SiteParser(HTMLParser):
    VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link",
            "meta", "param", "source", "track", "wbr"}

    def __init__(self):
        super().__init__()
        self.root = Element("document")
        self.stack = [self.root]

    def handle_starttag(self, tag, attrs):
        node = Element(tag, attrs)
        self.stack[-1].children.append(node)
        if tag not in self.VOID:
            self.stack.append(node)

    def handle_startendtag(self, tag, attrs):
        self.handle_starttag(tag, attrs)
        if tag not in self.VOID:
            self.handle_endtag(tag)

    def handle_endtag(self, tag):
        if self.stack[-1].tag == tag:
            self.stack.pop()

    def handle_data(self, data):
        self.stack[-1].children.append(data)


class SiteContractTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.source = PAGE.read_text(encoding="utf-8")
        parser = SiteParser()
        parser.feed(cls.source)
        parser.close()
        cls.page = parser.root
        cls.elements = list(cls.page.descendants())
        cls.ids = {node.attrs["id"]: node for node in cls.elements if "id" in node.attrs}
        cls.links = [node.attrs["href"] for node in cls.page.descendants("a")]

    def test_page_protects_pilot_identity_and_names_its_scope(self):
        self.assertNotIn("digital-embryo", self.source.casefold())
        self.assertIn("candidate successor", self.page.text())
        self.assertIn("not a security boundary", self.page.text())
        hero = next(node for node in self.page.descendants("section")
                    if "hero" in node.attrs.get("class", "").split())
        self.assertRegex(hero.text().lower(), r"\bagents?\b")

    def test_evidence_links_pin_source_commits(self):
        blob = re.compile(
            rf"^https://github\.com/vfi64/(?:apk2|agentic-project-kit)/blob/({SHA})/"
        )
        for link in self.links:
            if re.match(r"^https://github\.com/vfi64/(apk2|agentic-project-kit)/blob/", link):
                with self.subTest(link=link):
                    if not urlsplit(link).path.endswith("/LICENSE"):
                        self.assertRegex(link, blob)
        for name in ("VERFASSUNG_FASSUNG_3", "STAND_GEGEN_FASSUNG_3"):
            self.assertTrue(any(re.fullmatch(
                rf"https://github\.com/vfi64/apk2/blob/{SHA}/docs/plan/{name}\.md", link
            ) for link in self.links), name)

    def test_resources_use_safe_urls_and_local_css(self):
        for node in self.elements:
            for name in ("href", "src"):
                if name in node.attrs:
                    url = urlsplit(node.attrs[name])
                    self.assertTrue(
                        url.scheme == "https" or (not url.scheme and not url.netloc),
                        node.attrs[name],
                    )
        self.assertFalse(list(self.page.descendants("script")))
        self.assertFalse(list(self.page.descendants("style")))
        version = hashlib.sha256(PAGE.with_name("site.css").read_bytes()).hexdigest()
        self.assertEqual(
            [node.attrs for node in self.page.descendants("link")],
            [{"rel": "stylesheet", "href": f"site.css?v={version}"}],
            "Update the stylesheet URL when its contents change to prevent stale browser caches.",
        )

    def test_architecture_figures_are_accessible(self):
        graphics = [svg for figure in self.page.descendants("figure")
                    for svg in figure.descendants("svg")]
        self.assertGreaterEqual(len(graphics), 6)
        for graphic in graphics:
            with self.subTest(title=next(graphic.descendants("title"), graphic).text()):
                self.assertEqual(graphic.attrs.get("role"), "img")
                for tag in ("title", "desc"):
                    self.assertTrue(next(graphic.descendants(tag)).text().strip())
                figure = next(node for node in self.page.descendants("figure")
                              if graphic in node.children)
                parts = [node.tag for node in figure.children if isinstance(node, Element)]
                self.assertEqual(parts[-2:], ["figcaption", "details"])
                self.assertTrue(list(figure.descendants("li")))

    def test_required_sections_and_goals(self):
        required = {"goal", "why", "architecture", "target-architecture",
                    "compare", "use", "evidence", "limits"}
        self.assertLessEqual(required, self.ids.keys())
        goals = self.ids["goals-status"]
        self.assertEqual(next(goals.descendants("caption")).text(), "Goals and status")
        rows = list(next(goals.descendants("tbody")).descendants("tr"))
        self.assertEqual(len(rows), 14)
        self.assertEqual([next(row.descendants("th")).text() for row in rows],
                         [str(number) for number in range(1, 15)])
        self.assertEqual([list(row.descendants("td"))[-1].text() for row in rows], STATUSES)

    def test_sketch_variants_share_labels_and_descriptions(self):
        figures = [node for node in self.page.descendants("figure")
                   if "sketch" in node.attrs.get("class", "").split()]
        self.assertEqual(len(figures), 7)
        for figure in figures:
            with self.subTest(figure=figure.attrs["id"]):
                graphics = list(figure.descendants("svg"))
                self.assertEqual(len(graphics), 2)
                variants = {svg.attrs.get("data-variant"): svg for svg in graphics}
                self.assertEqual(set(variants), {"wide", "narrow"})
                for variant, width in (("wide", 960), ("narrow", 360)):
                    viewbox = variants[variant].attrs["viewbox"].split()
                    self.assertEqual(int(viewbox[2]), width)
                    height = int(viewbox[3])
                    if variant == "wide":
                        self.assertLess(height, width)
                    else:
                        self.assertGreater(height, width)
                self.assertEqual(
                    sorted(label.text() for label in variants["wide"].descendants("text")),
                    sorted(label.text() for label in variants["narrow"].descendants("text")),
                )
                self.assertEqual(len(list(figure.descendants("figcaption"))), 1)
                self.assertEqual(len(list(figure.descendants("details"))), 1)

    def test_status_marks_are_shapes(self):
        for label in self.page.descendants("text"):
            self.assertFalse(set("●◐○").intersection(label.text()))
        marks = [group for group in self.page.descendants("g")
                 if "status" in group.attrs.get("class", "").split()]
        self.assertGreater(len(marks), 3)
        self.assertEqual({mark.attrs.get("data-status") for mark in marks},
                         {"exists", "partial", "planned"})
        for mark in marks:
            self.assertTrue(next(mark.descendants("title")).text().strip())
            radius = int(next(mark.descendants("circle")).attrs["r"])
            self.assertGreaterEqual(radius, 6)
            if mark.attrs["data-status"] == "partial":
                self.assertTrue(list(mark.descendants("path")))

    def test_context_and_target_draw_exact_relationships(self):
        expected = {
            "s1": {
                ("agent", "apk2", "call"): "--root --identity --base --path … -- checker",
                ("apk2", "repo", "write"): "writes objects and proposal ref",
                ("apk2", "checker", "call"): "runs it in a copy of tree T",
                ("checker", "repo", "warn"): "may write to the checkout; not detected in v0.1.0",
                ("owner", "repo", "read"): "reviews the proposal",
                ("owner", "github", "call"): "transfers, merges",
                ("agent", "github", "warn"): "bypass with owner credentials",
            },
            "s5": {
                ("agent", "adapters", "call"): "",
                ("adapters", "hook", "call"): "",
                ("hook", "allowlist", "read"): "reads",
                ("hook", "core", "call"): "allowed path",
                ("mutate", "gitcli", "call"): "commit, refs",
                ("mutate", "github", "call"): "fetch, push (deferred)",
                ("owner", "github", "call"): "merges, releases, changes binding rules (planned)",
                ("agent", "gitcli", "warn"): "bypass: stopped locally only by the hook",
                ("agent", "github", "warn"): "bypass: stopped only by server rules",
                ("core", "gitcli", "read"): "reads Git",
            },
        }
        for figure, relationships in expected.items():
            for svg in self.ids[figure].descendants("svg"):
                with self.subTest(figure=figure, variant=svg.attrs["data-variant"]):
                    nodes = {group.attrs.get("data-node") for group in svg.descendants("g")}
                    observed = {}
                    for edge in svg.descendants("g"):
                        if edge.attrs.get("class") != "edge":
                            continue
                        key = tuple(edge.attrs[name] for name in ("data-from", "data-to", "data-kind"))
                        self.assertLessEqual(set(key[:2]), nodes)
                        self.assertNotIn(key, observed)
                        self.assertTrue(next(edge.descendants("path")).attrs.get("marker-end"))
                        labels = list(edge.descendants("text"))
                        for label in labels:
                            self.assertEqual(label.attrs.get("class"), "edge-label")
                        observed[key] = "".join(label.text() for label in labels)
                    self.assertEqual(observed, relationships)

    def test_relationships_are_not_box_titles(self):
        for figure in ("s1", "s5"):
            for group in self.ids[figure].descendants("g"):
                if "box" not in group.attrs.get("class", "").split():
                    continue
                title = next(group.descendants("text")).text()
                with self.subTest(figure=figure, title=title):
                    if title != "Task note → task view":
                        self.assertNotIn("→", title)

    def test_proposal_sketch_draws_abort_paths(self):
        expected = {
            ("2", "BLOCKED"), ("2", "ERROR"), ("3", "BLOCKED"), ("3", "ERROR"),
            ("4", "ERROR"), ("5", "ERROR"), ("6", "ERROR"), ("6", "REJECTED"),
            ("7", "BLOCKED"), ("7", "ERROR"), ("8", "BLOCKED"), ("8", "ERROR"),
        }
        for svg in self.ids["s2"].descendants("svg"):
            with self.subTest(variant=svg.attrs["data-variant"]):
                exits = [path for path in svg.descendants("path") if "data-abort" in path.attrs]
                actual = [(path.attrs["data-step"], path.attrs["data-abort"]) for path in exits]
                self.assertCountEqual(actual, expected)
                self.assertTrue(all(path.attrs.get("marker-end") for path in exits))

    def test_layer_status_is_inside_the_layer_name(self):
        expected = {"hook": "planned", "core": "partial",
                    "environment": "planned", "github": "planned"}
        for svg in self.ids["s6"].descendants("svg"):
            with self.subTest(variant=svg.attrs["data-variant"]):
                marks = [group for group in svg.descendants("g")
                         if group.attrs.get("class") == "status"]
                owners = {}
                for group in svg.descendants("g"):
                    node = group.attrs.get("data-node")
                    if node and "box" in group.attrs.get("class", "").split():
                        for mark in group.descendants("g"):
                            if mark in marks:
                                self.assertNotIn(node, owners)
                                owners[node] = mark.attrs["data-status"]
                self.assertEqual(len(marks), len(expected))
                self.assertEqual(owners, expected)

    def test_source_checkout_warning(self):
        self.assertNotIn("apk2 leaves the source checkout and index intact", self.page.text())
        self.assertIn("does not detect", self.ids["s1"].text())
        self.assertIn("The checker can write to the source checkout; v0.1.0 does not detect it.",
                      self.ids["limits"].text())

    def test_print_shows_the_wide_sketches(self):
        stylesheet = PAGE.with_name("site.css").read_text(encoding="utf-8")
        self.assertNotRegex(stylesheet, r"max-width:\s*25\.5rem")
        print_rules = stylesheet.split("@media print", 1)
        self.assertEqual(len(print_rules), 2)
        self.assertRegex(print_rules[1], r'\[data-variant="narrow"\]\s*\{\s*display:\s*none')
        self.assertRegex(print_rules[1], r"break-inside:\s*avoid")

    def test_target_components_have_exact_status(self):
        self.assertIn("s5", self.ids)
        target = self.ids["s5"]
        variants = {svg.attrs.get("data-variant"): svg for svg in target.descendants("svg")}
        self.assertEqual(set(variants), {"wide", "narrow"})
        key = {"exists in v0.1.0": "exists", "partial in v0.1.0": "partial",
               "planned": "planned"}
        expected = {name: key[state] for state, names in TARGET.items() for name in names}
        for variant, svg in variants.items():
            with self.subTest(variant=variant):
                observed = {}
                for element in svg.descendants():
                    if "data-component" in element.attrs:
                        name = element.attrs["data-component"]
                        self.assertNotIn(name, observed)
                        mark = next(group for group in element.descendants("g")
                                    if group.attrs.get("class") == "status")
                        observed[name] = mark.attrs.get("data-status")
                self.assertEqual(observed, expected)
