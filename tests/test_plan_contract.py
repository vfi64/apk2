"""Integrity and publication checks for the public apk2 planning documents."""

import hashlib
from pathlib import Path
import unittest


PLAN_DIRECTORY = Path(__file__).resolve().parents[1] / "docs" / "plan"
CONSTITUTION = PLAN_DIRECTORY / "VERFASSUNG_FASSUNG_3.md"
CONSTITUTION_SHA256 = "476e026bb1ad93e1e75562e62a5e8733c62c12c9df1a0cbf71f14f130cfa609b"
BASIS_SHA = "6226546bb27a2fc01f404d9a19244b6eec0e75e1"
FORBIDDEN_NAMES = (b"Comm-SCI-Control-private", b"csc-pilot-1", b"digital-embryo")


class PlanContractTests(unittest.TestCase):
    def test_constitution_matches_approved_bytes(self):
        self.assertEqual(
            hashlib.sha256(CONSTITUTION.read_bytes()).hexdigest(),
            CONSTITUTION_SHA256,
            "Publish a new edition under a new filename and hash instead.",
        )

    def test_fourth_constitution_matches_approved_bytes(self):
        path = PLAN_DIRECTORY / "VERFASSUNG_FASSUNG_4.md"
        self.assertEqual(
            hashlib.sha256(path.read_bytes()).hexdigest(),
            "f5f87a289b825a76447d9d8127fe4b7ad2ce6000a0a83047230ee87676ab48a1",
        )

    def test_public_plan_files_exclude_named_repositories(self):
        for path in sorted(PLAN_DIRECTORY.rglob("*")):
            if not path.is_file():
                continue
            contents = path.read_bytes()
            for name in FORBIDDEN_NAMES:
                with self.subTest(path=path.relative_to(PLAN_DIRECTORY), name=name):
                    self.assertNotIn(
                        name, contents, f"Forbidden repository name {name.decode()}"
                    )

    def test_status_links_to_constitution_and_names_exact_basis(self):
        status = (PLAN_DIRECTORY / "STAND_GEGEN_FASSUNG_3.md").read_text(encoding="utf-8")
        self.assertIn("[VERFASSUNG_FASSUNG_3.md](VERFASSUNG_FASSUNG_3.md)", status)
        self.assertIn(f"`{BASIS_SHA}`", status)
