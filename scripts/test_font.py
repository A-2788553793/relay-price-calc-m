#!/usr/bin/env python3
"""Offline font policy/checker regression tests; no fontTools or network needed."""

import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import font_common as common

spec = importlib.util.spec_from_file_location("check_font", Path(__file__).with_name("check-font.py"))
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)


def synthetic_font(cmap):
    """Only tables consumed by our metadata reader, not a renderable font."""
    tables = {b"CFF ": b"", b"name": struct.pack(">3H", 0, 0, 6),
              b"maxp": struct.pack(">IH", 0x5000, 4), b"cmap": cmap}
    directory = bytearray(b"OTTO" + struct.pack(">4H", len(tables), 0, 0, 0))
    payload = bytearray()
    start = len(directory) + 16 * len(tables)
    for tag, data in tables.items():
        directory.extend(struct.pack(">4sIII", tag, 0, start + len(payload), len(data)))
        payload.extend(data)
    return bytes(directory + payload)


def unicode_cmap(body, encoding=1):
    return struct.pack(">HHHHI", 0, 1, 3, encoding, 12) + body


class FontTests(unittest.TestCase):
    def run_check(self, root=common.ROOT):
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            checker.check(root)

    def fixture(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        for path in (common.FONT, common.MANIFEST, common.LICENSE, "licenses/NotoSansCJK-OFL.txt"):
            destination = root / path
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(common.ROOT / path, destination)
        for path in ("ui", "src"):
            shutil.copytree(common.ROOT / path, root / path)
        return root

    def test_committed_font_passes_offline_checks(self):
        self.run_check()

    def test_complete_gb2312_and_ascii_are_kept(self):
        repertoire = common.gb2312_codepoints()
        self.assertEqual(len(repertoire), 7445)
        self.assertEqual(sum(0x4E00 <= cp <= 0x9FFF for cp in repertoire), 6763)
        self.assertTrue(set(map(ord, "中文模型价格缓存率")) <= repertoire)
        _, covered, glyphs = common.font_metadata((common.ROOT / common.FONT).read_bytes())
        self.assertTrue(repertoire | set(range(0x20, 0x7F)) <= covered)
        self.assertLess((common.ROOT / common.FONT).stat().st_size, common.MAX_FONT_BYTES)
        self.assertLess(glyphs, 10000)

    def test_literals_ignore_comments_and_decode_escapes(self):
        source = '// "ignored"\n/* outer "skip" /* inner */ */ '
        source += r'"中文\u{2212}\n" r##"raw\t"## '\
                  r"'\u{ff05}' 'x'"
        values = [value for _, value in common.literals(source)]
        self.assertEqual(values, ["中文−\n", r"raw\t", "％", "x"])
        with self.assertRaisesRegex(ValueError, "Unterminated"):
            list(common.literals("/* never closed"))

    def test_license_accepts_crlf_but_rejects_changed_text(self):
        root = self.fixture()
        for path in (common.LICENSE, "licenses/NotoSansCJK-OFL.txt"):
            original = common.license_bytes(root / path)
            (root / path).write_bytes(original.replace(b"\n", b"\r\n"))
        self.run_check(root)
        with (root / common.LICENSE).open("ab") as out:
            out.write(b"changed")
        with self.assertRaisesRegex(ValueError, "license differs"):
            self.run_check(root)

    def test_font_byte_tampering_is_rejected(self):
        root = self.fixture()
        with (root / common.FONT).open("ab") as out:
            out.write(b"unexpected")
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            self.run_check(root)

    def test_new_source_character_requires_subset_regeneration(self):
        root = self.fixture()
        with (root / "ui/app.slint").open("a", encoding="utf-8") as out:
            out.write('\nText { text: "龘"; }\n')
        with self.assertRaisesRegex(ValueError, "required characters missing"):
            self.run_check(root)

    def test_incorrect_import_or_family_is_rejected(self):
        for before, after in ((common.FONT, "missing.otf"), (common.FAMILY, "Wrong family")):
            root = self.fixture()
            ui = root / "ui/app.slint"
            ui.write_text(ui.read_text(encoding="utf-8").replace(before, after), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Slint UI"):
                self.run_check(root)

    def test_full_font_cannot_accidentally_return_to_assets(self):
        root = self.fixture()
        (root / "assets/fonts/NotoSansCJKsc-Regular.otf").write_bytes(b"not bundled")
        with self.assertRaisesRegex(ValueError, "full upstream font"):
            self.run_check(root)

    def test_size_budget_applies_even_if_manifest_was_updated(self):
        root = self.fixture()
        font = root / common.FONT
        with font.open("ab") as out:
            out.write(b"\0" * common.MAX_FONT_BYTES)
        manifest_path = root / common.MANIFEST
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        manifest.update(bytes=font.stat().st_size, sha256=hashlib.sha256(font.read_bytes()).hexdigest())
        manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "size budget"):
            self.run_check(root)

    def test_unknown_profile_is_rejected(self):
        root = self.fixture()
        path = root / common.MANIFEST
        manifest = json.loads(path.read_text(encoding="utf-8"))
        manifest["profile"] = "silently-dropped-most-characters"
        path.write_text(json.dumps(manifest), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "manifest profile"):
            self.run_check(root)

    def test_format_12_cmap(self):
        body = struct.pack(">HHIII", 12, 0, 28, 0, 1) + struct.pack(">III", 0x20000, 0x20002, 0)
        _, covered, _ = common.font_metadata(synthetic_font(unicode_cmap(body, encoding=10)))
        # Glyph zero is .notdef and must not be reported as a covered character.
        self.assertEqual(covered, {0x20001, 0x20002})

    def test_format_4_glyph_array_and_delta(self):
        # Three segments: ASCII A/B via delta, C/D via array (D is .notdef), sentinel.
        body = struct.pack(">7H", 4, 44, 0, 6, 4, 1, 2)
        body += struct.pack(">4H", 66, 68, 0xFFFF, 0)  # endCode + reservedPad
        body += struct.pack(">3H", 65, 67, 0xFFFF)    # startCode
        body += struct.pack(">3H", (-64) & 0xFFFF, 1, 1)  # idDelta
        body += struct.pack(">3H", 0, 4, 0)         # idRangeOffset
        body += struct.pack(">2H", 2, 0)            # glyphIdArray
        _, covered, _ = common.font_metadata(synthetic_font(unicode_cmap(body)))
        self.assertEqual(covered, {65, 66, 67})


if __name__ == "__main__":
    unittest.main()
