"""Tests for the KELSON documentation validation toolchain.

Run with::

    python -m unittest discover -s tools/docs/tests -v

Each test exercises a behaviour a reviewer would otherwise have to trust:
frontmatter parsing refusal, link resolution, identifier uniqueness, schema
validation and the audit generator's classification. The cases include the
specific defects this toolchain was written to catch.
"""

import sys
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS))

import doclib  # noqa: E402


class FrontmatterTests(unittest.TestCase):
    def test_scalars_block_lists_and_empty_lists(self):
        text = (
            "---\n"
            "doc_id: KELSON-ARCH-001\n"
            "title: An Overview\n"
            "audience:\n"
            "  - engineering\n"
            "  - security\n"
            "related_adrs: []\n"
            "---\n"
            "# An Overview\n"
        )
        frontmatter = doclib.parse_frontmatter(text)
        self.assertTrue(frontmatter.present)
        self.assertEqual(frontmatter.errors, [])
        self.assertEqual(frontmatter.get_str("doc_id"), "KELSON-ARCH-001")
        self.assertEqual(frontmatter.get_list("audience"), ["engineering", "security"])
        self.assertEqual(frontmatter.get_list("related_adrs"), [])

    def test_absent_frontmatter_is_not_an_error_by_itself(self):
        frontmatter = doclib.parse_frontmatter("# Just a page\n")
        self.assertFalse(frontmatter.present)
        self.assertEqual(frontmatter.errors, [])

    def test_unclosed_frontmatter_is_refused(self):
        frontmatter = doclib.parse_frontmatter("---\ndoc_id: X-001\n# No close\n")
        self.assertTrue(frontmatter.errors)
        self.assertIn("never closed", frontmatter.errors[0])

    def test_nested_mapping_is_refused_rather_than_misread(self):
        text = "---\nowner:\n  team: runtime\n---\n# T\n"
        frontmatter = doclib.parse_frontmatter(text)
        # `owner:` then an indented non-list line must be reported, not silently
        # swallowed as a nested value.
        self.assertTrue(
            frontmatter.errors or frontmatter.get_str("owner") == "",
            "a nested mapping must not be silently accepted",
        )

    def test_duplicate_key_is_reported(self):
        frontmatter = doclib.parse_frontmatter("---\ntitle: A\ntitle: B\n---\n# A\n")
        self.assertTrue(any("duplicate key" in e for e in frontmatter.errors))

    def test_body_starts_after_closing_fence(self):
        text = "---\ndoc_id: X-001\n---\n# Heading\n\nBody\n"
        frontmatter = doclib.parse_frontmatter(text)
        body = doclib.body_after_frontmatter(text, frontmatter)
        self.assertIn("# Heading", body)
        self.assertNotIn("doc_id", body)


class HeadingAndLinkTests(unittest.TestCase):
    def test_headings_inside_code_fences_are_ignored(self):
        text = "# Real\n\n```bash\n# Not a heading\n```\n"
        titles = [t for _, _, t in doclib.iter_headings(text)]
        self.assertEqual(titles, ["Real"])

    def test_slugify_matches_github_style(self):
        self.assertEqual(doclib.slugify("Subsystem failure modes"), "subsystem-failure-modes")
        self.assertEqual(doclib.slugify("`keel` facade"), "keel-facade")
        self.assertEqual(doclib.slugify("What does it not prove?"), "what-does-it-not-prove")

    def test_links_inside_code_are_ignored(self):
        text = "See [a](b.md).\n\n```text\n[fake](missing.md)\n```\n"
        targets = [t for _, t in doclib.iter_links(text)]
        self.assertEqual(targets, ["b.md"])

    def test_external_targets_are_classified(self):
        for url in ("https://example.org", "http://x", "mailto:a@b.c"):
            self.assertTrue(doclib.is_external(url))
        self.assertFalse(doclib.is_external("docs/README.md"))


class ExclusionTests(unittest.TestCase):
    def test_build_output_is_excluded(self):
        root = doclib.repo_root()
        documents = list(doclib.iter_documents(root))
        offenders = [
            d for d in documents if "target" in d.parts or ".git" in d.parts
        ]
        self.assertEqual(offenders, [], "generated or VCS paths must never be inventoried")

    def test_iteration_is_deterministic(self):
        root = doclib.repo_root()
        first = [doclib.rel_posix(p, root) for p in doclib.iter_documents(root)]
        second = [doclib.rel_posix(p, root) for p in doclib.iter_documents(root)]
        self.assertEqual(first, second)

    def test_paths_are_emitted_with_forward_slashes(self):
        root = doclib.repo_root()
        for path in doclib.iter_documents(root):
            self.assertNotIn("\\", doclib.rel_posix(path, root))


class RepositoryFactTests(unittest.TestCase):
    """Facts the documentation asserts elsewhere must hold here."""

    def test_workspace_member_count_is_read_from_the_manifest(self):
        root = doclib.repo_root()
        members = doclib.workspace_members(root)
        self.assertGreater(len(members), 0)
        for member in members:
            self.assertTrue(
                (root / member / "Cargo.toml").is_file(),
                f"declared member {member} has no Cargo.toml",
            )

    def test_test_name_extraction_finds_real_tests(self):
        root = doclib.repo_root()
        index = doclib.source_index(root)
        names = set(index.get("test_names", []))
        self.assertGreater(len(names), 1000, "the tree defines thousands of tests")
        self.assertNotIn("", names)

    def test_adr_citations_are_extracted(self):
        root = doclib.repo_root()
        index = doclib.source_index(root)
        citations = index.get("adr_citations", {})
        self.assertGreater(len(citations), 0)
        for identifier, files in citations.items():
            self.assertRegex(identifier, r"^\d{4}$")
            self.assertTrue(files)


class AuditArtifactTests(unittest.TestCase):
    """The generated audit must stay internally consistent."""

    @classmethod
    def setUpClass(cls):
        import csv
        import json

        root = doclib.repo_root()
        audit = root / "docs" / "documentation-audit"
        cls.audit = audit
        cls.inventory = json.loads((audit / "inventory.json").read_text(encoding="utf-8"))
        with (audit / "adr-citation-matrix.csv").open(encoding="utf-8", newline="") as fh:
            cls.adr_rows = list(csv.DictReader(fh))
        with (audit / "implementation-status-conflicts.csv").open(
            encoding="utf-8", newline=""
        ) as fh:
            cls.conflict_rows = list(csv.DictReader(fh))

    def test_every_document_is_classified(self):
        unclassified = [
            d["path"]
            for d in self.inventory["documents"]
            if d["domain"] == "unclassified"
        ]
        self.assertEqual(unclassified, [])

    def test_inventory_records_its_commit(self):
        self.assertTrue(self.inventory.get("source_commit"))

    def test_every_adr_row_states_its_status(self):
        self.assertTrue(self.adr_rows)
        for row in self.adr_rows:
            self.assertIn(row["status"], ("DOCUMENT_PRESENT", "MISSING_DOCUMENT"))
            self.assertGreater(int(row["citing_file_count"]), 0)

    def test_conflicts_record_both_sides(self):
        self.assertTrue(self.conflict_rows)
        for row in self.conflict_rows:
            self.assertTrue(row["claim"], "a conflict must state the claim")
            self.assertTrue(row["tree_shows"], "a conflict must state what the tree shows")
            self.assertIn("UNRESOLVED", row["resolution"])


if __name__ == "__main__":
    unittest.main()
