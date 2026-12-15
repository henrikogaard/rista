"""Run with python3 scripts/dev/test_vault_skill.py. Only synthetic data is used."""
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCAN = ROOT / "skills/rista-vault/scripts/assess.py"


def scan(folder, *options):
    return json.loads(subprocess.check_output([sys.executable, "-B", SCAN, folder, *options]))


class Assessment(unittest.TestCase):
    def test_coast(self):
        root = ROOT / "docs/fixtures/Coast Journal"
        result = scan(root)
        self.assertEqual(result["files"]["markdown"], 11)
        self.assertEqual(result["files"]["base"], 1)
        self.assertEqual(result["open_tasks"], 6)
        self.assertEqual(result["signals"]["dashboard"], 1)
        self.assertNotIn("Logbook", json.dumps(result))
        examples = scan(root, "--paths")["examples"]
        self.assertIn("Logbook/The last ferry.md", examples["cover"])
        self.assertEqual(examples["folder_without_intro"], ["Places"])

    def test_bundled_folder_page(self):
        result = scan(ROOT / "skills/rista-vault/assets", "--paths")
        self.assertEqual(result["examples"]["dashboard"], ["Harbour/Harbour.md"])
        self.assertNotIn("folder_without_intro", result["signals"])
        self.assertEqual(result["files"], {"markdown": 3, "base": 1})
        self.assertEqual(result["open_tasks"], 1)

    def test_preserves_files_and_reports_risks(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            for folder in ("A", "B", ".obsidian", ".rista"):
                (root / folder).mkdir()
            note = root / "A/Ære.md"
            note.write_bytes(b"\xef\xbb\xbf---\r\ncustom: true\r\n---\r\n"
                             b"~~~markdown\n- [ ] example\n```dataviewjs\n~~~\n"
                             b"```dataviewjs\nthrow Error()\n```\n- [ ] real\n")
            (root / "B/ære.md").write_text("---\nmissing: end")
            (root / ".rista/history.md").write_text("- [ ] hidden")
            (root / ".obsidian/private.md").write_text("- [ ] hidden")
            (root / "bad.md").write_bytes(b"\xff")
            (root / "raw.md").write_bytes(b" " * (4 * 1024 * 1024 + 1))
            if sys.platform != "win32":
                (root / "loop").symlink_to(root, target_is_directory=True)
            def snapshot():
                return {p: p.read_bytes() for p in root.rglob("*") if p.is_file()}
            before = snapshot()
            result = scan(root, "--paths")
            self.assertEqual(snapshot(), before)
            self.assertTrue(result["obsidian"])
            self.assertEqual(result["open_tasks"], 1)
            self.assertEqual(result["signals"]["dataviewjs"], 1)
            self.assertEqual(result["signals"]["duplicate_name"], 2)
            self.assertEqual(result["signals"]["unclosed_frontmatter"], 1)
            self.assertEqual(result["signals"]["skipped"], 2 + (sys.platform != "win32"))
            self.assertNotIn("custom", json.dumps(result))


if __name__ == "__main__":
    unittest.main()
