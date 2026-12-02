"""Your own auto exposure, run once before a scan (MControl's server must be running).

The exposure is set so that the brightest 0.5 % of the view sits at TARGET of the range (nothing saturated).
Change `measure` to whatever you want to hold steady (a percentile, the substrate's median, a region...).
"""
import numpy as np
from mcontrol import Microscope

TARGET = 0.80          # of the range
STEPS = 10


def measure(frame):
    """the brightest 0.5 % of the frame, as a fraction of the range (12 bits: / 4095)"""
    raw = frame.raw if hasattr(frame, "raw") else np.asarray(frame)
    top = (1 << frame.bits) - 1 if hasattr(frame, "bits") else raw.max()
    return float(np.percentile(raw, 99.5)) / top


with Microscope() as m:
    e = m.exposure_ms
    for step in range(STEPS):
        f = m.snap()
        p = measure(f)
        nxt = e * 0.5 if p > 0.98 else e * TARGET / max(p, 1e-3)
        nxt = min(max(nxt, 0.05), 2000.0)
        print(f"step {step}: exposure {e:.2f} ms, brightest at {p * 100:.0f} %")
        if abs(nxt / e - 1) < 0.03:
            break
        m.exposure_ms = e = nxt
    print(f"exposure {e:.2f} ms")
