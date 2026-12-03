"""Ручная подстройка: окно с живой картинкой, кнопками X/Y/Z и крестиком в центре.

    from mcontrol.manual import manual
    pos = manual(m)          # блокирует, пока окно открыто; возвращает (x, y, z), мкм

Клавиши: стрелки — X/Y, > / < — Z (работают и . , без Shift), 1..6 — шаг, c — крестик вкл/выкл, Esc — закрыть.
Крестик рисуется только в окне, в кадры и файлы не попадает.
"""
import threading
import tkinter as tk

import numpy as np
from PIL import Image, ImageTk

STEPS = (0.5, 1, 5, 20, 100, 500)          # мкм


def _stretch(img):
    """Растяжение контраста по перцентилям 0.5–99.5 — чтобы слабые кресты были видны."""
    g = img.astype(np.float32)
    lo, hi = np.percentile(g[::4, ::4], [0.5, 99.5])
    return np.clip((g - lo) * 255 / max(hi - lo, 1), 0, 255).astype(np.uint8)


def manual(m, width=960, step=5):
    s = m.stream
    was = s.on
    s.live(True)
    st = dict(step=step, cross=True, stretch=True, busy=False)

    root = tk.Tk(); root.title("mcontrol: manual")
    canvas = tk.Label(root); canvas.grid(row=0, column=0, columnspan=8)
    info = tk.Label(root, font=("Consolas", 11)); info.grid(row=1, column=0, columnspan=8)

    def move(dx=0, dy=0, dz=0):
        if st["busy"]:
            return
        st["busy"] = True
        def run():
            try:
                m.move(dx=dx * st["step"], dy=dy * st["step"], dz=dz * st["step"])
            finally:
                st["busy"] = False
        threading.Thread(target=run, daemon=True).start()

    b = dict(width=5)
    tk.Button(root, text="X−", command=lambda: move(dx=-1), **b).grid(row=2, column=0)
    tk.Button(root, text="X+", command=lambda: move(dx=+1), **b).grid(row=2, column=1)
    tk.Button(root, text="Y−", command=lambda: move(dy=-1), **b).grid(row=2, column=2)
    tk.Button(root, text="Y+", command=lambda: move(dy=+1), **b).grid(row=2, column=3)
    tk.Button(root, text="Z−", command=lambda: move(dz=-1), **b).grid(row=2, column=4)
    tk.Button(root, text="Z+", command=lambda: move(dz=+1), **b).grid(row=2, column=5)
    sv = tk.StringVar(value=str(step))
    tk.OptionMenu(root, sv, *map(str, STEPS), command=lambda v: st.update(step=float(v))).grid(row=2, column=6)
    tk.Button(root, text="крестик", command=lambda: st.update(cross=not st["cross"])).grid(row=2, column=7)

    keys = {"Left": (-1, 0, 0), "Right": (1, 0, 0), "Up": (0, 1, 0), "Down": (0, -1, 0),
            "greater": (0, 0, 1), "period": (0, 0, 1), "less": (0, 0, -1), "comma": (0, 0, -1)}   # > и < (и без Shift: . ,)
    root.bind("<Key>", lambda e: move(*keys[e.keysym]) if e.keysym in keys else None)
    for i, v in enumerate(STEPS, 1):
        root.bind(str(i), lambda e, v=v: (st.update(step=v), sv.set(str(v))))
    root.bind("c", lambda e: st.update(cross=not st["cross"]))
    root.bind("<Escape>", lambda e: root.destroy())

    def tick():
        f = s.latest
        if f is not None:
            img = f.rgb()
            img = _stretch(img.mean(axis=2)) if st["stretch"] else img
            im = Image.fromarray(img).convert("RGB")
            im = im.resize((width, int(width * im.height / im.width)))
            if st["cross"]:
                a = np.asarray(im).copy(); h, w = a.shape[:2]; L = 25
                a[h // 2, w // 2 - L:w // 2 + L] = (255, 0, 0)
                a[h // 2 - L:h // 2 + L, w // 2] = (255, 0, 0)
                im = Image.fromarray(a)
            canvas.photo = ImageTk.PhotoImage(im)
            canvas.configure(image=canvas.photo)
            x, y, z = f.xyz_um if getattr(f, "xyz_um", None) else (np.nan,) * 3
            info.configure(text=f"x {x:9.2f}  y {y:9.2f}  z {z:8.2f} мкм   шаг {st['step']} мкм"
                                + ("   (едет…)" if st["busy"] else ""))
        root.after(80, tick)

    tick()
    try:
        root.mainloop()
    finally:
        s.live(was)
    return tuple(m.stage.position)
