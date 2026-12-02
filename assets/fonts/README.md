# Bundled Chinese font

`RelayCalcSansSC-Regular.otf` (family **Relay Calc Sans SC**) is a modified subset
of **Noto Sans CJK SC Regular v2.004**, distributed under **SIL OFL 1.1**.
The derivative has a distinct family/PostScript name; upstream copyright,
trademark acknowledgement and OFL metadata remain in the font.

Copyright © 2014–2021 Adobe (http://www.adobe.com/).
Noto is a trademark of Google Inc.; this subset is not endorsed by the upstream authors.
See [LICENSE](LICENSE) and [../../licenses/NotoSansCJK-OFL.txt](../../licenses/NotoSansCJK-OFL.txt).

## Size and coverage

- Original: **16,437,364 bytes**. Subset: **1,896,680 bytes** (88.5% smaller).
- Profile: `gb2312-ui-v1`; **7,814 Unicode codepoints / 7,814 glyphs**.
- Keeps complete GB2312 (7,445 characters, including all 6,763 Han characters),
  printable ASCII, available Latin-1/general/CJK/fullwidth punctuation, and every
  visible character in Rust/Slint source literals.
- Includes only the useful `ccmp`, `calt`, `liga`, `rlig`, `kern`, `mark`, `mkmk`
  layout features. This is not the complete upstream CJK font.
- Custom model names outside this repertoire rely on system font fallback and
  may still show missing glyphs on some Android ROMs. Verify uncommon names on-device.
- Slint embeds the subset as bytes; the full upstream font is not shipped.

[subset.json](subset.json) records the source and output SHA-256, tool version,
profile and size. `scripts/check-font.py` checks the committed font offline with
only the Python standard library, including the size limit and all UI/Rust text.
New UI text with a missing character fails the check instead of silently losing a glyph.

## Rebuild when changing the repertoire

Normal app builds **do not** need fontTools or a network download. To regenerate:

1. Download the original font into a separate private scratch directory, outside
   `assets/` (for example `.local/font-source/`). Do not execute code from that directory.
   Source (pinned upstream commit):
   https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf
2. Create an isolated venv and install [../../scripts/font-requirements.txt](../../scripts/font-requirements.txt):

   ```bash
   python3 -m venv .local/font-tools
   .local/font-tools/bin/python -I -m pip install -r scripts/font-requirements.txt
   .local/font-tools/bin/python -I scripts/subset-font.py .local/font-source/NotoSansCJKsc-Regular.otf --force
   # Rebuild in memory and compare; never writes:
   .local/font-tools/bin/python -I scripts/subset-font.py .local/font-source/NotoSansCJKsc-Regular.otf --check
   python3 -I scripts/check-font.py
   python3 -I scripts/test_font.py -v
   ```

   On Windows, use `.local/font-tools/Scripts/python` instead of `bin/python`.
   The generator verifies the original font's SHA-256 before processing it.
   It refuses to overwrite an existing subset unless explicitly given `--force`.
   Font timestamps and the tool version are pinned for deterministic regeneration.

## Upstream integrity

- Original font SHA-256: `2c76254f6fc379fddfce0a7e84fb5385bb135d3e399294f6eeb6680d0365b74b`.
- Subset SHA-256: `f729136afe99ece0a037c402b497422e30c8cb73084a228cb1d1949316aceceb`.
- License (canonical LF text) SHA-256: `6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2`.
- License source:
  https://github.com/notofonts/noto-cjk/blob/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans/LICENSE
