"""Each lithography drawing -> every outline as a flat polyline (blocks exploded, arcs and circles to points,
hatches to their boundaries): 'L name' starts a layer, then 'c n x1 y1 ... xn yn' per polyline (c: closed)."""
import sys, ezdxf, math
from ezdxf.disassemble import recursive_decompose
from ezdxf import path as zpath
src, out = sys.argv[1], sys.argv[2]
d = ezdxf.readfile(src); msp = d.modelspace()
by = {}
def add(layer, pts, closed):
    if len(pts) < 2: return
    by.setdefault(layer, []).append((closed, pts))
n_skip = 0
for e in recursive_decompose(msp):
    t = e.dxftype(); lay = e.dxf.layer
    try:
        if t == 'HATCH':
            for p in zpath.from_hatch(e):
                pts = [(v.x, v.y) for v in p.flattening(0.05)]
                add(lay, pts, True)
            continue
        if t in ('DIMENSION', 'TEXT', 'MTEXT', 'ATTRIB', 'POINT', 'SOLID', 'MLEADER', 'LEADER'):
            n_skip += 1; continue
        p = zpath.make_path(e)
        closed = getattr(e, 'closed', False) or t == 'CIRCLE'
        for sp in p.sub_paths():
            pts = [(v.x, v.y) for v in sp.flattening(0.05)]
            c = closed or (len(pts) > 2 and math.dist(pts[0], pts[-1]) < 1e-9)
            if c and len(pts) > 2 and math.dist(pts[0], pts[-1]) < 1e-9: pts = pts[:-1]
            add(lay, pts, c)
    except Exception as ex:
        n_skip += 1
with open(out, 'w') as f:
    for lay, pl in by.items():
        f.write(f"L {lay}\n")
        for c, pts in pl:
            f.write(("1 " if c else "0 ") + str(len(pts)) + " " + " ".join(f"{x:.3f} {y:.3f}" for x, y in pts) + "\n")
print(src, {k: len(v) for k, v in by.items()}, 'skipped', n_skip, sum(len(p) for v in by.values() for _, p in v), 'points')
