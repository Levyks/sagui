#!/usr/bin/env python3
"""Generate crates/sagui-icons/src/generated.rs from a local copy of Lucide.

Usage: python scripts/generate-icons.py <path to lucide-static>

<path> is the unpacked `lucide-static` npm package (it has `icons/*.svg`,
`icon-nodes.json` and `LICENSE`). Nothing is downloaded. Every icon of
`icon-nodes.json` is generated, under its current name: the older names that
`icons/` also has are left out. Every generated icon is compared with the
exact source geometry, and the run fails if any point is more than
MAX_ERROR units (of the 24-unit grid) away.

The opcode format is documented on `sagui_core::render::Icon`.
"""

import json
import math
import pathlib
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET

VERSION = "1.96.0"
# A dot is drawn 0.1 long, which rounding can leave 0.14 from its source.
MAX_ERROR = 0.15
# Names that `sagui-icons` has had and that Lucide has since renamed, so that
# programs that use them still build. The value is the current name.
FORMER = {
    "bold": "letter-b",
    "circle-alert": "circle-exclamation-point",
    "history": "rotate-ccw-clock",
    "trash-2": "trash",
    "triangle-alert": "triangle-exclamation-point",
    "unlink": "link-broken",
}
ROOT = pathlib.Path(__file__).resolve().parent.parent
CRATE = ROOT / "crates" / "sagui-icons"

MOVE, LINE, QUAD, CUBIC, CLOSE = range(5)
SNAP_X, SNAP_Y = 0x10, 0x20

NUMBER = re.compile(r"[\s,]*([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)")
FLAG = re.compile(r"[\s,]*([01])")


class Data:
    """Cursor over SVG path data."""

    def __init__(self, text):
        self.text, self.at = text, 0

    def command(self):
        m = re.compile(r"[\s,]*([A-Za-z])").match(self.text, self.at)
        if m:
            self.at = m.end()
            return m.group(1)

    def number(self, pattern=NUMBER):
        m = pattern.match(self.text, self.at)
        if not m:
            raise ValueError(f"bad path data at {self.at}: {self.text}")
        self.at = m.end()
        return float(m.group(1))

    def more(self):
        return bool(self.text[self.at :].strip(" ,\t\r\n"))


def add(a, b):
    return (a[0] + b[0], a[1] + b[1])


def arc(start, rx, ry, rotation, large, sweep, end):
    """SVG endpoint arc as (center, rx, ry, phi, theta, delta), or None for a line."""
    rx, ry = abs(rx), abs(ry)
    if rx == 0 or ry == 0 or start == end:
        return None
    phi = math.radians(rotation)
    cos, sin = math.cos(phi), math.sin(phi)
    hx, hy = (start[0] - end[0]) / 2, (start[1] - end[1]) / 2
    x, y = cos * hx + sin * hy, -sin * hx + cos * hy
    scale = (x / rx) ** 2 + (y / ry) ** 2
    if scale > 1:
        rx, ry = rx * math.sqrt(scale), ry * math.sqrt(scale)
    num = (rx * ry) ** 2 - (rx * y) ** 2 - (ry * x) ** 2
    den = (rx * y) ** 2 + (ry * x) ** 2
    k = math.sqrt(max(num / den, 0))
    if large == sweep:
        k = -k
    cx, cy = k * rx * y / ry, -k * ry * x / rx
    center = (
        cos * cx - sin * cy + (start[0] + end[0]) / 2,
        sin * cx + cos * cy + (start[1] + end[1]) / 2,
    )
    theta = math.atan2((y - cy) / ry, (x - cx) / rx)
    delta = math.atan2((-y - cy) / ry, (-x - cx) / rx) - theta
    if sweep and delta < 0:
        delta += math.tau
    if not sweep and delta > 0:
        delta -= math.tau
    return center, rx, ry, phi, theta, delta


def on_ellipse(a, t):
    """Point and derivative of the arc's ellipse at angle t."""
    (cx, cy), rx, ry, phi, _, _ = a
    cos, sin = math.cos(phi), math.sin(phi)
    u, v = rx * math.cos(t), ry * math.sin(t)
    du, dv = -rx * math.sin(t), ry * math.cos(t)
    return (
        (cx + cos * u - sin * v, cy + sin * u + cos * v),
        (cos * du - sin * dv, sin * du + cos * dv),
    )


def arc_segments(a, end):
    """Cubics of at most a quarter turn each."""
    theta, delta = a[4], a[5]
    n = max(1, math.ceil(abs(delta) / (math.pi / 2) - 1e-6))
    step = delta / n
    k = 4 / 3 * math.tan(step / 4)
    out = []
    for i in range(n):
        p, dp = on_ellipse(a, theta + i * step)
        q, dq = on_ellipse(a, theta + (i + 1) * step)
        if i == n - 1:
            q = end
        out.append((CUBIC, (p[0] + k * dp[0], p[1] + k * dp[1]), (q[0] - k * dq[0], q[1] - k * dq[1]), q))
    return out


def subpaths_of_path(d):
    """Each subpath is (start, [segment], closed). A segment is (op, points..) or
    (CUBIC, c1, c2, end) with `arc` kept beside it for verification."""
    data = Data(d)
    subpaths = []
    pos = start = (0.0, 0.0)
    segments, exact = None, None
    last_c, last_q = None, None

    def finish(closed):
        nonlocal segments
        if segments is not None:
            subpaths.append((start, segments, closed, exact))
            segments = None

    command = None
    while data.more():
        next_command = data.command()
        if next_command:
            command = next_command
        elif command in ("M", "m"):
            command = "L" if command == "M" else "l"
        upper = command.upper()
        base = pos if command.islower() else (0.0, 0.0)

        def point():
            return add(base, (data.number(), data.number()))

        if upper == "Z":
            finish(True)
            pos, last_c, last_q = start, None, None
            continue
        if upper == "M":
            finish(False)
            pos = start = point()
            segments, exact = [], []
            last_c, last_q = None, None
            continue
        if segments is None:
            start, segments, exact = pos, [], []
        c = q = None
        if upper in "LHV":
            if upper == "L":
                end = point()
            elif upper == "H":
                end = (base[0] + data.number(), pos[1])
            else:
                end = (pos[0], base[1] + data.number())
            segments.append((LINE, end))
            exact.append(("line", pos, end))
        elif upper in "CS":
            if upper == "C":
                c1 = point()
            else:
                c1 = (2 * pos[0] - last_c[0], 2 * pos[1] - last_c[1]) if last_c else pos
            c, end = point(), point()
            segments.append((CUBIC, c1, c, end))
            exact.append(("cubic", pos, c1, c, end))
        elif upper in "QT":
            if upper == "Q":
                q = point()
            else:
                q = (2 * pos[0] - last_q[0], 2 * pos[1] - last_q[1]) if last_q else pos
            end = point()
            segments.append((QUAD, q, end))
            exact.append(("quad", pos, q, end))
        elif upper == "A":
            rx, ry, rotation = data.number(), data.number(), data.number()
            large, sweep = data.number(FLAG), data.number(FLAG)
            end = point()
            a = arc(pos, rx, ry, rotation, large, sweep, end)
            if a:
                segments.extend(arc_segments(a, end))
                exact.append(("arc", a))
            elif end != pos:
                segments.append((LINE, end))
                exact.append(("line", pos, end))
        else:
            raise ValueError(f"unknown command {command}")
        pos, last_c, last_q = end, c, q
    finish(False)
    return subpaths


def ellipse_subpath(cx, cy, rx, ry):
    a = ((cx, cy), rx, ry, 0.0, 0.0, math.tau)
    start = (cx + rx, cy)
    return (start, arc_segments(a, start), True, [("arc", a)])


def rect_path(x, y, w, h, rx, ry):
    rx, ry = min(rx, w / 2), min(ry, h / 2)
    if rx <= 0 or ry <= 0:
        return f"M{x} {y}H{x + w}V{y + h}H{x}Z"
    a = f"A{rx} {ry} 0 0 1"
    return (
        f"M{x + rx} {y}H{x + w - rx}{a} {x + w} {y + ry}V{y + h - ry}"
        f"{a} {x + w - rx} {y + h}H{x + rx}{a} {x} {y + h - ry}V{y + ry}{a} {x + rx} {y}Z"
    )


def subpaths_of_element(element):
    tag = element.tag.split("}")[-1]

    def get(name, default=0.0):
        return float(element.get(name, default))

    if element.get("transform"):
        raise ValueError("transform is not supported")
    if tag == "path":
        return subpaths_of_path(element.get("d"))
    if tag == "circle":
        return [ellipse_subpath(get("cx"), get("cy"), get("r"), get("r"))]
    if tag == "ellipse":
        return [ellipse_subpath(get("cx"), get("cy"), get("rx"), get("ry"))]
    if tag == "line":
        return subpaths_of_path(f"M{get('x1')} {get('y1')}L{get('x2')} {get('y2')}")
    if tag == "rect":
        rx = element.get("rx", element.get("ry", "0"))
        ry = element.get("ry", rx)
        return subpaths_of_path(rect_path(get("x"), get("y"), get("width"), get("height"), float(rx), float(ry)))
    if tag in ("polyline", "polygon"):
        values = element.get("points").replace(",", " ").split()
        d = "M" + " ".join(values) + ("Z" if tag == "polygon" else "")
        return subpaths_of_path(d)
    raise ValueError(f"unsupported element <{tag}>")


def quantize(p):
    q = tuple(math.floor(v * 10 + 0.5) for v in p)
    if not all(0 <= v <= 240 for v in q):
        raise ValueError(f"point {p} is outside the 24-unit grid")
    return q


def encode(subpaths):
    """Quantise, then mark which points pixel snapping may move."""
    ops = []  # [kind, [points]]
    dots = []
    for start, segments, closed, _ in subpaths:
        first = quantize(start)
        ops.append([MOVE, [first]])
        pos = first
        kept = 0
        for segment in segments:
            points = [quantize(p) for p in segment[1:]]
            if all(p == pos for p in points):
                continue
            ops.append([segment[0], points])
            pos = points[-1]
            kept += 1
        if closed:
            ops.append([CLOSE, []])
        elif kept == 0:
            # A dot: give it a direction so every backend draws its round caps.
            end = (first[0] + (1 if first[0] < 240 else -1), first[1])
            ops.append([LINE, [end]])
            dots.append(end)
    # A coordinate is snappable when a horizontal or vertical stroke (or the
    # extreme of a curve) uses it. Every point sharing it moves together, so
    # joints stay closed.
    xs, ys = set(), set()
    pos = start = (0, 0)
    for kind, points in ops:
        if kind == MOVE:
            pos = start = points[0]
            continue
        end = start if kind == CLOSE else points[-1]
        leaving = points[0] if points else end
        arriving = points[-2] if len(points) > 1 else pos
        for at, toward in ((pos, leaving), (end, arriving)):
            if at != toward:
                if at[0] == toward[0]:
                    xs.add(at[0])
                if at[1] == toward[1]:
                    ys.add(at[1])
        pos = end
    for x, y in dots:
        xs.add(x)
        ys.add(y)
    out = bytearray()
    for kind, points in ops:
        head = kind
        if points:
            x, y = points[-1]
            head |= (SNAP_X if x in xs else 0) | (SNAP_Y if y in ys else 0)
        out.append(head)
        for p in points:
            out.extend(p)
    return bytes(out)


def decode(data):
    """Polyline samples per subpath of an encoded icon."""
    at, lines, pos, start = 0, [], None, None
    while at < len(data):
        kind = data[at] & 0x0F
        at += 1
        count = {MOVE: 1, LINE: 1, QUAD: 2, CUBIC: 3, CLOSE: 0}[kind]
        points = [(data[at + 2 * i] / 10, data[at + 2 * i + 1] / 10) for i in range(count)]
        at += 2 * count
        if kind == MOVE:
            pos = start = points[0]
            lines.append([pos])
            continue
        if kind == CLOSE:
            points = [start]
        lines[-1].extend(sample([pos] + points))
        pos = points[-1]
    return lines


def sample(p, n=64):
    out = []
    for i in range(1, n + 1):
        t = i / n
        pts = p
        while len(pts) > 1:
            pts = [tuple(a + (b - a) * t for a, b in zip(u, v)) for u, v in zip(pts, pts[1:])]
        out.append(pts[0])
    return out


def sample_exact(subpaths):
    """The source geometry, arcs evaluated exactly rather than as cubics."""
    lines = []
    for start, _, closed, exact in subpaths:
        line = [start]
        for segment in exact:
            if segment[0] == "arc":
                a = segment[1]
                line.extend(on_ellipse(a, a[4] + a[5] * i / 256)[0] for i in range(257))
            else:
                line.extend(sample(list(segment[1:])))
        if closed:
            line.extend(sample([line[-1], start]))
        lines.append(line)
    return lines


def farthest(lines, others, worst):
    """The larger of `worst` and the distance from any sample of `lines` to
    `others`. A point is done as soon as something is within the worst seen so
    far, and the search starts where the last one ended, which is near."""
    segments = []
    for line in others:
        for a, b in zip(line, line[1:] or line):
            dx, dy = b[0] - a[0], b[1] - a[1]
            segments.append((a[0], a[1], dx, dy, dx * dx + dy * dy))
    count, at = len(segments), 0
    for line in lines:
        for x, y in line[::4] + line[-1:]:
            best = math.inf
            for step in range(count):
                # Outwards from the last one: at, at+1, at-1, at+2, ..
                i = (at + (step + 1 >> 1 if step & 1 else -(step >> 1))) % count
                ax, ay, dx, dy, length = segments[i]
                px, py = x - ax, y - ay
                t = 0 if length == 0 else (px * dx + py * dy) / length
                t = 0 if t < 0 else 1 if t > 1 else t
                ex, ey = px - t * dx, py - t * dy
                d = ex * ex + ey * ey
                if d < best:
                    best, nearest = d, i
                    if best <= worst * worst:
                        break
            at = nearest
            worst = max(worst, math.sqrt(best))
    return worst


def error(exact, got, worst):
    """Hausdorff distance, sampled, if it is above `worst`."""
    return farthest(got, exact, farthest(exact, got, worst))


def constant(name):
    return name.upper().replace("-", "_")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    source = pathlib.Path(sys.argv[1])
    names = json.loads((source / "icon-nodes.json").read_text(encoding="utf-8"))
    icons, worst = [], (0.0, "")
    for name in sorted(names):
        svg = ET.parse(source / "icons" / f"{name}.svg").getroot()
        try:
            subpaths = [s for element in svg for s in subpaths_of_element(element)]
            data = encode(subpaths)
        except ValueError as e:
            sys.exit(f"{name}: {e}")
        e = error(sample_exact(subpaths), decode(data), worst[0])
        if e > worst[0]:
            worst = (e, name)
        icons.append((name, data))
    if worst[0] > MAX_ERROR:
        sys.exit(f"{worst[1]} is {worst[0]:.3f} units away from its source")

    out = [
        f"// @generated from Lucide {VERSION} (ISC, parts MIT: see LICENSE-LUCIDE). Do not edit.",
        "// Regenerate with: python scripts/generate-icons.py <path to lucide-static>",
        "",
        "use sagui_core::render::Icon;",
        "",
    ]
    for name, data in icons:
        out.append(f"/// Lucide `{name}`.")
        body = ", ".join(map(str, data))
        out.append(f"pub const {constant(name)}: Icon = Icon::from_data(&[{body}]);")
    for old, name in FORMER.items():
        out.append(f"/// [`{constant(name)}`] under its earlier name, `{old}`.")
        out.append(f"pub const {constant(old)}: Icon = {constant(name)};")
    out += [
        "",
        "/// Every icon with its constant name, for pickers and galleries. Using it",
        "/// keeps all of them in the binary.",
        '#[cfg(feature = "catalog")]',
        "pub static ALL: &[(&str, Icon)] = &[",
    ]
    out += [f'    ("{constant(n)}", {constant(n)}),' for n, _ in icons]
    out += ["];", ""]
    target = CRATE / "src" / "generated.rs"
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text("\n".join(out), encoding="utf-8", newline="\n")
    subprocess.run(["rustfmt", "--edition", "2024", str(target)], check=True)
    shutil.copyfile(source / "LICENSE", CRATE / "LICENSE-LUCIDE")
    total = sum(len(d) for _, d in icons)
    print(f"{len(icons)} icons, {total} data bytes, worst error {worst[0]:.3f} units ({worst[1]})")


if __name__ == "__main__":
    main()
