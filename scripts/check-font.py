#!/usr/bin/env python3
"""Check the committed font's integrity and GB2312/UI coverage, offline (stdlib only).

This inspects cmap/name tables, not rendering or arbitrary user-input coverage.
The literal scanner is intentionally lightweight, not a complete Rust/Slint parser.
"""

import hashlib
import json
from pathlib import Path
import sys

# Explicitly load only this project's trusted helpers; also works with python -I.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from font_common import (
    ROOT, FONT, MANIFEST, LICENSE, FAMILY, POSTSCRIPT, PROFILE, FONTTOOLS_VERSION,
    UPSTREAM_SHA256, LICENSE_SHA256, MAX_FONT_BYTES, gb2312_codepoints,
    font_metadata, license_bytes, source_codepoints,
)


def check(root=ROOT):
    manifest = json.loads((root / MANIFEST).read_text(encoding="utf-8"))
    expected = {
        "profile": PROFILE,
        "fonttools_version": FONTTOOLS_VERSION,
        "source_sha256": UPSTREAM_SHA256,
        "license_sha256": LICENSE_SHA256,
        "family": FAMILY,
        "postscript_name": POSTSCRIPT,
    }
    for key, value in expected.items():
        if manifest.get(key) != value:
            raise ValueError(f"Unexpected subset manifest {key}: {manifest.get(key)!r}")
    data = (root / FONT).read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    if digest != manifest.get("sha256") or len(data) != manifest.get("bytes"):
        raise ValueError("Subset font bytes/SHA-256 do not match subset.json")
    if not 0 < len(data) <= MAX_FONT_BYTES:
        raise ValueError(f"Subset font exceeds the {MAX_FONT_BYTES:,}-byte size budget")
    license_data = license_bytes(root / LICENSE)
    if hashlib.sha256(license_data).hexdigest() != LICENSE_SHA256:
        raise ValueError("Font license differs from the upstream OFL text")
    if license_bytes(root / "licenses/NotoSansCJK-OFL.txt") != license_data:
        raise ValueError("Bundled license copy differs from upstream LICENSE")
    if (root / "assets/fonts/NotoSansCJKsc-Regular.otf").exists():
        raise ValueError("Remove the full upstream font from assets; keep it outside the bundle")
    names, covered, glyph_count = font_metadata(data)
    for name_id, values in ((1, {FAMILY}), (2, {"Regular"}), (6, {POSTSCRIPT})):
        if names.get(name_id) != values:
            raise ValueError(f"Unexpected name ID {name_id}: {names.get(name_id)!r}")
    if not any("Adobe" in value and "2014-2021" in value for value in names.get(0, set())):
        raise ValueError("Upstream font copyright metadata missing")
    if not any("SIL Open Font License" in value for value in names.get(13, set())):
        raise ValueError("Font license metadata missing")
    if len(covered) != manifest.get("codepoints") or glyph_count != manifest.get("glyphs"):
        raise ValueError("Subset cmap/glyph count does not match subset.json")
    files, origins = source_codepoints(root)
    missing = (gb2312_codepoints() | set(range(0x20, 0x7F)) | set(origins)) - covered
    for cp in sorted(missing):
        print(f"MISSING U+{cp:04X} {chr(cp)!r}: " + ", ".join(sorted(origins.get(cp, {"GB2312/ASCII"}))), file=sys.stderr)
    if missing:
        raise ValueError(f"{len(missing)} required characters missing; regenerate the subset")
    ui = (root / "ui/app.slint").read_text(encoding="utf-8")
    if f'import "../{FONT}";' not in ui or f'default-font-family: "{FAMILY}";' not in ui:
        raise ValueError("Slint UI must import and select the checked subset font")
    print(f"SHA-256 OK {FONT}: {digest} ({len(data):,} bytes)")
    print(f"Family: {FAMILY}; {glyph_count:,} glyphs; {len(covered):,} Unicode codepoints")
    print(f"PASS: complete GB2312 + ASCII + all {len(origins)} visible UI/Rust literal characters ({len(files)} source files)")
    print("Custom names outside the subset rely on system font fallback; verify on Android.")


if __name__ == "__main__":
    try:
        check()
    except (OSError, ValueError, KeyError, TypeError, UnicodeError) as error:
        print("FAIL: " + str(error), file=sys.stderr)
        sys.exit(1)
