"""How true an export is: every lattice cross in every selection's squares against where the lattice has it, and
the same squares of different selections against each other.

    python stitch_quality.py EXPORT_FOLDER [--pitch 90]

Run with MStitch's Python (it has numpy and pillow; mstitch.reference does the correlation):
    %LOCALAPPDATA%\\MControl\\mstitch\\venv\\Scripts\\python.exe stitch_quality.py export\\name

The squares are cut along the lattice (pixel p of square (i, j) is lattice point i + (p - pad + 1/2) / n), so a
cross should sit exactly at a square's corner, and the same object at the same pixel in every selection's square.
What is measured, in um (the pitch from the drawing):
- crosses: each found at a node (two dark lines through it), its distance from the node; per selection the mean
  (the map as a whole) and the rest (the map's own bending: what the stitch did wrong), and how much of the rest
  a turn and a scale of the map would take out;
- pairs: the squares two selections share, cut in tiles with something in them; each tile's shift between the two."""
import argparse
import collections
import re
from pathlib import Path

import numpy as np
from PIL import Image

from mstitch.reference import blur, phase_shift, shrink

PAD = 2


def grey(f):
    return np.asarray(Image.open(f).convert("RGB"), np.float32).mean(axis=2)


def squares(folder):
    d = collections.defaultdict(dict)
    for f in Path(folder).glob("*.png"):
        m = re.match(r"(.+)_(-?\d+)_(-?\d+)$", f.stem)
        if m:
            d[m.group(1)][(int(m.group(2)), int(m.group(3)))] = f
    return d


def mosaic(cells):
    """the selection's squares side by side (i to the right, j up); node (i, j) at ((i - i0) n - 1/2, (j1 - j) n - 1/2)"""
    n = grey(next(iter(cells.values()))).shape[0] - 2 * PAD
    i0, i1 = min(i for i, _ in cells), max(i for i, _ in cells)
    j0, j1 = min(j for _, j in cells), max(j for _, j in cells)
    m = np.full(((j1 - j0 + 1) * n, (i1 - i0 + 1) * n), np.nan, np.float32)
    for (i, j), f in cells.items():
        g = grey(f)[PAD:PAD + n, PAD:PAD + n]
        m[(j1 - j) * n:(j1 - j + 1) * n, (i - i0) * n:(i - i0 + 1) * n] = g
    return m, n, i0, j1


def cross_at(m, X, Y, n):
    R, r0 = int(0.05 * n), max(3, int(0.012 * n))
    x0, y0 = int(round(X)), int(round(Y))
    if y0 - R < 0 or x0 - R < 0 or y0 + R + 1 > m.shape[0] or x0 + R + 1 > m.shape[1]:
        return None
    w = m[y0 - R:y0 + R + 1, x0 - R:x0 + R + 1]
    if np.isnan(w).any():
        return None
    w = -(w - blur(w, max(2, R / 3)))
    far = np.abs(np.arange(-R, R + 1)) > r0
    out = []
    for ax in (0, 1):
        prof = np.median((w if ax == 0 else w.T)[far], axis=0)
        k = int(np.argmax(prof))
        noise = 1.4826 * np.median(np.abs(prof - np.median(prof))) + 1e-6
        if k < 1 or k > len(prof) - 2 or (prof[k] - np.median(prof)) / noise < 8:
            return None
        a, b, c = prof[k - 1], prof[k], prof[k + 1]
        out.append(k - R + 0.5 * (a - c) / (a - 2 * b + c) + (x0 if ax == 0 else y0))
    return out


def crosses(cells, pitch):
    m, n, i0, j1 = mosaic(cells)
    um = pitch / n
    rows = []
    for i in range(i0, i0 + m.shape[1] // n + 1):
        for j in range(j1 - m.shape[0] // n, j1 + 1):
            X, Y = (i - i0) * n - 0.5, (j1 - j) * n - 0.5
            r = cross_at(m, X, Y, n)
            if r:
                rows.append([i, j, (r[0] - X) * um, -(r[1] - Y) * um])
    return np.array(rows), um


def turn_scale_left(a, pitch):
    """what is left after the best turn + scale + shift of the whole map"""
    p = a[:, :2] * pitch
    p -= p.mean(0)
    A = np.zeros((2 * len(a), 4))
    A[0::2, 0], A[1::2, 1] = 1, 1
    A[0::2, 2], A[0::2, 3], A[1::2, 2], A[1::2, 3] = p[:, 0], -p[:, 1], p[:, 1], p[:, 0]
    x, *_ = np.linalg.lstsq(A, a[:, 2:].ravel(), rcond=None)
    r = (a[:, 2:].ravel() - A @ x).reshape(-1, 2)
    return np.sqrt((r ** 2).sum(1).mean()), x[2] * 1e6, x[3] * 1e6


def pair(A, B, pitch, tile_um=14.0):
    keys = sorted(set(A) & set(B))
    if not keys:
        return None
    N = min(grey(A[keys[0]]).shape[0], grey(B[keys[0]]).shape[0]) - 2 * PAD
    um = pitch / N
    T = max(32, int(tile_um / um) // 2 * 2)
    out = []
    for key in keys:
        a = shrink(grey(A[key])[PAD:-PAD, PAD:-PAD], N, N)
        b = shrink(grey(B[key])[PAD:-PAD, PAD:-PAD], N, N)
        for y in range(0, N - T + 1, T // 2):
            for x in range(0, N - T + 1, T // 2):
                ta, tb = a[y:y + T, x:x + T], b[y:y + T, x:x + T]
                ta, tb = blur(ta, 1) - blur(ta, T / 8), blur(tb, 1) - blur(tb, T / 8)
                if ta.std() < 1.5 or tb.std() < 1.5:
                    continue
                d, z = phase_shift((ta - ta.mean()) / ta.std(), (tb - tb.mean()) / tb.std())
                if z >= 10 and np.hypot(*d) < T / 4:
                    out.append([d[0] * um, -d[1] * um])
    return np.array(out) if out else None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("folder")
    ap.add_argument("--pitch", type=float, default=90.0, help="the lattice's pitch, um (the drawing's)")
    a = ap.parse_args()
    sq = squares(a.folder)
    print(f"{len(sq)} selections, pitch {a.pitch} um\n\nCrosses against the lattice (um):")
    for name, cells in sorted(sq.items()):
        c, um = crosses(cells, a.pitch)
        if len(c) == 0:
            print(f"  {name}: no crosses found ({um:.4f} um/px)")
            continue
        d = c[:, 2:]
        rest = d - d.mean(0)
        line = (f"  {name}: {len(c)} crosses at {um:.4f} um/px; as a whole {np.round(d.mean(0), 2)}; "
                f"bent {np.sqrt((rest ** 2).sum(1).mean()):.2f} rms, worst {np.hypot(*rest.T).max():.2f}")
        if len(c) >= 4:
            left, ppm, urad = turn_scale_left(c, a.pitch)
            line += f"; after a turn ({urad:+.0f} urad) and scale ({ppm:+.0f} ppm): {left:.2f} rms"
        print(line)
    print("\nThe same squares in two selections (shift of tiles with something in them, um):")
    names = sorted(sq)
    for x in range(len(names)):
        for y in range(x + 1, len(names)):
            v = pair(sq[names[x]], sq[names[y]], a.pitch)
            if v is not None and len(v):
                r = v - np.median(v, 0)
                print(f"  {names[x]} / {names[y]}: {len(v)} tiles; as a whole {np.round(np.median(v, 0), 2)}; "
                      f"apart {np.sqrt((r ** 2).sum(1).mean()):.2f} rms, worst {np.hypot(*r.T).max():.2f}")


if __name__ == "__main__":
    main()
