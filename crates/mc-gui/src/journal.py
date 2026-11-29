"""MControl lab journal: what was done on a sample, in order, with the maps, the surfaces and the numbers.

    python journal.py PROJECT_FOLDER OUT_FOLDER [SAMPLE_INDEX]

Reads project.json, activity.jsonl and every scan's summary.json, focus.csv, objects.csv and map; writes
OUT_FOLDER/journal.md, OUT_FOLDER/journal.pdf and the figures next to them. Needs numpy, pillow, matplotlib
and reportlab (MControl installs them with MStitch). Without reportlab only the Markdown is written.
"""
import csv
import datetime as dt
import json
import math
import os
import re
import sys

import numpy as np

PROJ, OUT = sys.argv[1], sys.argv[2]
SAMPLE = int(sys.argv[3]) if len(sys.argv) > 3 else None
FIG = os.path.join(OUT, "figures")
os.makedirs(FIG, exist_ok=True)

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402

plt.rcParams.update({"font.size": 9, "axes.spines.top": False, "axes.spines.right": False})
BLUE, ORANGE, GREEN, GREY = "#2563eb", "#d97706", "#059669", "#6b7280"


def load(p, default=None):
    try:
        with open(p, encoding="utf-8") as f:
            return json.load(f)
    except Exception:
        return default


def rows(p):
    try:
        with open(p, encoding="utf-8") as f:
            return list(csv.DictReader(f))
    except Exception:
        return []


def when(s):
    for f in ("%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%d.%m %H:%M"):
        try:
            t = dt.datetime.strptime(s, f)
            if t.year == 1900:
                t = t.replace(year=dt.date.today().year)
            return t
        except Exception:
            pass
    return None


def span(s):
    if s is None:
        return "-"
    s = int(round(s))
    if s < 60:
        return f"{s} s"
    if s < 3600:
        return f"{s // 60} min {s % 60:02d} s"
    return f"{s // 3600} h {(s % 3600) // 60:02d} min"


proj = load(os.path.join(PROJ, "project.json"), {})
samples = proj.get("samples") or [{}]
smp = samples[SAMPLE if SAMPLE is not None else proj.get("active", 0)]
acts = []
try:
    with open(os.path.join(PROJ, "activity.jsonl"), encoding="utf-8") as f:
        for line in f:
            try:
                acts.append(json.loads(line))
            except Exception:
                pass
except Exception:
    pass
for a in acts:
    a["_t"] = when(a.get("t", ""))
acts = [a for a in acts if a["_t"] and (a.get("sample") in (None, smp.get("name")))]

# --- the lattice: stage um -> crosses (X, Y), drawing coordinates
lat, design = smp.get("lattice"), smp.get("design")


def cell(x, y):
    if not lat:
        return None
    o, a, b = lat["origin"], lat["a"], lat["b"]
    m = np.array([[a[0], b[0]], [a[1], b[1]]])
    try:
        i, j = np.linalg.solve(m, [x - o[0], y - o[1]])
    except Exception:
        return None
    return i, j


def square(x, y):
    c = cell(x, y)
    return f"({int(math.floor(c[0]))}, {int(math.floor(c[1]))})" if c else "-"


# --- each selection's scans, with what they left
sel_by_id = {s["id"]: s for s in smp.get("selections", [])}
scans = []
for s in smp.get("selections", []):
    for k, sc in enumerate(s.get("scans", [])):
        e = {"sel": s, "scan": sc, "k": k}
        frames = os.path.join(PROJ, sc.get("frames", "")) if sc.get("frames") else None
        scan_dir = os.path.dirname(frames) if frames else None
        mp = os.path.join(PROJ, sc["map"]) if sc.get("map") else None
        e["summary"] = load(os.path.join(mp, "summary.json"), {}) if mp else {}
        e["focus"] = rows(os.path.join(scan_dir, "focus.csv")) if scan_dir else []
        # the relief only from Stacked scans (autofocus z is too coarse for a 3D view)
        e["relief"] = rows(os.path.join(scan_dir, "relief.csv")) if scan_dir else []
        e["stacked"] = load(os.path.join(scan_dir, "stacked.json"), {}) if scan_dir else {}
        e["objects"] = rows(os.path.join(mp, "objects.csv")) if mp else []
        e["map"] = mp
        e["t"] = when(e["summary"].get("when", "")) or when(sc.get("when", "")) or dt.datetime.min
        e["chosen"] = (s.get("chosen") == sc.get("map")) if s.get("chosen") else None
        scans.append(e)
scans.sort(key=lambda e: e["t"])


def thumb(e, n):
    """The map, made small, from its tiles."""
    mp = e["map"]
    man = load(os.path.join(mp, "manifest.json")) if mp else None
    if not man:
        return None
    from PIL import Image

    W, H = man["size"]
    k = max(1, int(math.ceil(max(W, H) / 1100)))
    img = Image.new("RGB", (max(1, W // k), max(1, H // k)), (255, 255, 255))
    for t in man["tiles"]:
        try:
            im = Image.open(os.path.join(mp, t["file"])).convert("RGBA")
        except Exception:
            continue
        w2, h2 = max(1, im.width // k), max(1, im.height // k)
        im = im.resize((w2, h2))
        img.paste(im, (t["x"] // k, t["y"] // k), im)
    p = os.path.join(FIG, f"map_{n}.jpg")
    img.save(p, quality=85)
    return p


def surface(e, n):
    """The relief a Stacked scan measured: per block, the height where it is sharpest, in 3D and as a heat map."""
    pts = [(float(r["x_um"]), float(r["y_um"]), float(r["z_um"])) for r in e.get("relief", []) if r.get("z_um")]
    if len(pts) < 4:
        return None
    a = np.array(pts)
    x, y, z = a[:, 0], a[:, 1], a[:, 2]
    fig = plt.figure(figsize=(6.2, 3.6))
    ax = fig.add_subplot(1, 2, 1, projection="3d")
    try:
        if np.ptp(x) > 0 and np.ptp(y) > 0:
            ax.plot_trisurf(x, y, z, cmap="viridis", linewidth=0.2, antialiased=True)
        else:
            ax.scatter(x, y, z, c=z, cmap="viridis")
    except Exception:
        ax.scatter(x, y, z, c=z, cmap="viridis")
    ax.set_xlabel("x, um", labelpad=-2)
    ax.set_ylabel("y, um", labelpad=-2)
    ax.set_zlabel("z, um", labelpad=-2)
    ax.tick_params(labelsize=6, pad=0)
    from matplotlib.ticker import MaxNLocator

    for axis in (ax.xaxis, ax.yaxis, ax.zaxis):
        axis.set_major_locator(MaxNLocator(4))
    ax.set_title("relief (Stacked scan)")
    ax2 = fig.add_subplot(1, 2, 2)
    sc = ax2.scatter(x, y, c=z, cmap="viridis", s=14)
    ax2.set_aspect("equal", adjustable="datalim")
    ax2.set_xlabel("x, um")
    ax2.set_ylabel("y, um")
    fig.colorbar(sc, ax=ax2, label="z, um", shrink=0.8)
    ax2.set_title(f"z from {z.min():.1f} to {z.max():.1f} um")
    fig.tight_layout()
    p = os.path.join(FIG, f"surface_{n}.png")
    fig.savefig(p, dpi=150)
    plt.close(fig)
    return p


def objects_of(e):
    um = e["summary"].get("optics", {}).get("um_per_px")
    out = []
    for r in e["objects"]:
        try:
            x, y, w, h = (float(r[k]) for k in ("x_um", "y_um", "w_um", "h_um"))
        except Exception:
            continue
        out.append({"x": x, "y": y, "w": w, "h": h, "whole": r.get("whole") == "1", "sq": square(x, y)})
    return out


def metrics_line(e):
    s = e["summary"]
    m = s.get("mstitch", {})
    c = s.get("crosses", {})
    parts = []
    if c.get("rms_um") is not None:
        parts.append(f"crosses round the lattice {c['rms_um']:.2f} um rms")
    if m.get("pair_rms_px") is not None:
        parts.append(f"frames agree to {m['pair_rms_px']:.2f} px rms")
    if m.get("anchors_used"):
        parts.append(f"{m['anchors_used']} crosses pinned")
    if m.get("objects") is not None:
        parts.append(f"{m['objects']} objects, {m.get('objects_whole', 0)} whole")
    f = s.get("focus", {})
    if f.get("blurred_pct") is not None:
        parts.append(f"{f['blurred_pct']:.0f} % blurred")
    return "; ".join(parts)


# --- the story, in order: scans with their selection, and what else was done between them
story = []
for n, e in enumerate(scans, 1):
    story.append(("scan", e["t"], e))
for a in acts:
    w = a.get("what", "")
    if w in ("lattice", "fit all crosses", "aligned", "export", "calibrated", "design"):
        story.append(("act", a["_t"], a))
story.sort(key=lambda x: x[1] or dt.datetime.min)

first = min([x[1] for x in story if x[1] and x[1] != dt.datetime.min] or [dt.datetime.now()])
last = max([x[1] for x in story if x[1]] or [dt.datetime.now()])
users = sorted({a.get("user") for a in acts if a.get("user")})

# --- figures over the whole sample
figs = {}
# objects found: size distribution
allobj = []
for e in scans:
    if e["chosen"] is False:
        continue
    for o in objects_of(e):
        o["sel"] = e["sel"]["name"]
        allobj.append(o)
if allobj:
    sizes = np.array([max(o["w"], o["h"]) for o in allobj])
    fig, ax = plt.subplots(figsize=(6.2, 2.4))
    ax.hist(sizes, bins=min(30, max(5, len(sizes) // 3)), color=BLUE)
    ax.set_xlabel("object size (longer side), um")
    ax.set_ylabel("count")
    ax.set_title(f"{len(sizes)} objects found on the maps")
    fig.tight_layout()
    figs["objects"] = os.path.join(FIG, "objects.png")
    fig.savefig(figs["objects"], dpi=150)
    plt.close(fig)
# where the time went
tspent = {}
for a in acts:
    if a.get("what") == "time":
        tspent[a.get("in", "?")] = tspent.get(a.get("in", "?"), 0) + float(a.get("s", 0))
for e in scans:
    s = e["summary"]
    if s.get("scan_s"):
        tspent["scanning (stage)"] = tspent.get("scanning (stage)", 0) + float(s["scan_s"])
    if s.get("stitch_s"):
        tspent["stitching"] = tspent.get("stitching", 0) + float(s["stitch_s"])
for a in acts:
    if a.get("what") == "export" and a.get("s"):
        tspent["export"] = tspent.get("export", 0) + float(a["s"])
if tspent:
    k = sorted(tspent, key=tspent.get)
    fig, ax = plt.subplots(figsize=(6.2, 0.35 * len(k) + 0.9))
    ax.barh(k, [tspent[x] / 60 for x in k], color=ORANGE)
    ax.set_xlabel("minutes")
    ax.set_title("where the time went")
    fig.tight_layout()
    figs["time"] = os.path.join(FIG, "time.png")
    fig.savefig(figs["time"], dpi=150)
    plt.close(fig)
# a timeline of the scans
if scans and any(e["summary"].get("scan_s") for e in scans):
    fig, ax = plt.subplots(figsize=(6.2, 0.32 * len(scans) + 1.0))
    for i, e in enumerate(scans):
        s = e["summary"]
        end = e["t"]
        if end == dt.datetime.min:
            continue
        st, sh = float(s.get("stitch_s") or 0), float(s.get("scan_s") or 0)
        t1 = end - dt.timedelta(seconds=st)
        t0 = t1 - dt.timedelta(seconds=sh)
        ax.barh(i, (t1 - t0).total_seconds() / 86400, left=matplotlib.dates.date2num(t0), color=BLUE)
        ax.barh(i, st / 86400, left=matplotlib.dates.date2num(t1), color=GREEN)
    ax.set_yticks(range(len(scans)))
    ax.set_yticklabels([f"{e['sel']['name']} ({e['scan']['mode']})" for e in scans], fontsize=7)
    ax.xaxis_date()
    ax.xaxis.set_major_formatter(matplotlib.dates.DateFormatter("%H:%M"))
    ax.invert_yaxis()
    ax.set_title("scans (blue) and stitching (green)")
    fig.tight_layout()
    figs["timeline"] = os.path.join(FIG, "timeline.png")
    fig.savefig(figs["timeline"], dpi=150)
    plt.close(fig)

# --- the text: Markdown blocks, written to journal.md and set into the PDF
blocks = []  # ("h1"|"h2"|"p"|"md"|"img"|"table", value)
title = f"Lab journal: {smp.get('name', 'sample')}"
blocks.append(("h1", title))
blocks.append(("p", f"Project **{proj.get('name', '')}** · {first:%d.%m.%Y %H:%M} – {last:%d.%m.%Y %H:%M}" + (f" · {', '.join(users)}" if users else "")))

blocks.append(("h2", "The sample"))
facts = []
if design:
    facts.append(f"Crosses: **{design.get('name')}** ({design['n'][0]} x {design['n'][1]}, pitch {design['pitch'][0]:g} um)")
if lat:
    pa, pb = math.hypot(*lat["a"]), math.hypot(*lat["b"])
    turn = math.degrees(math.atan2(lat["a"][1], lat["a"][0]))
    signed = sum(1 for c in smp.get("crosses", []) if c.get("label"))
    facts.append(f"Lattice: pitch {pa:.3f} x {pb:.3f} um, turned {turn:+.3f} deg, {signed} crosses signed, fit {lat.get('rms_um', 0):.2f} um rms")
objs_used = sorted({s.get("objective", "") for s in smp.get("selections", []) if s.get("scans")})
for o in proj.get("objectives", []):
    if o.get("objective") in objs_used:
        m = o.get("m") or [0, 0, 0, 0]
        det = abs(m[0] * m[3] - m[1] * m[2]) if len(m) == 4 else 0
        um = 1 / math.sqrt(det) if det else 0
        cal = f", distortion fitted to {o['calib_rms_px']:.2f} px" if o.get("calib_rms_px") else ""
        facts.append(f"Objective {o['objective']}: {um:.4f} um/px{cal}{', flat field' if o.get('flat_file') else ''}")
facts.append(f"{len(smp.get('selections', []))} selections, {len(scans)} scans")
blocks.append(("p", "\n".join(f"- {f}" for f in facts)))
if smp.get("comment", "").strip():
    blocks.append(("md", smp["comment"]))
if proj.get("comment", "").strip():
    blocks.append(("h2", "Project notes"))
    blocks.append(("md", proj["comment"]))

blocks.append(("h2", "What was done, in order"))
n = 0
seen_comment = set()
for kind, t, x in story:
    if kind == "act":
        w = x.get("what")
        txt = {
            "lattice": f"lattice: {x.get('crosses', '?')} crosses signed, fit {x.get('rms_um', 0):.2f} um rms",
            "fit all crosses": f"lattice fitted through {x.get('crosses', '?')} crosses",
            "aligned": f"maps aligned to the lattice ({x.get('maps', '?')})",
            "export": f"exported {x.get('selections', '')} into {os.path.basename(str(x.get('dir', '')))}",
            "calibrated": f"calibrated {x.get('kind', '')} ({x.get('objective', '')})",
            "design": f"crosses of the sample: {x.get('name', '')}",
        }.get(w, w)
        n += 1
        blocks.append(("p", f"**{n}. {t:%H:%M}** {txt}"))
        continue
    e = x
    s, sc, sm = e["sel"], e["scan"], e["summary"]
    n += 1
    r = s.get("rect", {})
    size = f"{abs(r.get('x1', 0) - r.get('x0', 0)) / 1000:.2f} x {abs(r.get('y1', 0) - r.get('y0', 0)) / 1000:.2f} mm" if r else ""
    tm = f"{t:%H:%M} " if t != dt.datetime.min else ""
    rnd = sc.get("variant") or {}
    rtxt = f", round {rnd.get('round')}/{rnd.get('of')}" + (" (chosen)" if e["chosen"] else "") if rnd else ""
    line = (f"**{n}. {tm}{s.get('name')}**: {sc.get('mode', '').lower()} scan{rtxt}, {s.get('objective')}, {size}, "
            f"{sc.get('n_frames')} frames in {span(sm.get('scan_s'))}, stitched in {span(sm.get('stitch_s'))}")
    if not sc.get("map"):
        line += f" (no map: {sc.get('note') or 'not stitched'})"
    blocks.append(("p", line))
    if s["id"] not in seen_comment and s.get("comment", "").strip():
        seen_comment.add(s["id"])
        blocks.append(("md", s["comment"]))
    ml = metrics_line(e)
    if ml:
        blocks.append(("p", f"Quality: {ml}."))
    if e["chosen"] is False:
        continue  # a round that lost the vote: the numbers only
    p = thumb(e, n)
    if p:
        blocks.append(("img", (p, f"map {n}: {s.get('name')}")))
    p = surface(e, n)
    if p:
        st = e.get("stacked") or {}
        blocks.append(("img", (p, f"relief {n}" + (f": {st.get('layers')} layers {st.get('step_um')} um apart" if st else ""))))
    ob = objects_of(e)
    if ob:
        big = sorted(ob, key=lambda o: -max(o["w"], o["h"]))[:8]
        rowsx = [["size, um", "square (X, Y)", "x, y (stage um)", "whole"]] + [
            [f"{o['w']:.0f} x {o['h']:.0f}", o["sq"], f"{o['x']:.0f}, {o['y']:.0f}", "yes" if o["whole"] else "cut"] for o in big]
        blocks.append(("p", f"{len(ob)} objects on this map; the largest:"))
        blocks.append(("table", rowsx))

if figs:
    blocks.append(("h2", "Summary"))
    for k in ("objects", "timeline", "time"):
        if k in figs:
            blocks.append(("img", (figs[k], k)))

# --- Markdown
md = []
for k, v in blocks:
    if k == "h1":
        md.append(f"# {v}\n")
    elif k == "h2":
        md.append(f"\n## {v}\n")
    elif k in ("p", "md"):
        md.append(v.strip() + "\n")
    elif k == "img":
        md.append(f"![{v[1]}](figures/{os.path.basename(v[0])})\n")
    elif k == "table":
        md.append("| " + " | ".join(v[0]) + " |")
        md.append("|" + "---|" * len(v[0]))
        for r in v[1:]:
            md.append("| " + " | ".join(r) + " |")
        md.append("")
with open(os.path.join(OUT, "journal.md"), "w", encoding="utf-8") as f:
    f.write("\n".join(md))

# --- PDF
try:
    from reportlab.lib import colors
    from reportlab.lib.pagesizes import A4
    from reportlab.lib.styles import ParagraphStyle
    from reportlab.lib.units import mm
    from reportlab.pdfbase import pdfmetrics
    from reportlab.pdfbase.ttfonts import TTFont
    from reportlab.platypus import Image, Paragraph, SimpleDocTemplate, Spacer, Table, TableStyle
except ImportError:
    print("journal.md written (no reportlab: no PDF)")
    sys.exit(0)

fd = os.path.join(matplotlib.get_data_path(), "fonts", "ttf")
pdfmetrics.registerFont(TTFont("DV", os.path.join(fd, "DejaVuSans.ttf")))
pdfmetrics.registerFont(TTFont("DVB", os.path.join(fd, "DejaVuSans-Bold.ttf")))
pdfmetrics.registerFont(TTFont("DVI", os.path.join(fd, "DejaVuSans-Oblique.ttf")))
pdfmetrics.registerFont(TTFont("DVM", os.path.join(fd, "DejaVuSansMono.ttf")))
from reportlab.lib.fonts import addMapping  # noqa: E402

addMapping("DV", 0, 0, "DV")
addMapping("DV", 1, 0, "DVB")
addMapping("DV", 0, 1, "DVI")
addMapping("DV", 1, 1, "DVB")
st = {
    "h1": ParagraphStyle("h1", fontName="DVB", fontSize=17, leading=21, spaceAfter=4),
    "h2": ParagraphStyle("h2", fontName="DVB", fontSize=12.5, leading=16, spaceBefore=10, spaceAfter=4, textColor=colors.HexColor("#1f2937")),
    "h3": ParagraphStyle("h3", fontName="DVB", fontSize=10.5, leading=14, spaceBefore=6, spaceAfter=2),
    "p": ParagraphStyle("p", fontName="DV", fontSize=9.2, leading=13, spaceAfter=4),
    "li": ParagraphStyle("li", fontName="DV", fontSize=9.2, leading=13, leftIndent=12, bulletIndent=2, spaceAfter=1),
    "cap": ParagraphStyle("cap", fontName="DVI", fontSize=8, leading=10, textColor=colors.HexColor("#6b7280"), spaceAfter=6),
}


def inline(t):
    t = t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    t = re.sub(r"\*\*(.+?)\*\*", r"<b>\1</b>", t)
    t = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<i>\1</i>", t)
    t = re.sub(r"`(.+?)`", r'<font face="DVM">\1</font>', t)
    return t


def md_flow(text):
    out = []
    para = []

    def flush():
        if para:
            out.append(Paragraph(inline(" ".join(para)), st["p"]))
            para.clear()

    for line in text.splitlines():
        s = line.strip()
        if not s:
            flush()
            continue
        m = re.match(r"^(#{1,3})\s+(.*)", s)
        if m:
            flush()
            out.append(Paragraph(inline(m.group(2)), st["h3" if len(m.group(1)) > 1 else "h2"]))
            continue
        m = re.match(r"^[-*]\s+\[( |x|X)\]\s+(.*)", s)
        if m:
            flush()
            out.append(Paragraph(inline(m.group(2)), st["li"], bulletText="[x]" if m.group(1).lower() == "x" else "[  ]"))
            continue
        m = re.match(r"^([-*]|\d+\.)\s+(.*)", s)
        if m:
            flush()
            out.append(Paragraph(inline(m.group(2)), st["li"], bulletText="•" if m.group(1) in "-*" else m.group(1)))
            continue
        para.append(s)
    flush()
    return out


W = A4[0] - 30 * mm
flow = []
for k, v in blocks:
    if k in ("h1", "h2"):
        flow.append(Paragraph(inline(v), st[k]))
    elif k in ("p", "md"):
        flow += md_flow(v)
    elif k == "img":
        from PIL import Image as PI

        w, h = PI.open(v[0]).size
        iw = min(W, w * 0.75)
        ih = iw * h / w
        if ih > 120 * mm:
            ih = 120 * mm
            iw = ih * w / h
        flow.append(Image(v[0], width=iw, height=ih))
        flow.append(Paragraph(inline(v[1]), st["cap"]))
    elif k == "table":
        t = Table([[Paragraph(inline(c), st["p"]) for c in r] for r in v], hAlign="LEFT")
        t.setStyle(TableStyle([("GRID", (0, 0), (-1, -1), 0.3, colors.HexColor("#d1d5db")),
                               ("BACKGROUND", (0, 0), (-1, 0), colors.HexColor("#f3f4f6")),
                               ("VALIGN", (0, 0), (-1, -1), "TOP")]))
        flow.append(t)
        flow.append(Spacer(1, 4))


def footer(c, d):
    c.saveState()
    c.setFont("DV", 7.5)
    c.setFillColor(colors.HexColor("#9ca3af"))
    c.drawString(15 * mm, 10 * mm, f"MControl lab journal · {smp.get('name', '')}")
    c.drawRightString(A4[0] - 15 * mm, 10 * mm, f"{d.page}")
    c.restoreState()


doc = SimpleDocTemplate(os.path.join(OUT, "journal.pdf"), pagesize=A4, leftMargin=15 * mm, rightMargin=15 * mm,
                        topMargin=14 * mm, bottomMargin=16 * mm, title=title, author="MControl")
doc.build(flow, onFirstPage=footer, onLaterPages=footer)
print("journal.md and journal.pdf written")
