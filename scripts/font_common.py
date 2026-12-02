"""Shared, standard-library-only font policy, literal scanner and OTF inspection."""

from pathlib import Path
import re
import struct
import unicodedata

ROOT = Path(__file__).resolve().parents[1]
FONT = "assets/fonts/RelayCalcSansSC-Regular.otf"
MANIFEST = "assets/fonts/subset.json"
LICENSE = "assets/fonts/LICENSE"
FAMILY = "Relay Calc Sans SC"
POSTSCRIPT = "RelayCalcSansSC-Regular"
PROFILE = "gb2312-ui-v1"
FONTTOOLS_VERSION = "4.61.1"
UPSTREAM_SHA256 = "2c76254f6fc379fddfce0a7e84fb5385bb135d3e399294f6eeb6680d0365b74b"
LICENSE_SHA256 = "6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2"
SOURCE_URL = (
    "https://raw.githubusercontent.com/notofonts/noto-cjk/"
    "f8d157532fbfaeda587e826d4cd5b21a49186f7c/"
    "Sans/OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf"
)
MAX_FONT_BYTES = 2_500_000
TOKEN = re.compile(
    r'//[^\n]*|/\*|r(?P<hashes>\#*)"(?P<raw>.*?)"(?P=hashes)'
    r'|"(?P<string>(?:\\.|[^"\\])*)"'
    r"|'(?P<char>\\u\{[0-9a-fA-F_]+\}|\\.|[^'\\\n])'",
    re.DOTALL,
)
ESCAPE = re.compile(
    r'\\u\{([0-9a-fA-F_]+)\}|\\u([0-9a-fA-F]{4})|\\U([0-9a-fA-F]{8})'
    r'|\\x([0-9a-fA-F]{2})|\\(.)', re.DOTALL,
)


def literals(text):
    """Scan Rust/Slint literals, ignoring line comments and nested block comments."""
    pos = 0
    while True:
        match = TOKEN.search(text, pos)
        if match is None:
            return
        pos = match.end()
        if match.group() == "/*":
            depth = 1
            while depth:
                boundary = re.search(r'/\*|\*/', text[pos:])
                if boundary is None:
                    raise ValueError("Unterminated block comment")
                depth += 1 if boundary.group() == "/*" else -1
                pos += boundary.end()
            continue
        if match.group().startswith("//"):
            continue
        if match.group("raw") is not None:
            yield match.start(), match.group("raw")
            continue
        value = match.group("string")
        if value is None:
            value = match.group("char")

        def decode(escape):
            for group in escape.groups()[:4]:
                if group is not None:
                    return chr(int(group.replace("_", ""), 16))
            return {"n": "\n", "r": "\r", "t": "\t", "0": "\0"}.get(
                escape.group(5), escape.group(5)
            )

        yield match.start(), ESCAPE.sub(decode, value)


def source_codepoints(root=ROOT):
    for path in ("ui/app.slint", "src/model.rs", "src/calc.rs"):
        if not (root / path).is_file():
            raise ValueError("Required source missing: " + path)
    files = sorted((root / "ui").rglob("*.slint")) + sorted((root / "src").rglob("*.rs"))
    origins = {}
    for path in files:
        text = path.read_text(encoding="utf-8")
        for offset, value in literals(text):
            origin = f"{path.relative_to(root)}:{text.count(chr(10), 0, offset) + 1}"
            for char in value:
                if char.isspace() or unicodedata.category(char).startswith("C"):
                    continue
                origins.setdefault(ord(char), set()).add(origin)
    if not origins:
        raise ValueError("No visible literal characters found")
    return files, origins


def gb2312_codepoints():
    """The complete GB2312 repertoire (7,445 characters, including 6,763 Han)."""
    result = set()
    for high in range(0xA1, 0xF8):
        for low in range(0xA1, 0xFF):
            try:
                result.add(ord(bytes([high, low]).decode("gb2312")))
            except UnicodeDecodeError:
                pass
    return result


def base_codepoints():
    # Keep common model-name/number typography, not only today's fixed UI labels.
    result = gb2312_codepoints()
    for start, end in (
        (0x20, 0x7F),       # printable ASCII
        (0xA0, 0x100),      # Latin-1
        (0x2000, 0x2070),   # general punctuation
        (0x3000, 0x3040),   # CJK punctuation
        (0xFF00, 0xFFF0),   # halfwidth/fullwidth forms
    ):
        result.update(range(start, end))
    result.add(0xFFFD)  # replacement character, if available upstream
    return result


def license_bytes(path):
    """Hash the license's canonical LF text, also on CRLF Windows checkouts."""
    return path.read_text(encoding="utf-8").encode("utf-8")


def font_metadata(data):
    """Read Unicode cmap formats 4/12 and legal/name metadata without fontTools."""
    if len(data) < 12 or data[:4] != b"OTTO":
        raise ValueError("Expected single static CFF OpenType font")
    u16 = lambda buf, pos: struct.unpack_from(">H", buf, pos)[0]
    u32 = lambda buf, pos: struct.unpack_from(">I", buf, pos)[0]
    tables = {}
    for i in range(u16(data, 4)):
        tag, _, offset, length = struct.unpack_from(">4sIII", data, 12 + i * 16)
        if offset + length > len(data):
            raise ValueError("Truncated OpenType table: " + repr(tag))
        tables[tag] = data[offset:offset + length]
    if b"fvar" in tables or b"CFF " not in tables:
        raise ValueError("Font must be static CFF OTF")
    names = {}
    table = tables[b"name"]
    for i in range(u16(table, 2)):
        platform, _, _, name_id, length, offset = struct.unpack_from(">6H", table, 6 + i * 12)
        if platform in (0, 3):
            start = u16(table, 4) + offset
            if start + length > len(table):
                raise ValueError("Truncated OpenType name")
            names.setdefault(name_id, set()).add(table[start:start + length].decode("utf-16-be"))
    cmap = tables[b"cmap"]
    covered = set()
    for i in range(u16(cmap, 2)):
        platform, encoding, offset = struct.unpack_from(">HHI", cmap, 4 + i * 8)
        if platform != 0 and (platform != 3 or encoding not in (1, 10)):
            continue
        fmt = u16(cmap, offset)
        if fmt == 12:
            for group in range(u32(cmap, offset + 12)):
                first, last, glyph = struct.unpack_from(">III", cmap, offset + 16 + group * 12)
                if first > last or last > 0x10FFFF:
                    raise ValueError("Invalid Unicode cmap range")
                covered.update(range(first if glyph else first + 1, last + 1))
        elif fmt == 4:
            count = u16(cmap, offset + 6) // 2
            ends = offset + 14
            starts = ends + count * 2 + 2
            deltas = starts + count * 2
            ranges = deltas + count * 2
            for segment in range(count):
                first, last = u16(cmap, starts + segment * 2), u16(cmap, ends + segment * 2)
                if first > last:
                    raise ValueError("Invalid Unicode cmap segment")
                delta = u16(cmap, deltas + segment * 2)
                displacement = u16(cmap, ranges + segment * 2)
                for cp in range(first, min(last, 0xFFFE) + 1):
                    if displacement:
                        addr = ranges + segment * 2 + displacement + 2 * (cp - first)
                        glyph = u16(cmap, addr)
                        if glyph:
                            glyph = (glyph + delta) & 0xFFFF
                    else:
                        glyph = (cp + delta) & 0xFFFF
                    if glyph:
                        covered.add(cp)
    if not covered:
        raise ValueError("Unicode cmap format 4 or 12 missing or empty")
    return names, covered, u16(tables[b"maxp"], 4)
