"""Enforce apk2's size budgets and the Git mutation call boundary."""

from pathlib import Path
import re
import unittest


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "src"
MUTATION = re.compile(r'"(update-ref|commit-tree|push|reset|checkout|merge|write-tree)"')


class BudgetTests(unittest.TestCase):
    def test_public_commands_are_bounded_and_match_usage(self):
        cli = (SOURCE / "main.rs").read_text(encoding="utf-8")
        declaration = re.search(r"const COMMANDS: &\[&str\] = &\[(.*?)\];", cli, re.S)
        self.assertIsNotNone(declaration)
        commands = re.findall(r'"([^"]+)"', declaration[1])
        self.assertLessEqual(len(commands), 20)
        self.assertEqual(len(commands), len(set(commands)))
        usage = []
        for declaration in re.finditer(r'const \w*USAGE: &str =\s*"([^"\n]+)";', cli):
            for line in declaration[1].split(r"\n"):
                command = line.split("apk2 ", 1)[1].split(" --", 1)[0].split(" [--", 1)[0]
                usage.append(command)
        self.assertCountEqual(commands, usage)

    def test_direct_dependencies_are_bounded(self):
        manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
        direct = set()
        for section in re.split(r"(?m)^\[", manifest)[1:]:
            header, _, fields = section.partition("\n")
            declaration = re.search(r"(?:^|\.)(?:dependencies|build-dependencies|dev-dependencies)(?:\.([\w-]+))?\]\s*$", header)
            if declaration:
                if declaration[1]:
                    direct.add(declaration[1])
                else:
                    direct.update(re.findall(r"(?m)^\s*[\"']?([\w-]+)[\"']?\s*=", fields))
        self.assertLessEqual(len(direct), 5)

    def test_core_and_total_source_are_bounded(self):
        counts = {p: len(p.read_bytes().splitlines()) for p in SOURCE.rglob("*.rs")}
        core = sum(count for path, count in counts.items() if path.is_relative_to(SOURCE / "core"))
        ext = sum(count for path, count in counts.items() if path.is_relative_to(SOURCE / "ext"))
        self.assertLessEqual(core, 2500)
        self.assertLessEqual(ext, 2500)
        self.assertLessEqual(core + ext, 5000)
        self.assertLessEqual(sum(counts.values()), 10000)

    def test_each_source_file_is_bounded(self):
        for path in sorted(SOURCE.rglob("*.rs")):
            relative = path.relative_to(ROOT)
            with self.subTest(path=relative):
                count = len(path.read_bytes().splitlines())
                self.assertLessEqual(count, 500, f"{relative} has {count} lines")

    def test_git_mutation_literals_only_in_repository_module(self):
        repository = SOURCE / "core" / "repository"
        self.assertTrue(
            any(
                '"write-tree"' in path.read_text(encoding="utf-8")
                for path in repository.rglob("*.rs")
            ),
            'Expected "write-tree" under src/core/repository/',
        )
        for path in sorted(SOURCE.rglob("*.rs")):
            if not path.is_relative_to(repository):
                with self.subTest(path=path.relative_to(ROOT)):
                    self.assertIsNone(MUTATION.search(path.read_text(encoding="utf-8")))

    def test_budget_exception_is_recorded(self):
        exception = ROOT / "docs" / "plan" / "BUDGET_AUSNAHMEN.md"
        self.assertTrue(exception.is_file(), f"Missing {exception.relative_to(ROOT)}")
        self.assertTrue(
            any(
                all(token in line for token in ("Kern-Code", "5.000", "2026-12-08"))
                for line in exception.read_text(encoding="utf-8").splitlines()
            ),
            "Missing the 2026-12-08 exception for a 5.000-line Kern-Code budget",
        )
