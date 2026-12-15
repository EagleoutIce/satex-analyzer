#!/usr/bin/env python3
"""Prints the lines of src/project/math_symbols.txt (`python3 scripts/gen-math-symbols.py > …`): the Unicode character of each math font slot.

A slot's commands come from the kernel's and the AMS packages' `\\DeclareMathSymbol`s, a command's
character from unicode-math's table. Slots no command draws (extension pieces, cmsy's capitals) come
from `EXTRA`. Key: family*256 + slot, family 0 OT1, 1 OML, 2 OMS, 3 OMX, 14 msam, 15 msbm (the
AMS fonts have no fixed family; `observe::math_atom` renames theirs). Needs a TeX Live."""
import re, struct, subprocess, sys

root = subprocess.check_output(["kpsewhich", "-var-value=TEXMFDIST"], text=True).strip() + "/tex/latex/"
FAM = {"operators": 0, "letters": 1, "symbols": 2, "largesymbols": 3, "AMSa": 14, "AMSb": 15}
decl = re.compile(r'\\(?:ams@)?DeclareMathSymbol\s*\{\\(\w+)\}\s*\{\\math\w+\}\s*\{(\w+)\}\s*\{"([0-9A-Fa-f]+)\}')
uni = re.compile(r'\\UnicodeMathSymbol\{"([0-9A-F]+)\}\{\\(\w+)\s*\}')
chars = {}
for m in uni.finditer(open(root + "unicode-math/unicode-math-table.tex", encoding="utf8").read()):
    chars.setdefault(m[2], int(m[1], 16))
# what Unicode names under another command, or draws in another weight
ALIAS = {"le": "leq", "ge": "geq", "ne": "neq", "lbrace": "lbrace", "rbrace": "rbrace", "mid": "mid", "parallel": "Vert",
         "lnot": "neg", "land": "wedge", "lor": "vee", "to": "rightarrow", "gets": "leftarrow", "owns": "ni",
         "square": "Box", "Diamond": "lozenge", "ell": "ell", "vartriangle": "triangle", "Angle": "angle"}
# commands unicode-math names otherwise or draws without a single code point
EXTRA = {"emptyset": 0x2205, "triangle": 0x25B3, "intop": 0x222B, "ointop": 0x222E, "smallint": 0x222B,
         "varbigtriangleup": 0x25B3, "varbigtriangledown": 0x25BD, "diamond": 0x22C4, "bullet": 0x2022, "circ": 0x2218,
         "bigcirc": 0x25EF, "not": 0x338, "mapstochar": 0x21A6, "lhook": 0x21A9, "rhook": 0x21AA, "ldotp": 0x2E,
         "colon": 0x3A, "braceld": 0x23DF, "bracerd": 0x23DF, "bracelu": 0x23DE, "braceru": 0x23DE, "square": 0x25A1,
         "blacksquare": 0x25A0, "centerdot": 0x2B1D, "lozenge": 0x25CA, "blacklozenge": 0x29EB, "circlearrowright": 0x21BB,
         "circlearrowleft": 0x21BA, "doteqdot": 0x2251, "varpropto": 0x221D, "smallsmile": 0x2323, "smallfrown": 0x2322,
         "circledS": 0x24C8, "lvertneqq": 0x2268, "gvertneqq": 0x2269, "nleqslant": 0x2270, "ngeqslant": 0x2271,
         "npreceq": 0x22E0, "nsucceq": 0x22E1, "nleqq": 0x2270, "ngeqq": 0x2271, "varsubsetneq": 0x228A,
         "varsupsetneq": 0x228B, "nsubseteqq": 0x2288, "nsupseteqq": 0x2289, "varsubsetneqq": 0x2ACB,
         "varsupsetneqq": 0x2ACC, "nshortmid": 0x2224, "nshortparallel": 0x2226, "ntriangleleft": 0x22EA,
         "ntriangleright": 0x22EB, "eth": 0xF0, "shortmid": 0x2223, "shortparallel": 0x2225, "smallsetminus": 0x2216,
         "thicksim": 0x223C, "thickapprox": 0x2248, "digamma": 0x3DD, "varkappa": 0x3F0, "hbar": 0x210F,
         "backepsilon": 0x3F6, "lhd": 0x25C1, "unlhd": 0x22B4, "rhd": 0x25B7, "unrhd": 0x22B5}
# delimiters no Unicode table names by their TeX command
DELIM = {"(": "(", ")": ")", "[": "[", "]": "]", "<": "\u27e8", ">": "\u27e9", "/": "/", "|": "|", "\\": "\\",
         "\\|": "\u2016", "arrowvert": "\u23d0", "Arrowvert": "\u2016", "lgroup": "\u27ee", "rgroup": "\u27ef",
         "bracevert": "\u23aa", "lmoustache": "\u23b0", "rmoustache": "\u23b1", "vert": "|", "Vert": "\u2016"}
delim = re.compile(r'\\DeclareMathDelimiter\s*\{\\?([^}]+?)\}\s*(?:%[^\n]*\n)?\s*\{\\math\w+\}\s*\{(\w+)\}\s*\{"(\w+)\}\s*\{(\w+)\}\s*\{"(\w+)\}')


def successors(font, slot):
    """The slots a delimiter grows through in `font`'s TFM: larger variants, then extension pieces."""
    d = open(subprocess.check_output(["kpsewhich", font + ".tfm"], text=True).strip(), "rb").read()
    lf, lh, bc, ec, nw, nh, nd, ni, nl, nk, ne, np = struct.unpack(">12H", d[:24])
    info = 24 + 4 * lh
    exten = info + 4 * (ec - bc + 1 + nw + nh + nd + ni + nl + nk)
    out, todo = [], [slot]
    while todo:
        c = todo.pop()
        if c in out or not bc <= c <= ec:
            continue
        out.append(c)
        tag, rem = d[info + 4 * (c - bc) + 2] & 3, d[info + 4 * (c - bc) + 3]
        if tag == 2:
            todo.append(rem)
        elif tag == 3:
            todo += list(d[exten + 4 * rem: exten + 4 * rem + 4])
    return out


SLOTS = {
    0: {0x0b: "\ufb00", 0x0c: "\ufb01", 0x0d: "\ufb02", 0x0e: "\ufb03", 0x0f: "\ufb04", 0x10: "\u0131", 0x11: "\u0237",
        0x12: "`", 0x13: "\u00b4", 0x14: "\u02c7", 0x15: "\u02d8", 0x16: "\u00af", 0x17: "\u02da", 0x18: "\u00b8",
        0x19: "\u00df", 0x1a: "\u00e6", 0x1b: "\u0153", 0x1c: "\u00f8", 0x1d: "\u00c6", 0x1e: "\u0152", 0x1f: "\u00d8",
        0x20: "\u2423", 0x22: "\u201d", 0x27: "\u2019", 0x3c: "\u00a1", 0x3e: "\u00bf", 0x5c: "\u201c", 0x5e: "\u02c6",
        0x5f: "\u02d9", 0x60: "\u2018", 0x7b: "\u2013", 0x7c: "\u2014", 0x7d: "\u02dd", 0x7e: "\u02dc", 0x7f: "\u00a8"},
    1: {0x3d: "/", 0x5b: "\u266d", 0x5c: "\u266e", 0x5d: "\u266f", 0x5e: "\u2323", 0x5f: "\u2322", 0x60: "\u2113",
        0x7b: "\u0131", 0x7c: "\u0237", 0x7d: "\u2118", 0x7e: "\u2192", 0x7f: "\u2040"},
    2: {0x00: "\u2212", 0x70: "\u221a"},
    3: {0x70: "\u221a", 0x71: "\u221a", 0x72: "\u221a", 0x73: "\u221a", 0x74: "\u221a", 0x75: "\u221a", 0x76: "\u221a",
        0x62: "\u02c6", 0x63: "\u02c6", 0x64: "\u02c6", 0x65: "\u02dc", 0x66: "\u02dc", 0x67: "\u02dc"},
    14: {0x39: "\u2500", 0x4b: "\u2500", 0x4c: "\u2500", 0x55: "\u00a5", 0x58: "\u2713", 0x70: "\u231c", 0x71: "\u231d",
         0x72: "\u00ae", 0x78: "\u231e", 0x79: "\u231f", 0x7a: "\u2720"},
    15: {0x5b: "\u02c6", 0x5c: "\u02c6", 0x5d: "\u02dc", 0x5e: "\u02dc"},
}
table, missing = {}, []
for f in ["base/fontmath.ltx", "amsfonts/amssymb.sty", "amsfonts/amsfonts.sty"]:
    for m in decl.finditer(open(root + f, encoding="latin1").read()):
        cmd, font, slot = m[1], m[2], int(m[3], 16)
        c = EXTRA.get(cmd) or chars.get(cmd) or chars.get(ALIAS.get(cmd, "")) or chars.get("mup" + cmd) or EXTRA.get(cmd)
        if font in FAM and c:
            table.setdefault(FAM[font] * 256 + slot, c)
            if font == "largesymbols":
                for k in successors("cmex10", slot):
                    table.setdefault(3 * 256 + k, c)
        else:
            missing.append((cmd, font, slot))
text = open(root + "base/fontmath.ltx", encoding="latin1").read()
for m in delim.finditer(text):
    name, (f1, s1, f2, s2) = m[1], (m[2], int(m[3], 16), m[4], int(m[5], 16))
    c = ord(DELIM[name]) if name in DELIM else EXTRA.get(name) or chars.get(name) or chars.get(ALIAS.get(name, ""))
    if c is None:
        missing.append((name, f1, s1))
        continue
    table.setdefault(FAM[f1] * 256 + s1, c)
    for k in successors("cmex10", s2):
        table.setdefault(3 * 256 + k, c)
# slots by their glyph names in the Type1 fonts, where they differ from the ASCII character or no command draws them
for fam, slots in SLOTS.items():
    for slot, c in slots.items():
        table.setdefault(fam * 256 + slot, ord(c))
# cmmi's capital Greek letters are OT1's; msbm's capitals are double-struck
for k in range(11):
    table.setdefault(256 + k, table[k])
HOLES = {"C": 0x2102, "H": 0x210D, "N": 0x2115, "P": 0x2119, "Q": 0x211A, "R": 0x211D, "Z": 0x2124}
for i in range(26):
    table.setdefault(15 * 256 + 0x41 + i, HOLES.get(chr(65 + i), 0x1D538 + i))
# OMS's capitals are calligraphic
for i, c in enumerate("\U0001d49c\u212c\U0001d49e\U0001d49f\u2130\u2131\U0001d4a2\u210b\u2110\U0001d4a5\U0001d4a6\u2112\u2133\U0001d4a9\U0001d4aa\U0001d4ab\U0001d4ac\u211b\U0001d4ae\U0001d4af\U0001d4b0\U0001d4b1\U0001d4b2\U0001d4b3\U0001d4b4\U0001d4b5"):
    table[2 * 256 + 0x41 + i] = ord(c)
if "--missing" in sys.argv:
    print(missing)
# `|` and `\\|` stay as typed
table[0x26A], table[0x26B] = ord("|"), 0x2016
for k in sorted(table):
    # a text font's ASCII slot draws as itself
    if k >> 8 < 2 and table[k] == k & 0xFF and 32 < table[k] < 127:
        continue
    print(f"{k:04x} {table[k]:x}")
