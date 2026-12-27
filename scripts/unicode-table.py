"""Writes crates/sagui-widgets/src/clusters/table.rs from the tables of the crate
unicode-segmentation, which has the data of Unicode in a form that is easy to read:

    python scripts/unicode-table.py ~/.cargo/registry/src/*/unicode-segmentation-1.13.3/src/tables.rs

The tests of `clusters` compare the result with that crate.
"""
import collections, pathlib, re, sys

LAST = 0x110000
source = open(sys.argv[1], encoding="utf8").read()


def table(name):
    start = source.index(f"const {name}:")
    body = source[start:source.index("];", start)]
    char = r"'(\\u\{[0-9a-f]+\}|\\.|.)'"
    values = ["Any"] * LAST

    def code(text):
        if text.startswith("\\u"):
            return int(text[3:-1], 16)
        plain = {"\\n": 10, "\\r": 13, "\\t": 9, "\\'": 39, "\\\\": 92, '\\"': 34}
        return plain[text] if text[0] == "\\" else ord(text)

    for low, high, value in re.findall(rf"\(\s*{char}\s*,\s*{char}\s*,\s*\w\w_(\w+)\s*\)", body):
        for at in range(code(low), code(high) + 1):
            values[at] = value.replace("_", "").replace("InCBC", "C").replace("ZWJ", "Zwj")
    return values


clusters, words = table("grapheme_cat_table"), table("word_cat_table")
linker = source[source.index("fn is_incb_linker"):source.index("pub mod grapheme")]
for at in re.findall(r"u\{([0-9A-F]+)\}", linker):
    clusters[int(at, 16)] = "Linker"
# Every 28th Korean syllable has no last consonant: `class` knows.
both = [("Syllable" if c in ("LV", "LVT") else c, w) for c, w in zip(clusters, words)]
classes = [pair for pair, _ in collections.Counter(both).most_common()]
assert len(classes) <= 36

data, marks, start, runs = bytearray(), [], 0, 0
for at in range(1, LAST + 1):
    if at < LAST and both[at] == both[start]:
        continue
    if runs % 16 == 0:
        marks.append((start, len(data)))
    runs += 1
    length, kind = at - start, classes.index(both[start]) * 7
    if length < 7:
        data.append(kind + length - 1)
    else:
        data.append(kind + 6)
        # Seven bits at a time, the last one below 128.
        while length > 127:
            data.append(length & 127 | 128)
            length >>= 7
        data.append(length)
    start = at

version = re.search(r"UNICODE_VERSION: \(u64, u64, u64\) = \((.*?)\)", source)[1]
out = [
    "//! Written by scripts/unicode-table.py. Do not edit.\n",
    "use super::{Cluster, Word};\n",
    "/// Of the data.",
    "#[cfg(test)]",
    f"pub const UNICODE: (u64, u64, u64) = ({version});\n",
    "/// What a run of characters is, for clusters and for words.",
    "#[rustfmt::skip]",
    f"pub static CLASSES: [(Cluster, Word); {len(classes)}] = [",
    *(f"    (Cluster::{c}, Word::{w})," for c, w in classes),
    "];\n",
    "/// The first character of every 16th run, and where the run is in [`RUNS`].",
    "#[rustfmt::skip]",
    f"pub static MARKS: [(u32, u16); {len(marks)}] = [",
    *("    " + " ".join(f"({a}, {b})," for a, b in marks[i:i + 8]) for i in range(0, len(marks), 8)),
    "];\n",
    "/// The runs in order. A byte is seven times the class, and the length less one; six",
    "/// means that the length follows, seven bits in a byte, the lowest first.",
    "#[rustfmt::skip]",
    f"pub static RUNS: [u8; {len(data)}] = [",
    *("    " + " ".join(f"{b}," for b in data[i:i + 24]) for i in range(0, len(data), 24)),
    "];",
]
path = pathlib.Path(__file__).parent.parent / "crates/sagui-widgets/src/clusters/table.rs"
path.parent.mkdir(exist_ok=True)
path.write_text("\n".join(out) + "\n", encoding="utf8", newline="\n")
print(len(classes), "classes,", runs, "runs,", len(data) + 8 * len(marks), "bytes")
