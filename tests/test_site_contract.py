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
        graphics = list(self.page.descendants("svg"))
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

    def test_target_components_have_exact_status(self):
        self.assertIn("target-components", self.ids)
        target = self.ids["target-components"]
        observed = {}
        for element in target.descendants():
            if "data-component" in element.attrs:
                name = element.attrs["data-component"]
                self.assertNotIn(name, observed)
                observed[name] = element.attrs.get("data-status")
        expected = {name: state for state, names in TARGET.items() for name in names}
        self.assertEqual(observed, expected)
