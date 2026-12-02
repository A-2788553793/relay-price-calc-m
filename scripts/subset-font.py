#!/usr/bin/env python3
"""Rebuild the GB2312 + UI font from a local, SHA-256-pinned upstream OTF.

Install scripts/font-requirements.txt in an isolated venv, then:
  python -I scripts/subset-font.py /path/to/original/NotoSansCJKsc-Regular.otf
Use --check to reproduce in memory without modifying committed files.
No network access or fontTools dependency is needed for normal app builds.
"""

import argparse
import hashlib
import io
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from font_common import (
    ROOT, FONT, MANIFEST, FAMILY, POSTSCRIPT, PROFILE, FONTTOOLS_VERSION,
    UPSTREAM_SHA256, LICENSE_SHA256, SOURCE_URL, MAX_FONT_BYTES, base_codepoints,
    font_metadata, source_codepoints,
)


def build(source):
    import fontTools
    from fontTools import subset
    from fontTools.ttLib import TTFont

    if fontTools.__version__ != FONTTOOLS_VERSION:
        raise ValueError(f"Use fonttools=={FONTTOOLS_VERSION}, got {fontTools.__version__}")
    original = source.read_bytes()
    if hashlib.sha256(original).hexdigest() != UPSTREAM_SHA256:
        raise ValueError("Source is not the pinned, unmodified upstream v2.004 OTF")
    font = TTFont(io.BytesIO(original), recalcTimestamp=False)
    available = set(font.getBestCmap())
    _, origins = source_codepoints()
    if set(origins) - available:
        raise ValueError("Upstream font is missing a source literal character")
    requested = (base_codepoints() & available) | set(origins)
    options = subset.Options()
    options.recalc_timestamp = False
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.name_legacy = True
    options.notdef_outline = True
    options.layout_features = ["ccmp", "calt", "liga", "rlig", "kern", "mark", "mkmk"]
    subsetter = subset.Subsetter(options)
    subsetter.populate(unicodes=requested)
    subsetter.subset(font)
    # Distinguish this modified font from the original; retain copyright/OFL names.
    replacement = {
        1: FAMILY,
        3: f"2.004;RelayCalc;{POSTSCRIPT};{PROFILE}",
        4: FAMILY + " Regular",
        6: POSTSCRIPT,
        16: FAMILY,
        17: "Regular",
    }
    for record in list(font["name"].names):
        if record.nameID in replacement:
            font["name"].setName(
                replacement[record.nameID], record.nameID,
                record.platformID, record.platEncID, record.langID,
            )
    cff = font["CFF "].cff
    cff.fontNames = [POSTSCRIPT]
    top = cff.topDictIndex[0]
    top.FamilyName = FAMILY
    top.FullName = FAMILY + " Regular"
    if hasattr(top, "FDArray"):
        for dictionary in top.FDArray:
            if hasattr(dictionary, "FontName"):
                dictionary.FontName = dictionary.FontName.replace(
                    "NotoSansCJKsc-Regular", POSTSCRIPT
                )
    output = io.BytesIO()
    font.save(output, reorderTables=True)
    data = output.getvalue()
    if len(data) > MAX_FONT_BYTES:
        raise ValueError("Generated subset exceeds the size budget")
    _, covered, glyph_count = font_metadata(data)
    if not requested <= covered:
        raise ValueError("Generated subset lost required characters")
    manifest = {
        "profile": PROFILE,
        "fonttools_version": FONTTOOLS_VERSION,
        "source_url": SOURCE_URL,
        "source_sha256": UPSTREAM_SHA256,
        "license_sha256": LICENSE_SHA256,
        "family": FAMILY,
        "postscript_name": POSTSCRIPT,
        "sha256": hashlib.sha256(data).hexdigest(),
        "bytes": len(data),
        "codepoints": len(covered),
        "glyphs": glyph_count,
    }
    return data, (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode("utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="Unmodified upstream Noto Sans CJK SC v2.004 OTF")
    parser.add_argument("--check", action="store_true", help="Compare a deterministic rebuild without writing")
    parser.add_argument("--force", action="store_true", help="Replace an existing subset after verifying the source")
    args = parser.parse_args()
    font_path, manifest_path = ROOT / FONT, ROOT / MANIFEST
    if args.check and args.force:
        parser.error("--check and --force cannot be combined")
    if not args.check and not args.force and (font_path.exists() or manifest_path.exists()):
        parser.error("Subset already exists; use --check or explicitly --force to rebuild")
    if args.source.resolve() == font_path.resolve():
        parser.error("The input must be the full upstream font, not the output subset")
    data, manifest = build(args.source)
    if args.check:
        same_manifest = manifest_path.read_text(encoding="utf-8").encode("utf-8") == manifest
        if font_path.read_bytes() != data or not same_manifest:
            raise ValueError("Committed font/manifest differs from the deterministic rebuild")
        print("PASS: deterministic font and manifest match the committed subset")
    else:
        font_path.write_bytes(data)
        manifest_path.write_bytes(manifest)
        print(f"Created {FONT}: {len(data):,} bytes")
        print(f"SHA-256: {hashlib.sha256(data).hexdigest()}")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, ImportError) as error:
        print("FAIL: " + str(error), file=sys.stderr)
        raise SystemExit(1)
