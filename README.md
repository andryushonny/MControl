<p align="center"><img src="docs/img/logo.png" width="150" alt="MControl"></p>

<h1 align="center">MControl</h1>

<p align="center"><b>From a microscope to a lithography-ready AutoCAD drawing, automatically.</b><br>
Optosky ATR8300 microscope · MindVision camera · MStitch · AutoCAD DXF</p>

---

**The problem.** Before writing new structures by lithography on a chip, you need a precise picture of what is already there: flakes, crystals, earlier layers, all placed against the chip's numbered alignment crosses. Until now this meant hours of manual work: moving the stage by hand across the surface, choosing the interesting places, photographing them frame by frame, and then fitting the photos together and onto the drawing in AutoCAD by eye, one photo at a time.

**What MControl does.** You draw a rectangle on the map, and MControl scans it, keeps it in focus, stitches the frames into one map, finds the alignment crosses, puts the map onto the lithography drawing and writes a DXF: the photos cut into the drawing's squares, each on its real crosses, on its own layer, over the original drawing. Typical accuracy on a real chip: **0.4 µm rms, under 1 µm worst case**, against a 200 µm cross pitch.

![mc-operator with a stitched map and the lattice of crosses](docs/img/operator.png)

## Contents
- [What is in the box](#what-is-in-the-box)
- [Quick start](#quick-start)
- [How to scan a sample, step by step](#how-to-scan-a-sample-step-by-step)
- [User guide: the operator program](#user-guide-the-operator-program)
- [The queue, notes and the lab journal](#the-queue-notes-and-the-lab-journal)
- [How the stitching reaches a micron](#how-the-stitching-reaches-a-micron)
- [The drawing for AutoCAD](#the-drawing-for-autocad)
- [Summary: how well a stitch went](#summary-how-well-a-stitch-went)
- [How the server works](#how-the-server-works) · [Python API](#python-api) · [Network and security](#network-and-security) · [Errors](#errors) · [Protocol](#protocol-for-other-languages) · [Build and test](#build-and-test)
- [Contact](#contact)

## What is in the box

| Program | Where | What |
|---|---|---|
| `mc-server.exe` | PC 1, at the microscope | Drives the stage, focus, light, laser and camera; sends frames over the network; keeps the instrument safe |
| `mc-operator.exe` | PC 2, the operator | The program you work in: map, selections, scans, lattice of crosses, export to DXF |
| [MStitch](https://github.com/andryushonny/MStitch) | PC 2 | The stitcher (C++ / CUDA, Python module) that `mc-operator` calls for every scan |
| `mcontrol` (Python) | any PC | The same microscope from your own scripts and notebooks |
| Web page | any browser in the lab | Live picture and what the operator is doing, read only |

![Who runs what](docs/img/architecture.png)

## Quick start

**1. PC 1, the microscope PC**
1. Install the MindVision SDK (`MindVision Platform Setup`, <https://www.mindvision.com.cn>).
2. Close the Optosky software: it holds the COM port and the camera.
3. Download `mc-server.exe` from [Releases](../../releases) and run it. It finds the controller and the camera by itself and prints its addresses:

   ![mc-server](docs/img/server-log.png)

   ```
   mc-server.exe                  # finds the controller on its own
   mc-server.exe --port COM4      # or name the port
   mc-server.exe --sim            # simulator: no hardware, for trying things out
   ```
   Ctrl+C stops it; before exiting it stops the stage and switches the laser, motors and light off.

   Like a game server it keeps a log of every day in `logs\mc-server-YYYY-MM-DD.log` next to the exe: who joined (user@PC, address, role) and when, who took and gave back control, everything done, and when someone leaves, how long they stayed and what they did (`→ operator andrey@PC2 joined, takes control`, `← … after 1 h 12 min: 412 commands, 300 frames taken, 85 moves`).

**2. PC 2, the operator**
1. Download `mc-operator.exe` from [Releases](../../releases) and run it. It finds the server on the local network (or type its address in Settings → *Server*). The status bar turns green: *Connected*.
2. Nothing to install for stitching: at its first start `mc-operator` installs [MStitch](https://github.com/andryushonny/MStitch) by itself (Python included, into `%LOCALAPPDATA%\MControl\mstitch`, a few minutes, shown in the status bar) and keeps it up to date at every start. Settings → *MStitch* → *Install / update* does it on demand.
3. For your own Python scripts only: install [uv](https://docs.astral.sh/uv/) and see [Python API](#python-api).

**3. The two PCs.** Any local network works. The simplest and fastest is a direct cable with fixed addresses, e.g. PC 1 `192.168.50.1`, PC 2 `192.168.50.2`, mask `255.255.255.0`. If PC 2 cannot connect, check with `Test-NetConnection 192.168.50.1 -Port 5160` in PowerShell on PC 2.

## How to scan a sample, step by step

**Once per objective** (Calibrate menu, on a clean even part of the substrate; kept in the project):

| Step | Why |
|---|---|
| **Orientation** (3 frames) | how the camera is turned or mirrored against the stage, and the µm per pixel |
| **Distortion** (9 frames, on a spot with texture) | the lens's barrel / pincushion and decentering (k1, k2, k3, p1, p2): frames are made straight before stitching |
| **Flat field** (25 frames + 2 dark) | the frame darker to its edges (vignetting) is divided out of live pictures and scans |
| **Scale vs focus** | how much the picture grows with z; each frame of a scan is brought back to one scale |
| **White balance** | grey stays grey on the map and in the export |
| **Controls → From a corner of the substrate** | put a corner of the substrate on the crosshair and say which corner it is: the picture on the screen and the arrow keys then match the way you see the substrate |

**For every sample:**

1. **Choose the crosses** (Lattice tool, `L` → *Crosses*): *Optical 30 × 30, 200 µm* or *E-beam 56 × 56, 90 µm*. Once per sample; it fixes the numbering and gives drawing coordinates.
2. **Look around** (Explore, `E`): arrows move, double click goes there, the wheel zooms. Where the camera stood still a small copy stays on the map.
3. **Select** (`S`): two clicks are the corners of a rectangle. It shows how many frames it takes; the list on the left is the drawing order (top on top) and later the order of the layers in the DXF.
4. **Scan**: *Quick scan* for a look, *Quality scan* for the export. A quality scan runs in rounds (Settings, *Quality rounds*, 3 by default): each round is scanned and stitched anew with a different grid shift, overlap and order, and the best by all the Summary numbers is kept. Scans wait in a queue grouped by objective; the map appears as soon as it is stitched.
5. **Sign the crosses** (`L`): click a cross on the stitched map (found to a tenth of a pixel) and type its X, Y from the sample. Two crosses give the lattice; **three, not on one line**, are better. The program compares the map round them with the lithography drawing (the numbers next to each cross are not symmetric) and turns the lattice the drawing's way round; the panel says what it found.
6. **Fit to all crosses**: every cross of the lattice is looked for on the map and the lattice is fitted through all of them, so it is right far from the signed ones too.
7. **Align maps to the lattice** when there is more than one selection: each map is moved onto the crosses on it, so neighbouring selections meet pixel to pixel.
8. **Check Summary**: green is good; a red number says what to look at (see [Summary](#summary-how-well-a-stitch-went)).
9. **Cut and export DXF**: every ticked selection is cut into the drawing's squares and written into one drawing, a layer each, over the lithography drawing. *Open folder* shows it; the `.zip` next to it is the same folder in one file.

**Tips.** Scan a little beyond the area you need, so the crosses round it are inside the map. Keep the sample flat and clean; autofocus follows the surface within *Autofocus window* (±50 µm by default). The stage approaches every frame from the same side (*Backlash approach*), so the backlash does not shift frames.

## User guide: the operator program

![The lattice tool: signed crosses, the lattice and its numbers, the drawing check](docs/img/lattice.png)

**Top bar**

| Button | What |
|---|---|
| Explore `E` / Select `S` / Lattice `L` | the tool for clicks on the map |
| Snap | one frame into the preview |
| Raman | a Raman spectrum where the red ring (the laser spot) is, with a frame of the place; right click: the Raman window (below) |
| Stop `Space` | stops the stage and the scan, pauses the queue |
| Light, Laser | on / off; Settings → Laser *Lock* locks the laser (and Raman) in this program |
| Focus | autofocus here |
| Summary | how well each stitch went (below) |
| Keys | every action and its key; change any of them |
| Controls | how the picture stands on the screen, which way the arrows move, the camera's orientation, from a corner of the substrate |
| Calibrate | Orientation, Distortion, White balance, Flat field, Scale vs focus |
| Follow `F` / Fit `Home` | the view follows the camera / shows everything |
| On the microscope | the objective now on the microscope |
| Cut and export DXF | the drawing (below) |
| Open project, Settings | a project is a folder: `project.json`, scans, maps, exports |

**Left panel: samples and selections.** Each selection has its colour, objective, opacity and scans; *Mark entity* says what it is (Crystal, Cross, Dirt, Other; the classes and their colours in Settings → *Entity classes*), shown as a chip on the card and on the map, for labelling a dataset; *Quick scan*, *Quality scan*, *Up* / *Down* (drawing and layer order), *Go* (stage to its centre), *Show*, *Stitch again* (the last frames, stitched anew), *Move map* (by hand, with the arrows, a pixel at a time), *Delete*. The tick says whether it goes into the export.

**Right panel** (with the Lattice tool): the drawing's crosses, the signed crosses and their numbers, the fit (pitch, turn, rms), the check against the drawing, *Fit to all crosses*, *Level grid*, *Align maps to the lattice*.

**Bottom**: the log and the status bar (link, objective, stage position, the scan running and time left, the queue).

**Settings** (most used)

| Setting | Default | What |
|---|---|---|
| Overlap quick / quality | 0.25 / 0.35 | part of the field neighbouring frames share |
| Quality rounds | 3 | quality scans in rounds, the best kept (quick: always 1) |
| Autofocus while scanning, window | on, ±50 µm | how far from where the scan started focus may go |
| Autofocus: Fast / **Precise** | Precise | *Fast*: only clearly blurred frames are refocused (climbing in z). *Precise*: also every few frames and at any small drop: 5 frames half a depth of field apart, the peak fitted (to about a tenth of the depth of field), approached from below. Sharpness is Tenengrad on the full-resolution green, over the most detailed quarter of the frame |
| Settle before a frame, Backlash approach | 30 ms, 20 µm | still and backlash-free frames |
| Flat field strength | 1 | how much of the vignetting is divided out |
| Export overlap | 20 µm | each exported square reaches this far past its crosses: every cross whole in every picture |
| Export transparency | 70 % | the selections' layers in the DXF (AutoCAD's layer transparency) |
| MStitch | installed by itself | *Install / update*; *MStitch command* only to use a Python of your own |

## Raman spectra

The ATR8300's own spectrometer, driven the way the Optosky software drives it (same commands, same Raman-shift calibration, so the numbers match its program). *Raman* in the top bar takes one spectrum where the **red ring** on the map is: the laser spot.

1. **Find the spot once per objective**: Raman window → *Find spot* (on bare substrate, in focus): lamp off, laser at 1–2 mW, one frame; the brightest blob is the spot, its offset from the frame centre is kept. You can also type it.
2. **Bring the flake into the ring** (the Al crosses next to it do not matter: only what is in the ring counts) and press *Raman* (or its key, set in *Keys*).
3. What happens: a frame of the place (as it is lit), then the lamp off, a **dark** spectrum (laser off), the laser on at the set power, *integration × average*, the laser off, the lamp back. The difference is the spectrum.
4. It is kept in the project, `raman/<sample>/R001_<time>/`: `frame.png`, `spectrum.csv` (pixel, Raman shift 1/cm, raw, dark, dark subtracted: the Optosky software's columns), `spectrum.json` (where, when, settings, calibration, where the spot is in the frame). On the map each spectrum is a magenta dot with its name; the Raman window lists them, draws the one picked (the silicon line at 520 1/cm marked), *Go there*, a note into the lab journal.

**Power.** BiSbTeSe and other thin dark flakes absorb strongly and burn: start at 1–5 mW, a short integration, and check that a second spectrum on the same place matches the first. The laser can be locked in this program (Settings → Laser *Lock*, or *Laser locked* in the Raman window), so a stray click or key burns nothing; on the server it is blocked by `--no-laser`. If the controller does not report its laser limit, `--laser-max` (100 mW by default) is the limit.

| Setting (Raman window) | Default | What |
|---|---|---|
| Laser | 5 mW | on the sample |
| Integration × average | 1000 ms × 1 | one spectrum: integration × average (× 2 with the dark), at most 100 s |
| Dark first | on | a spectrum with the laser off, subtracted |
| Laser spot | 0, 0 µm | from the frame centre; *Find spot* measures it |

## The queue, notes and the lab journal

**Queue** (status bar → *Queue...*): every scan waiting, in order. *Pause* stops the scan running after the frame it is taking (the stage stays where it is) and holds the queue; *Resume* goes on from the next frame. Drag a row by its handle to change the order; × takes it out. The queue is kept in the project: if the program is closed or crashes, it is there at the next start, and a scan cut short is put back at the top (paused, waiting for *Resume*).

**Notes**: *Notes* on a selection (what lies in it: flakes, crystals, contacts, how many), *Sample notes* under the sample's name (substrate, crosses, what was found) and *Notes* in the top bar (the project). A Markdown editor with a toolbar (heading, bold, italic, list, to-do), a live preview and a template to fill in, so a few words take a few seconds. The first line shows in the selection's card.

**Lab journal**: with every export, `journal/journal.pdf` and `journal.md` next to the drawing (Settings → *Lab journal*, on by default; switch it off if you do not want it). Written by itself from what was done, in historical order:
1. the sample: crosses, lattice, objectives and their calibration, your notes;
2. every scan in the order it was made: selection, objective, size, frames and time, stitching time, quality numbers, the stitched map, the objects found on the map with their size and the square of the drawing they lie in (so you can find "the 120 µm flake" again), your notes on that selection; and between them the lattice, alignment and exports;
3. the Raman spectra: where (square of the drawing, stage), settings, the strongest line, each spectrum drawn, your notes;
4. summary charts: object sizes, a timeline of scans and stitching, where the time went.

Markdown is the source (plain text, opens anywhere, easy to edit or paste into a lab notebook); the PDF is set from it with the figures. The history comes from `activity.jsonl` in the project folder: one line per action (selection drawn, scan queued / started / done with its times, crosses signed, align, export, calibrations, pauses, notes) and the time spent in each tool, for statistics on how to make the work faster.

## How the stitching reaches a micron

![From frames to the drawing](docs/img/pipeline.png)

A 10× frame is about 1 mm wide with 0.43 µm pixels; a stage is repeatable to a few µm. Placing frames by the stage alone leaves steps of several µm at the seams, and the error grows across a map. MControl removes the error at each source:

| Source of error | What it would do | What we do |
|---|---|---|
| **Stage repeatability, backlash** | frames a few µm off | every frame is approached from the same side and taken only when still; its position is then **measured from the picture**: each overlapping pair is registered (FFT phase correlation, then normalised cross-correlation to a tenth of a pixel), and all frames are placed at once by least squares, so no error builds up along a row |
| **Lens distortion** | straight lines bent, up to several px at the frame edges | k1, k2, k3 and decentering p1, p2 measured once per objective; every frame is made straight before stitching |
| **Scale error, focus** | a map a few hundred ppm too large or small; a frame further out of focus is larger | the drawing's cross pitch (200 or 90 µm, exact by lithography) is the ruler: the crosses pin the solve (anchors) and the remaining scale is measured and corrected (*Correct µm/px*); *Scale vs focus* brings every frame to one scale |
| **Brightness** | seams visible as steps | flat field per objective; each frame's gain evened out against its neighbours (a plane per colour, least squares); seams feathered over 40 px |
| **Seams through objects** | a flake or a cross cut in two, its parts from two frames | objects are found first; each is taken whole from the one frame that holds it nearest its centre, and seams run only through the quiet background |
| **Map against the drawing** | a lattice a little turned, off far from the signed crosses, or mirrored | every cross is found on the map and the lattice is fitted through all of them; the lattice's hand is checked against the drawing's numbers; each exported square is warped between its **own four real crosses**, so each cross lands exactly on its place in the drawing |
| **Unlucky frame grid** | a seam right through an important object | quality scans in rounds with different grid shifts, overlap and order; the best round by all metrics is kept, and every round is saved to `rounds.csv` for tuning |

The result on a real chip (Optical 30 × 30, 200 µm, 56 squares; each cross's place on the photos measured against the drawing): **mean offset (−0.01, +0.08) µm, 0.43 µm rms, 0.8 µm at most**, about one pixel. The largest error is about what pure random noise gives for 100 crosses, so there is no outlier and no systematic shift left.

## The drawing for AutoCAD

![The export: photos over the lithography drawing, and one cross close up](docs/img/export.png)

`Cut and export DXF` writes `export/<sample>_<time>/drawing.dxf` (AutoCAD 2010, µm, the drawing's own coordinates), `squares/<selection>/X_Y.png` next to it, and the same folder as a `.zip`.

| Layer | What |
|---|---|
| `LITHO_*` | the original lithography drawing round the exported area (bottom) |
| `01_<selection>`, `02_<selection>`, … | the photos, one picture per square, 70 % transparent; numbered in the order of the list (01 = top of the list, drawn on top) |
| `01_<selection>_OUTLINE`, … | each selection's outline |
| `LATTICE`, `LATTICE_NUMBERS` | the lines through the crosses, the number of each square (its top left cross) |

* Every picture is its own IMAGE: select it and `MOVE` it if you want to adjust it by hand; `DRAWORDER` changes what lies on top.
* Each picture reaches 20 µm past its crosses (*Export overlap*), so every cross is whole in all four pictures round it, and neighbouring pictures (and overlapping selections) show the same place: you see at once whether they agree.
* Only the drawing's squares are exported: crosses 1…30 (or 1…56), no square before the first or past the last cross.
* To open it, unpack the whole folder and open `drawing.dxf` from there (the pictures are found next to it). Free viewers that show the pictures: **Autodesk DWG TrueView** (with the layer transparency), **ODA Viewer**, QCAD, LibreCAD.

## Summary: how well a stitch went

![Summary](docs/img/summary.png)

Every stitch writes its numbers into `summary.json` next to its map; **Summary** shows them, newest first, against their targets and against the usual range of earlier stitches (mean ± 3σ). *Export CSV* puts all of them into one table.

| Number | Good | What it says |
|---|---|---|
| Crosses around the lattice, rms / max | ≤ 0.2 / 0.5 µm | how far the crosses on the map are from the lattice: the accuracy that matters for lithography |
| Scale against the drawing | ≤ 50 ppm | the map's µm against the drawing's pitch; *Correct µm/px* fixes it |
| Crosses after pinning, rms | ≤ 0.3 px | how well the solve holds the crosses on their places |
| Pairs after the solve, rms / max | ≤ 0.2 / 0.5 px | how well all overlaps agree after placing every frame |
| Overlap likeness (NCC) | ≥ 0.5 | enough texture to register frames |
| Objects cut by seams | 0 | flakes and crosses taken whole |
| Brightness step over overlaps, background unevenness | ≤ 1 % | flat field and gain |
| Frames to take again, stage landing | 0, watched | frames without a reliable overlap; how far the stage missed |
| Focus spread, surface tilt and curvature | watched | the sample's surface from every frame's best z |

## How the server works

**A snap** gives a still, fresh frame and says where the stage was:

![snap](docs/img/snap.png)

**Frames** go from one camera to many clients without slowing each other down:

![frames](docs/img/frames.png)

**Frame packing.** PC 1 packs full frames so that a slow link carries more. The client chooses with `Microscope(codec=...)`:

| codec | how | size of a 2592 × 1944 frame* | error | fps on 100 Mbit | fps on 1 GbE |
|---|---|---|---|---|---|
| `raw` | as the sensor gives it | 5.0 MB | none | 2 | 23 |
| `lossless` | same-colour neighbour difference + zstd | 2.8 MB | none | 4 | 40 |
| `jpeg` 92 | each Bayer colour plane as JPEG | 1.0 MB | ≈ 2.5 DN rms | 11 | camera limit |
| `jpeg` 85 | the same, quality 85 | 0.55 MB | ≈ 3 DN rms | 20 | camera limit |
| **`auto`** (default) | snaps and re-fetches **lossless**; live frames lossless, one step down (JPEG 92 → 85 → 75) when the link drops frames, back up when the better step fits | | snaps exact | 10–20 | 40 |

\* a real microscope frame with about 2 DN of sensor noise; the noise decides how small frames get. On PC 1 the packing takes about 5–20 ms per frame (lossless / JPEG planes in parallel); `mc-server codec-bench` measures it on your PC. `Frame.codec` says how a frame came, `Frame.exact` whether its pixels are the sensor's; `Frame.raw()` unpacks.

**One queue, in order.** Everything that changes the instrument goes into one queue on PC 1 and runs one command at a time, in the order it came, each with a number `#n`. A script is plain Python, one command per line, and each line waits for its result. Inside `with m.block():` nothing from another client (an assistant such as MStitch) gets between your commands. `stop` does not wait: the stage stops at once, a block ends and what waits behind it is dropped (E116). Reads (status, camera state, history) are not queued.

![queue](docs/img/queue.png)

```python
frames = []
for y in range(0, 900, 300):
    for x in range(0, 900, 300):
        with m.block():                 # nothing from anyone else between these lines
            m.goto(x=x, y=y)
            m.sleep(0.05)               # let it settle
            frames.append(m.snap())

for e in m.history(limit=20):           # what was done, by whom, in which order (the server keeps 2000)
    print(describe(e))                  # 14:02:11  #41 PC-2: snap  frame 512 at (300.0, 0.0, 0.0)  (83 ms)
m.queued()                              # what still waits
```

**Assistant and messages (for MStitch).** A program next to the operator's script, such as the stitcher, joins as an `Assistant`: it has the operator's rights and puts its commands into the same queue, while that operator holds control. On the operator's PC it joins without a key; on another PC it needs the operator's `m.lease_key`. Clients can also send each other messages through the server and wait for an answer:

```python
# MStitch (on PC 2)                                   # the operator's script
a = Assistant(name="MStitch")                         @m.on_message
f = a.snap(x=120)                  # act itself       def handle(msg):
ans = a.request("operator",                               if msg["data"]["want"] == "reshoot":
                {"want": "reshoot", "x": 120})                f = m.snap(x=msg["data"]["x"])
new = a.fetch(ans["seq"])          # the new frame            m.reply(msg, {"seq": f.seq})
```

**Events**: every viewer sees what the operator does, live:

![events](docs/img/events.png)

```python
from mcontrol import Viewer
Viewer().watch()          # prints every operator action, like the server log
```

## Python API

| Object | What |
|---|---|
| `Microscope(codec="auto")` | full frames: `auto`, `lossless`, `jpeg` (with `quality=`), `raw`; see Frame packing |
| `Microscope()` / `Microscope("192.168.1.50")` | operator. Without an address: `MCONTROL_HOST`, then the last server used, then LAN discovery |
| `Viewer(fps=25)` | read-only: previews (`live()`, `latest()`), events, `fetch()` = one full frame per second |
| `Microscope(token="...")` | only when the server asks for a token (or `MCONTROL_TOKEN`); remembered per server |
| `m.stage` | `position`, `goto(x,y,z)`, `move(dx,dy,dz)`, `stop()`, `zero()`, `confirm()`, `motors(on)` |
| `m.camera` | `exposure_ms`, `gain`, `auto_exposure(on)`, `white_balance()`, `state` |
| `m.light.level` | 0..5 |
| `m.laser.mw`, `m.laser.off()` | blocked when the server runs with `--no-laser` |
| `m.cooler` | `on(bool)`, `temperature` |
| `m.snap(...)` | `x/y/z` absolute or `dx/dy/dz` relative, `settle_ms`; returns a `Frame` |
| `m.spectrum(laser_mw, integration_ms=1000, average=1, dark=True)` | Raman spectrum here: `counts`, `dark`, `shift` (1/cm per pixel), `calibration`, `pos_um` |
| `m.live(seconds=, count=, fps=)` | live frames while you loop: `for f in m.live(seconds=5): ...` |
| `m.latest()`, `m.fetch(seq)` | the newest frame; a re-fetch from the server ring |
| `m.goto(x, y, z)`, `m.move(dx, dy, dz)`, `m.sleep(s)`, `m.snap()` | the everyday commands, one per line, each in its turn |
| `with m.block():` | the commands inside run with nothing from other clients between them |
| `m.history(limit, since)`, `m.queued()` | the server's record of commands and messages; what still waits |
| `Assistant(name=, lease_key=)` | a helper with the operator's rights, through the same queue (MStitch) |
| `send(to, data)`, `on_message(fn)`, `request(to, data)`, `reply(msg, data)` | messages between clients: `"operator"`, `"all"` or a name |
| `m.on_event(fn)`, `m.watch()` | events: every operator command (started / done / failed, with result), clients, telemetry (1 Hz), errors; `watch()` prints them as lines |
| `Frame` | `raw()`, `rgb(full=False)`, `save()`, `meta`, `xyz_um`, `moving`, `settled_ms`, `t_local_ns`, `age_ms`, `codec`, `exact` |

## Network and security

The emphasis is the local network; reaching the microscope from outside is possible, with care.

| Option on PC 1 | What |
|---|---|
| `--bind 192.168.1.10` | listen only on this address (a dedicated network card, or a VPN address). Default: all |
| `--control-port`, `--data-port` | 5160 and 5161 by default. If a port is busy, the server takes the next free one of the 9 after it and says so; discovery tells clients the real ports |
| `--discovery-port`, `--no-discovery` | UDP 5159 by default. Without discovery clients give the address: `Microscope("192.168.1.10:5160")` |
| `--allow LIST` | who may connect: `local` (default: loopback, 10/8, 172.16/12, 192.168/16, 169.254/16, 100.64/10, IPv6 local), `any`, addresses, ranges `203.0.113.0/24` |
| `--operators LIST` | who may take control (default: same as `--allow`); everybody else can only watch |
| `--max-viewers N`, `--viewer-fps F` | viewers at the same time (default 5) and their preview rate (default 25, at most 30) |
| `--token TEXT` | shared secret (or env `MC_TOKEN`). Required when `--allow` goes beyond local networks: the server refuses to start otherwise (E121) |

Options can live in `mc-server.conf` next to the exe, one per line, so nobody types them twice:
```
bind = 192.168.1.10
operators = 192.168.1.20
no-laser = true
```

**From outside the lab.** The safest way: a VPN (WireGuard, Tailscale, ZeroTier). The server stays "local only", the remote PC gets a VPN address (Tailscale's 100.64/10 already counts as local), nothing is opened to the Internet. Forwarding ports on the router with `--allow any --token ...` also works, but the traffic is not encrypted: the token and the frames cross the Internet in clear text, so prefer the VPN.

![Who may do what](docs/img/access.png)

**What protects the instrument**
* Only addresses in `--allow` get an answer; only addresses in `--operators` may control; a token if set; one operator at a time.
* The controller only receives the known Optosky commands (E305 for anything else), stage moves stay inside the soft limits, the laser can be blocked on the server (`--no-laser`) or locked in the operator program, and never goes above the controller's maximum.
* Operator silent for 3 s: stage stops, laser off. Server hung: the guard process does the same over COM.
* Session ids are random, commands are limited to 64 kB, viewers are limited in number (`--max-viewers`, 5) and in full-frame requests.

![When something breaks](docs/img/safety.png)

## Errors

Each error is an `McError` with a `code`; the server log shows the same codes. Generated by `mc-server errors`:

| Code | Where | Message | What to do |
|---|---|---|---|
| E100 | net | Unknown command | Check the command name; client and server versions should match |
| E101 | net | Bad request | A value is missing or out of range: see the detail after the message |
| E102 | net | Read-only: viewers cannot control the microscope | Connect as operator |
| E103 | net | Another operator holds the microscope | Wait until it disconnects or releases control |
| E104 | net | Say hello first | Client bug: the first message must be hello |
| E105 | net | Operator silent too long: stage stopped, laser off | Check the network; the client reconnects by itself |
| E106 | net | Unknown session for the data connection | Open the control connection first; the client does this by itself |
| E107 | net | Frame no longer in the ring | Ask sooner, or start the server with a larger --ring |
| E108 | net | Too many requests | Viewers may fetch one full frame per second |
| E109 | client | No reply from the server in time | Check that the server runs and the network is up |
| E110 | client | Connection to the server lost | The client reconnects by itself; check the state before repeating a relative move |
| E111 | net | Address not allowed | Add the client's address or network to --allow on the server |
| E112 | net | Wrong or missing token | Give the server's token: Microscope(token=...) or MCONTROL_TOKEN |
| E113 | net | Control not allowed from this address | Connect as viewer, or add the address to --operators on the server |
| E114 | net | Too many viewers | Close a viewer, or start the server with a larger --max-viewers |
| E115 | net | Cannot join: no operator, or a wrong lease key | Start the operator first; give its lease_key, or run the assistant on the operator's PC |
| E116 | net | Cancelled by stop | Send the command again if it is still wanted |
| E117 | net | Queue full | Wait for the queued commands to finish |
| E120 | net | Cannot listen on this address or port | Another program uses the port, or the --bind address is not on this PC |
| E121 | net | Open beyond the local network without a token | Give --token, or keep --allow to local networks |
| E201 | stage | Outside the soft limits | Stay inside the stage range (mc-server --help shows the limits) |
| E202 | stage | Limit switch reached | Move back the other way; check the zero |
| E203 | stage | Move stopped | Someone sent stop, or the operator was lost; move again |
| E205 | stage | Z move too large for one command | Split the Z move into smaller steps |
| E300 | controller | Controller not connected | Plug in the USB cable, or give --port COMx |
| E301 | controller | No answer from the controller | Close the Optosky software, replug the USB, power-cycle the controller |
| E302 | controller | Bad reply from the controller | Usually noise on the line: repeat; replug if it stays |
| E303 | controller | Checksum error | Usually noise on the line: repeat; replug if it stays |
| E304 | controller | Reply to another command | Repeat; another program may be using the port |
| E305 | controller | Command not allowed | Only the known Optosky commands are sent to the controller |
| E306 | controller | Controller reports a failure | Check the motors and the cable; power-cycle the controller |
| E307 | controller | Serial port error | Replug the USB; check the port in Device Manager |
| E308 | controller | Laser blocked on the server (started with --no-laser) | Start mc-server without --no-laser |
| E309 | controller | Laser power above the maximum | Ask for no more than the maximum the controller reports |
| E310 | controller | Spectrum settings out of range | Integration 1..60000 ms, average 1..100 |
| E311 | controller | The spectrometer gave no data | Repeat; check the controller USB; close the Optosky software |
| E500 | camera | Camera not available | Wait a few seconds after start; see the CAM lines in the server log |
| E501 | camera | No camera found | Plug the camera into USB 3; check it in MindVision's demo program |
| E502 | camera | MindVision camera SDK not found: install it from mindvision.com.cn (Downloads -> SDK) | Install the MindVision SDK, or give --sdk DIR |
| E503 | camera | Camera SDK error | Replug the camera; restart the server |
| E504 | camera | Camera used by another program (close the Optosky software) | Close the Optosky software and MindVision's demo |
| E505 | camera | No frame from the camera | Check the cable and the exposure; the worker restarts by itself |
| E506 | camera | Camera worker stopped | It restarts by itself; if it repeats, replug the camera |
| E600 | guard | Server not answering: guard stopped the stage and switched the laser off | Start mc-server again; look at the log for why it hung |

## Protocol (for other languages)
* **Control** on TCP 5160: messages `[u32 LE length][u8 kind=1][JSON]`. First `{"cmd":"hello","role":"operator"|"viewer","name":...,"token":...}`, then `{"cmd":..., "id":n, ...}` → `{"id":n,"ok":true,...}` or `{"ok":false,"error":{"code","msg"}}`. Events come as `{"event":...}`.
* **Data** on TCP 5161: `{"session":..., "want":"raw"|"preview", "codec":"auto"|"lossless"|"jpeg"|"raw", "quality":92}`, then frames `[len][kind=2][u32 header length][header JSON][payload]`. The header's `codec` says how the payload is packed: `lossless` = zstd of the difference to the same-colour pixel two to the left (first two columns: two rows up), wrapping; `jpeg` = 4 × `[u32 length][JPEG]` for the Bayer planes (x, y) = (0,0), (1,0), (0,1), (1,1).
* **Discovery**: UDP broadcast `MCONTROL?` to port 5159; the answer has the name, the real ports and whether a token is needed.
* **Events**: `command` (`state`: queued / started / done / failed, `n`, `step`, `by`, `cmd`, `args`, `result`, `ms`), `message`, `client`, `operator`, `safe`, `error`, `telemetry`.
* **Queue**: replies to queued commands carry `n`. `begin` … `end` = a block (only this client's commands run in between); `sleep` = `{"cmd":"sleep","ms":50}`; `history` = `{"since":n,"limit":100}` → `{"history":[...],"queued":[...]}`; `send` = `{"to":"operator","data":{...},"reply_to":n}`. Role `assistant` joins with `"join": lease_key` (or from the operator's own address).
* **Clock**: `ping {t1}` → `{t1,t2,t3}`. The offset comes from the sample with the smallest round trip among the last 32.

## Build and test
```
cargo build --release                 # target/release/mc-server(.exe), mc-operator (the program), mc-cli, mc-viewer
uv run pytest                         # integration tests on the simulator
python docs/diagrams/render.py        # the pictures in this README (node + Chrome)
```
Windows binaries are built by GitHub Actions on every push; a new version in Cargo.toml on main becomes a release with them (see CHANGELOG.md).

## Contact

Questions, ideas and bugs: **zergomora.kz@gmail.com** (a screenshot, the version from the title bar and, for a stitch, its `summary.json` help a lot).
