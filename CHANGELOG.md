# Changelog

## 0.15.9
- Settings, **Stitch limits**: pair residuals (chi2), passes agree and passes at most are gone -- MStitch 2.2 stitches in one pass and measures the pairs' sigma from their residuals. Values an older project kept for them are no longer passed.

## 0.15.8
- The stitch's time ends when MStitch opens its Summary window (2.1.11+): the bar then says "waiting for you: confirm or decline", and the operator's time there no longer counts into the next estimate.

## 0.15.7
- mc-server: the camera is waited for one exposure and a half (at least 200 ms): with a long exposure the log no longer fills with "E503 CameraGetImageBuffer: SDK code -12" (a timeout) on every frame, and the camera is reopened only after 3 s plus three exposures without a frame.

## 0.15.6
- Settings: **Stitch limits** -- held-out crosses, pair residuals (chi2), pair and cross outliers, passes agree, stage scale off, scale vs calibration, passes at most; changed ones are kept in the project, shown yellow, each back to its default with one click, and passed to MStitch (2.1.7+).

## 0.15.5
- Stitching shows the time left ("~m:ss left"), from the stitches before (seconds per frame, kept between sessions on this PC); a scan's bar adds the stitch to come ("+ stitch ~m:ss").
- Reading a stitched map from disk has its own bar: tiles read of all, with the time left.

## 0.15.4
- The live picture and the preview of a scan are corrected by MStitch's flat (and dark level) of the objective in this room light, when the project has no flat of its own: no more dark frame corners on the preview. A flat calibrated anew is taken within 2 s.

## 0.15.3
- Focus curve: the mean of at least 4 frames at every height (Settings: Frames averaged, if more); one frame's noise hid the peak. MStitch 2.1.4 averages its focus curves too; focus points far from the region are left out and points not surrounding it no longer refuse the scan (MStitch 2.1.3).

## 0.15.2
- One **Autofocus** button (green when on): its menu switches the autofocus on or off, or takes a **Focus curve** here.

## 0.15.1
- MStitch is installed from its repository (MStitch 2, the version on its main branch) and kept up to date with it; its old 0.x releases (another command line: "invalid choice: 'status'") are never taken, and such an old MStitch already installed is replaced at the next start.

## 0.15.0
- **One Scan, through MStitch 2** (calibrated, cross-anchored stitching: filtered phase correlation, ECC, one global least squares with the lattice's crosses). MStitchX, Draft scan and the editor are gone. Before a scan the substrate's lattice is chosen (E-beam 56 x 56, 90 um, or Optical 30 x 30, 200 um) and MStitch's gate checks every calibration of the objective; retakes are whole new passes, a little shifted. On a real 10x map the crosses held out of the solve land 0.08 um rms from the drawing.
- **Room light** asked at every opening of a project (Dark, White light, Yellow light): dark frames, flat and exposure are kept and checked per light.
- **Calibration** window: every MStitch calibration of the objective on the microscope, each or All in order, its questions answered in the window; kept on this PC for every project.
- **Autofocus on hifrac** (the part of the spectrum above a cut; brightness cancels), sobel and laplace to compare; the cut per objective in Settings; the **Autofocus** button turns it on and off. **Focus** takes a curve +-50 um in the z motor's own steps, goes to its peak and draws the curve (the focus calibration draws it too). Focus points of an objective give the scan's focus plane.
- Settings: **Smooth seams** and **Crop to a rectangle** for the stitched map (brightness only, geometry untouched).
- The top bar in groups: tools | Objective, Light, Focus, Autofocus, Snap, Calibration, Go to | Export, More | New project, Open project | Notes, Settings. **New project** makes the project's folder where you say.
- The live camera only in Explore; a cross's numbers written once (the square's top left); the lattice's rows line up; Scan a wide button.
- mcontrol.manual: a small window to steer the stage by keys (arrows: x, y; < >: z) with a crosshair that is not saved.

## 0.14.2
- The exposure spam is gone: the exposure slider re-rounding the camera's own value (49.987 -> 49.99) counted as a change on every frame and was sent each time. Only the operator's own touch is an edit now, and a value equal to the one last sent is not sent again.
- **Auto once** beside the exposure: MControl's own auto exposure, run once (before a scan, on a typical place): the brightest 0.5 % of the view brought to 80 % of the range, nothing saturated, in a few steps; then it stays put and is kept for the objective.
- examples/auto_exposure_once.py: the same from Python (mcontrol.Microscope), to write your own.

## 0.14.1
- The camera gives 12-bit Bayer, packed (2 pixels in 3 bytes over its link): mc-server picks that output type when it opens the camera (else 12-bit in 16-bit words), unpacks each frame to 16-bit words (either packed layout, found from the picture itself) and sends it as bayer_rg12, 12 bits; the lossless link compresses the 4 empty bits away. The client reads it as 12 bits (previews, drafts, MStitchX scale by 12, not 16). 10-, 12- and 16-bit types are now named by the bits that carry data.

## 0.14.0
- Quick scan is now **Draft scan** (Draft Stitch): an overview stitched by phase correlation only (MStitchX, on the card when there is one) as it is scanned, at its own overlap (Settings: Draft overlap, 25 %). Its frames are kept as grey 8-bit, one pixel per Bayer cell (8 times smaller than the sensor's 16-bit frames), its map in grey. Quality scans stay colour and neural.
- The **editor** (Edit on a selection with a MStitchX map): the map shown as its frames; drag a frame onto the drawing's crosses (the arrows: one frame pixel, Shift ten), Shift + drag moves all of them together. Save keeps each frame's own offset in pixels beside the map (edits.json) and has MStitchX draw the map again from the frames where they now are.
- The **drawing over the maps** (in the editor): Optical 30 x 30 or E-beam 56 x 56 from its DXF, fixed; placed with one of its crosses on the middle of the view, turned in 0.1 degree steps, mirrored, or from the signed crosses; crosses from afar, every outline and the numbers closer; "the middle of the view: by cross (X, Y)".
- Maps take less room: the per-pixel frame numbers beside each tile were 8 bytes a pixel (more than the picture), now compressed (MStitchX 0.4.0).

## 0.13.2
- The snake's step is back to normal: frames along a row at the same overlap as the rows (the frame's width times 1 - overlap, in whole motor steps), not one motor step apart. The overlap is 50 % on both axes, every mode (projects set to it); the "Snake step" setting is gone.
- No more exposure spam: the camera's exposure is sent only when it changes (not again on every reconnect; the server keeps it), and MStitchX asks for another exposure only after 10 frames in a row wrong the same way, at most twice a scan, never back and forth (MStitchX 0.3.7).

## 0.13.1
- No more "<selection> reshoot" selections: selections are made only by the operator. Those made before and never scanned are removed (with their place in the queue); scanned ones stay.
- Frames that did not come right are taken again by the scan itself, without leaving the snake: after the last row MStitchX says which frames it wants (placed by the stage alone, soft), and the stage goes the same path back (rows in reverse order, each run the way it was) stopping only at those. A place still wrong after that gets the overlap raised there: frames half a step to each side and half a row above and below, on the same way back. What stays wrong (bare substrate) is placed by the stage and said so. Restitching an old scan takes nothing again. MStitchX 0.3.6.
- The log: a line after every row of the scan (frames, s/frame), and MStitchX's summary every 25 frames and after each pass (frames held by pictures, on the stage alone, soft, replaced; pairs accepted by method and rejected; islands; how well the pairs agree; s/frame split into preparation and matching; frames behind). No line per flagged frame.
- Crosses found by "Fit to all crosses" in an older project are taken only if they lie on the lattice of the signed crosses (grown outwards from them): a wrongly numbered one is left out, not bending the lattice.

## 0.13.0
- Stitching on the fly: MStitchX is the stitcher by default (projects switched to it). During the snake every new frame is matched to its neighbours at once and the frames are solved in small portions as they come (every 5 frames, further apart on big maps), so after the scan only a short pass and the map are left. MStitchX 0.3.5.
- The graphics card and the processor kept busy together: two stitches run at once (one matches on the card while the other reads, prepares and keeps its books on the processor), each with its part of the card's memory; a third waits. Short of memory on the card, a stitch keeps fewer frames on it and goes on.
- The lattice is strictly rectangular (right angles, never rhombs): square at the drawing's pitch with a drawing, its own two pitches without one; the found crosses move it, never shear it.
- Semi-automatic crosses: sign 2 crosses on one selection; the selections overlapping it are placed by phase correlation and their crosses found by themselves. A selection that overlaps none needs 1 cross of its own.
- Bottom bar: only the last 2 progress bars, numbers only (what it is: on hover; "+N" opens the rest), and "Q n" for the queue. The Queue window shows the running jobs with their bars and details above the waiting ones. The log shows a live line per running job (frames, s/frame, pairs, islands, frames behind, flags, matcher and device) and more of each job's log.

## 0.12.4
- Frames are stitched by the neural network (MStitchX); different stitched maps are put together by phase correlation over their overlaps, as before (a MStitchX map is no longer held where its own crosses say).
- Crosses are semi-automatic: nothing happens until the operator signs 2 crosses. From them the lattice (square, the drawing's pitch) is fixed, and the system looks for the other crosses itself. Found crosses can move the lattice but not stretch, shear or turn it; a lattice that drifted from the signed one (an old project too) goes back to the signed one. MStitchX 0.3.4 uses crosses only on that lattice.
- MStitchX progress shows numbers only: "230/1000  12:40", then the time spent.

## 0.12.3
- MStitchX 0.3.3 at the start. 0.3.2 failed every frame on the graphics card ("TypeError: can't convert cuda:0 device type tensor to numpy"): it matched nothing, and each map then fell back to MStitch after the wait. Fixed.
- MStitchX's progress: "MStitchX <selection>: 230/1000 frames, 12:40 left" (from its own pace), then solving, drawing the map, the pictures of the worst pairs.
- Stitching scans again with MStitchX: one at a time on the graphics card ("waiting for the graphics card" for the others): five at once shared its memory and its time, each slower than waiting its turn.

## 0.12.2
- MStitchX 0.3.2 at the start: the graphics card now also prepares every frame (Bayer to grey, flat field, exposure check, objects and cross candidates, defocus against the neighbours) and draws the map's tiles; the processor only reads the files, labels the object masks, refines the few cross candidates on small crops and keeps the books. The same results, from the same formulas.

## 0.12.1
- MStitchX 0.3.1 at the start: a cross counts only once two frames saw it at the same place (specks and crystal corners taken for crosses no longer bend the lattice), and a lattice the crosses do not fit is left out of the map and said so in the log.

## 0.12.0
- MStitchX 0.3 (installed by itself). Its map is in colour (each Bayer cell one pixel, as MStitch's), every object (cross, crystal, dirt) drawn whole from the one frame that sees it best, seams only through bare substrate, nothing blended or smoothed. The lithography crosses are its ruler: found in every frame, numbered on the sample's drawing (when its lattice is known), they hold the frames; one in five is kept out and measures the map in um, the scale against the drawing in ppm. It checks itself (pairs around every triangle must close; the network and the phase correlation must agree) and ends with a gate: the job's log says whether the map passes, and what does not yet. Frames over bare substrate it could not tie, objects no frame saw whole, wrong exposure: asked again by itself (a reshoot selection in the queue; the exposure changed).
- The camera on the map: with MStitchX chosen, the picture the camera shows when the stage stands still is placed on the MStitchX map under it (about once a second). The camera's rectangle and its picture are drawn there - the camera and the map always agree - green, with how far the stage was off; the stage's own rectangle stays faint beside it.
- Stitch again (an old scan) goes through MStitchX too when it is chosen: yesterday's frames get the new map without scanning again (MStitch if MStitchX gives none).
- MStitchX is told the sample's drawing (its crosses' lattice) at the start of a scan.
- In the map folder: explain/index.html - the pairs worth a look, with the network's matches as green lines.

## 0.11.1
- MStitchX brought to 0.2.2 at the start: faster on the graphics card; wrong matches over bare substrate and on repeated structures kept out; scans already made can be stitched with it (`python -m mstitchx run <scan folder> --out <folder>`). On the same simulated frames it is truer than MStitch 0.9.1 at the tails (95 % of frames within 0.06 - 0.28 um against 0.07 - 0.44 um; the worst 0.09 - 0.29 um against 0.85 - 1.10 um).

## 0.11.0
- MStitchX 0.2: the stitching is neural and runs on the graphics card. XFeat once per frame, LighterGlue on all of a frame's partners in one batch, the sub-pixel measurement (phase correlation, Gauss-Newton on the whole overlap, its four quarters) batched on the card too; keypoints followed through time join the solve; as many partners per frame as fit before the next frame comes (the stream is under 10 frames/s and not steady). The matcher in Settings: Neural (GPU) - the default now -, Phase correlation (GPU), Phase correlation (CPU).
- Installed by itself into MControl's own Python copy: MStitchX updated to 0.2, torch built for CUDA when there is an NVIDIA card (about 2.5 GB, once), kornia, XFeat's weights. A Python of your own (Settings -> MStitch command) is left alone: put torch with CUDA there yourself (pip install torch --index-url https://download.pytorch.org/whl/cu126).
- Every frame tells MStitchX the side each axis was approached from: the stage's backlash is measured per axis. The stage's facts go with the session (no encoder, ~150 ms from a command to the move, backlash up to a few um).
- Over bare substrate, where even the right match correlates weakly, a pair is taken when it stands far above chance and its parts agree: such frames no longer hang on the stage alone.

## 0.10.0
- A second stitcher to choose in Settings: MStitchX (github.com/andryushonny/MStitchX), the live one. With it a scan is a snake on the motor's own steps (one step, 5.6 um, between frames along a row by default; rows alternately X+ and X-, each approached from its own side), and MStitchX gets every frame as soon as it is saved: it matches it with its neighbours along the row, across rows and on earlier passes (phase correlation, or XFeat + LighterGlue), places all frames together in one robust graph (the stage as a weak prior, its backlash on X- rows measured), and writes the map. Installed by itself beside MStitch (the phase correlation needs no torch).
- MControl and MStitchX talk both ways (JSON lines): MStitchX asks to shoot a region again (a frame it could place by the stage alone), to change exposure or light, to pause or resume; MControl does it and answers. A region asked for again becomes a selection of its own ("<name> reshoot") in the queue: Play starts it.
- If MStitchX is not there or gives no map, MStitch stitches the scan as before.

## 0.9.0
Stitching for lithography: every frame placed in the drawing's own coordinates by the crosses MStitch finds on the frames, no hand in it.
- Needs MStitch 0.9.0 (installed by itself on the next start).
- Every stitch of a sample with a built-in drawing gets reference/drawing.json: the drawing's outlines over the selection, its lattice, and where the sample lies on the stage (from the sample's lattice, through the selection's fix). MStitch finds the crosses on the raw frames, names each by the lattice, and solves every frame, the camera and the stage at once in the drawing's coordinates; it holds the crosses out one fifth at a time to tell how true the map is.
- Such a map is placed exactly where the drawing has it (its pixels -> drawing -> lattice -> stage) and held there like a map moved by hand; its crosses still count for the lattice.
- On its card: "drawing: N crosses, held out <median> um, worst <worst>", red when the worst is above Settings: Accept (0.1 um by default). Without a lattice when it was stitched the numbers are provisional (the distances are the drawing's).
- Scanning for accuracy (set once in every project, changeable in Settings): overlap half the field, the stage let settle 150 ms, 4 frames averaged at every place (Frames averaged).

## 0.8.0
- Needs MStitch 0.8.0 (installed by itself on the next start).
- Every stitch gets the sample's lithography drawing over the selection (built-in drawings: E-beam 56 x 56, Optical 30 x 30): rendered beside the frames (reference/design.png, metal bright, at twice the camera's pixel) where the lattice puts it, and MStitch pins each frame that shows marks (crosses, numbers) where the drawing has them. Together with the coarser map (0.7.0): frames with marks go by the drawing, frames with objects by the coarser map, the rest by their overlaps.
- Summary: frames found in the coarser map and in the drawing.

## 0.7.0
- Needs MStitch 0.7.0 (installed by itself on the next start).
- A 100x (or any) scan is stitched against the map of the same place by a weaker objective: another shown, placed selection whose objective is at least twice as coarse and which covers a quarter of this one or more. Its part over the scan goes beside the frames (reference/map.png + map.json, in this scan's stage coordinates: its fix, then this selection's undone), and MStitch pins every frame it finds there. Why: on the export of 30 Nov the 20x maps fit the lattice to 0.14 um rms, the 100x map was bent 0.84 um rms (worst 1.6) and the same squares of 20x and 100x maps were 1.05 um apart: 100x frames over bare substrate sat where the stage put them. A coarse map holds crosses in every frame, so it is true; its specks, crystals and crosses are in the 100x frames too.
- tools/stitch_quality.py: how true an export is (crosses against the lattice per selection, the same squares of two selections against each other).

## 0.6.58
- Crosses steer the frames again while stitching (MStitch 0.6.10, installed by itself): over bare substrate a frame has nothing to match and was held only by the stage, some 0.5 - 1 um off at 100x, so distances between objects across a map, and between maps, were off by as much (the lattice fit said ~1 um rms). Now each frame with a cross is put where the lithography says; where overlaps hold objects, the overlaps still decide. The pins keep only the map's shape: the map is still placed as a whole by the alignment, so no seam is torn to reach a cross. Old maps: Stitch again (pencil) to get it.

## 0.6.57
- Export: a Name for the folder (or .zip) under export/. The same name again replaces the old export (its folder is cleared first, so no stale squares stay), so exports no longer pile up on the disk. Empty: a new name each time, sample and time, as before.
- Export: Layer opacity instead of transparency (100: solid; 10: nearly see-through). The drawing is the same, AutoCAD's layer transparency is 100 minus it.

## 0.6.56
- A finished scan or stitch no longer moves its selection to the top of the list: the order (and so what is drawn over what) is only the one you set by dragging.
- Needs MStitch 0.6.9 (installed by itself): no more "Unable to allocate" on big scans.

## 0.6.55
- Needs MStitch 0.6.8 (installed by itself on the next start): at 100x, over mostly bare substrate, MStitch let a pair of frames "match" anywhere within 30 um (dust on the optics, noise), and frames went tens of um off: the map repeated strips of the sample, and the card said "check the stitch: N of M frames apart from the rest". When MStitch is updated, every map with that warning (and every failed one) of the sample on screen is stitched again from its frames by itself.

## 0.6.54
- Export takes only what is on the map: shown selections, each with the map shown for it (picked under the pencil, else the newest). A hidden selection ticked for export went out too; hidden, it is left out of placing, so its picture lay beside the others and doubled them. In the Export window a hidden selection is greyed out ("hidden"), and every ticked one shows which of its scans goes out.
- Checked on test maps (4 overlapping selections, squares overlapping by 20 um, plain and lithography drawings): the pictures in the drawing agree with each other and between neighbouring squares to the pixel.

## 0.6.53
- Export: the drawing as DXF or DWG. DWG is made from the DXF by the free ODA File Converter (opendesign.com), if it is installed (found in Program Files\ODA, or MC_ODA), as AutoCAD 2018 DWG with the converter's audit; the pictures stay beside it as before. Without the converter DWG is greyed out and says where to get it; if the conversion fails, the DXF is kept and the export says why.

## 0.6.52
- Export: the pictures were there but hard to see in TrueView: every selection's layer was written 70 % transparent (the default since the export window came), the pictures at 30 % over a black background. Now 0 % by default (the old setting is not carried over); it can still be set in the Export window. The drawing also opens on its content: the header's extents and the opening view are set to what the drawing holds (the view was a 1000-unit square at 0, 0, which in microns showed little of it).
- Open folder (after an export) opens the export's folder with drawing.dxf selected: Explorer was given the path with forward slashes and opened Documents instead. More > Open project folder.

## 0.6.51
- One lattice for all maps, fitted to every cross on every shown map. The lattice's crosses are found by themselves on each map where the lattice puts them, first near the signed ones and then outwards, pass by pass; the lattice (origin and both steps, not assumed square) and the maps' places are then solved together with the overlaps. Two signed crosses in one column could not tell the step across: it was taken equal to the one along, and a few columns away the lattice was microns off the real crosses. Test: crosses 102.3 um apart across and 100 along, two signed in one column: the step comes out 102.301 um, 235 crosses on 30 maps lie on the lattice to 0.012 um rms (worst 0.05 um); 100 maps: 711 crosses, 0.022 um rms.
- Every cross used is marked on the map: green within 0.3 um of its lattice node, amber beyond (with the distance). The Lattice panel says how many crosses on how many maps, the rms and the worst.
- Quick scan / Quality scan only put the scan in the queue; Play starts it. The program starts paused, and pauses again when the queue is done.

## 0.6.50
- Maps sharp again: the small copy of a map (shown from afar) was kept until one of its pixels was 1.2 screen pixels, so at middle zoom the maps looked soft; the whole map now comes in before a pixel of the copy reaches a screen pixel. A map too large for the memory (above 1000 Mpx, MC_MAP_MPX) is no longer refused (it then stayed soft forever): it is read at half, a quarter... of its resolution, and the status line says so.
- The box in a card's corner is "shown": off, the map is hidden and left out of placing; the shown maps are placed together, onto each other (again at once when one is shown or hidden). What is exported is chosen in the Export window.
- Cards can be dragged by the grip left of the name: higher in the list is drawn over the others.

## 0.6.49
- Maps placed all together, by least squares: every overlap between two maps is measured on the pictures once (in the background; kept in align_overlaps.json in the project, so nothing is measured twice), and every map's shift is found at once so that the overlaps, the crosses (signed on any map) and the live picture agree best. The order of the maps no longer matters, and an error is spread over all of them instead of being passed down a chain. An overlap that disagrees with the rest (a wrong match) is left out. Maps moved by hand stay put; a map with crosses of its own keeps the turn they give.
- Test, 3 samples of 100 maps each put 0 to 4 um off: median error 0.014 to 0.024 um, worst 0.031 to 0.063 um (was 0.04 / 0.08 placed one by one); 300 overlaps agree to 0.02 to 0.03 um rms. First time about 100 s for 100 maps, a frame never longer than 6 ms; a new map later: seconds.
- The status bar shows the overlaps being measured; the Lattice panel how well all the maps agree.

## 0.6.48
Speed and memory (measured on a project of 3 samples with 100 selections each)
- Every map has a small copy (overview.png beside it, made once) that is shown from afar; the whole map is in memory only while it is looked at closely or Align works on it, two read at a time, the least recently used leaving above a budget (MC_MAP_MB, 2500 MB). 100 maps: about 0.8 GB instead of all of them whole.
- Cards out of sight are not built: 100 selections cost 0.3 ms a frame (were 4.4 ms). An idle frame with 100 maps: about 1 ms.
- The project file is written at most once a second (it was written on every frame of a dragged slider or a moved map).
- Export reads each map from the disk itself, one at a time.
- MC_PROFILE=1 prints where a frame's time goes.

Placing maps
- A step a frame, one map a step: nothing freezes, and a hundred unplaced maps are placed in turn.
- A new map is first laid onto what the camera sees now (the live picture, if the camera stands on it), then onto the placed maps it overlaps: up to three of them, their shifts averaged (one neighbour alone passed its error down the chain). Under a pixel by quarter-pixel shifts over the whole overlap. In the test (100 maps, each put 0 to 4 um off): every map placed, median error 0.04 um, worst 0.08 um at 0.22 um per pixel.
- Each stitch has its own crosses: a cross belongs to the map it was marked on. On a new stitch of the selection its crosses are looked for again and kept as that stitch's own; picking an older stitch brings its crosses back.
- Lattice panel: a check of the lattice against the base map (how many crosses are found where the lattice puts them, how far off, the scatter).

## 0.6.47
Stability
- Crashes found and closed: a map's coarse level could ask for a tile that does not exist (an empty texture closed the program while zooming); maps no longer shown (older stitches) stayed in memory until it ran out; a map that could not be read was read again every frame. A map too large for the memory is refused with a message. Any crash now leaves a note in MControl/crash.log in the home folder.
- Nothing is stitched again by itself any more (only scans whose stitching failed, when MStitch is updated). Switching samples no longer starts anything.

Placing maps (Align)
- Each map is placed once, by itself, and then left alone: the base map (where the lattice's crosses were marked) stays; a map with signed crosses of its own goes where they say (one cross: a shift; two or more: a shift and a turn); every other map is shifted onto the placed map it overlaps most, by the picture in the overlap; without an overlap, by lattice crosses found on it. Nothing is stretched.
- A cross belongs to the map it was marked on and goes with it. Crosses on several selections: those of the base carry the lattice, the others place their maps.
- Move is the last word: a map moved by hand stays where it was put (Align skips it, the others come onto it); its frame on the map moves with it. Under the pencil: Align again, As stitched.
- Crosses no longer pull frames while stitching: a map is stitched by its frames' overlaps alone.
- Export cuts every square exactly along the lattice (squares were bent each to the crosses found at its corners, which tore the picture when a number was taken for a cross).
- Crosses are found by a new detector made for faint ones beside bright numbers: two long thin lines of one shade through a point; numbers, specks and edges do not qualify. Sub-pixel from medians along the arms.
- Overlap matching ignores uneven light, needs a match that stands out (bare substrate matches nothing), and works between objectives.
- "N frames apart from the rest" only for frames really apart (bare-substrate frames sit where the stage had them, and are not reported).

Focus
- Finding focus is a sweep now, not a climb: frames from the top of a range down, the sharpest of all wins, the range doubling while the best is at its edge; then a fine sweep and the peak. The final frame is approached from above like every frame of the sweep (it was approached from below: z backlash put it off the peak).
- Sharpness counts faint edges (noise taken off block by block, not pixel by pixel).
- Settings, Detailed: range, coarse and fine step, how often, the sharpness gate (the frame kept must be nearly the sharpest seen at its place, else taken again), and pausing the scan when focus runs out of range.
- Focus points set for an objective: the autofocus is off for scans with it.

Interface
- Cards: the export box (off for a new selection) and the entity mark in the top right corner; two plain rows of buttons in the order of use; View (was Go), Show (fits the view to the selection), Move, notes, pencil (its maps, placement, Stitch again, order), bin.
- Top bar in the order of use: tools, Light, Focus, Snap, Go to, objective, Export; the rest under More. Fit removed; Clear preview is Clear.
- Export window: selections, picture quality (full / half / quarter), layer transparency, overlap, folder or zip (not both), journal.
- Crosses: click, type "X Y", Enter (the field has the keyboard already); no Sign button. Fit to all crosses removed.
- "Move the stage here" in the map's right-click menu works again. The view no longer jumps to the stage after an arrow key; Follow keeps the stage in view without recentring all the time.
- Go to window tidied. Quick scan of every selection removed. A selection can always be queued (the queue runs unless paused).

## 0.6.46
- Maps over each other: the overlap match looks much further (a quarter of the overlap, 30 to 150 um) — a map placed by the stage alone was often farther off than the 20 um looked at, and stayed doubled.
- Play / pause and the emergency stop the same size, above the scale bar (no longer over its number).

## 0.6.45
- Every map shown, whatever objective took it.
- "..." on a selection: its scans listed in the middle of the screen, pick the map shown and exported (or "Best, by itself").
- Up to 2000 frames for quick and quality alike.
- Settings: Short (the everyday ones) or Detailed (all); sliders beside the numbers.
- Maps over the same place lie on each other exactly: after the crosses, each map is shifted (only shifted, nothing stretched) onto the older map it overlaps most, by the picture in the overlap. Crosses can be marked on any selection: one lattice for the sample.
- No Align button: aligned by itself after a stitch, a Move, new crosses, a map picked, and always right before Export (which waits for running stitches). The Undo align button is gone too.
- Export: every layer at opacity 1 (the layer transparency stays AutoCAD's).
- Needs MStitch 0.6.7 (installed by itself): crosses pin frames gently, so seams are not torn to reach a cross and distances in a map are kept.

## 0.6.44
- Quick is one round of quality: the same overlap (one Overlap setting now) and the same stitching (MStitch quality); quality is several rounds.
- No more Stitch again: done by itself. Crosses marked or moved (3 s after the last change, nothing scanning): every map with crosses inside is stitched again pinned to them. MStitch updated: the scans whose stitching failed are stitched again.
- Align by itself: a new map, or one moved by hand (Move, then Enter), goes onto the lattice once nothing is stitching, so the maps lie on each other and on the live camera picture.

## 0.6.43
- The Focus pts tool is called Points.

## 0.6.42
- Play / pause, big, in the map's bottom right corner, with an emergency stop beside it; Stop gone from the top bar (Space still stops).
- Move (was Move map): drag the selection's map with the left button to lay it over the others; the arrows move it one pixel as seen (a screen pixel when zoomed out: a map pixel was too small to see), Shift ten.
- Mark entity: the classes in one centred column, all the same width; a cross beside the mark takes it off.
- Notes: plain text in a small window beside the map (no toolbar, no preview); its size and place kept from the last time. The window no longer grows out to the whole screen.
- Cards: a scan without a map says just "no map" (the reason on hover).

## 0.6.41
- Export: the drawing's classes now in the same order as the hand-fixed drawing that showed its pictures (the raster classes first, none from the template in between), so AutoCAD / TrueView show the pictures on opening.
- "MStitch failed" says where in MStitch it failed (the traceback's last place), not only the error.
- Needs MStitch 0.6.6 (installed by itself on the next start): with crosses marked, every stitch failed at the very end with "TypeError: unsupported format string passed to numpy.ndarray".

## 0.6.40
- The lattice belongs to the sample, not to a map: *Move map* moves only that map (the crosses and the lattice stay), and Align brings every map onto the lattice (no "base" map that stays).
- A scan without a map says why on the selection's card (the whole reason on hover); export names each selection it skips and why (no map yet and the reason, or still loading).
- The top bar shows only the project folder's name (the whole path on hover): a long path covered *Cut and export DXF*.

## 0.6.39
- *Go to* window (button or `G`): type x, y (and z, if ticked) and the stage goes there; *Here* fills in where it stands, Enter in a field goes.
- Settings scroll when they do not fit the screen; the top bar wraps to a second row on a narrow screen.
- Server: a serial port error (E307) under a command now opens the port again at once (it used to wait for a quiet moment), also under another COM name if the USB serial port came back renamed; motors are switched on again by the next move instead of right at reopening (switching them on is what upsets the port).

## 0.6.38
- Focus points (tool *Focus pts*, `P`): Enter marks the stage's x, y, z for the objective on (each objective and sample its own); a click removes one. Scans start every frame at the z of the 4 nearest points weighted by 1/distance (autofocus, if on, refines from there); a selection's *Go* goes to that z too; the z under the cursor shown on the map.
- Export: every picture next to `drawing.dxf` in one folder, `<selection>_X_Y.png`, referred to as `.\<selection>_X_Y.png` (as AutoCAD writes it), so a DWG saved there finds them.
- The map shows only the maps taken with the objective on now; each objective keeps its own preview (the explored area) when you switch.
- A selection with a new map moves to the top of the list: drawn over the older ones (and the top layer of the export).
- The Raman spectrometer, the Raman window and the laser button and settings are gone from the operator program (Stop still switches the laser off). The server's `spectrum` command is gone too.
- Server: the first move no longer fails with a serial error: if switching the motors on (before the first move, as the Optosky software) makes the USB port hiccup, the port is opened again and asked once more.

## 0.6.37
- *Mark entity* on every selection's card: Crystal, Cross, Dirt or Other (one class per selection), shown as a coloured chip on the card and next to the selection's name on the map; kept in project.json, into the lab journal. For labelling a dataset (MaskTerial or another network).
- Settings → *Entity classes*: add, rename (the marked selections follow), recolour or remove classes; how many selections carry each.

## 0.6.36
- The laser is allowed on the server by default (`--no-laser`, or `no-laser = true` in mc-server.conf, blocks it; an old `allow-laser = false` still blocks it).
- Operator program: Settings → Laser *Lock* (also *Laser locked* in the Raman window): no laser, no Raman, no Find spot from this program until unlocked, so a stray click or key burns no sample; locking switches the laser off. Kept for the next start.

## 0.6.35
- Raman spectra: *Raman* in the top bar (and a key in *Keys*) takes a spectrum where the laser spot is, with a frame of the place. The server drives the ATR8300 spectrometer as the Optosky software does (lamp off, dark, laser on, integration x average, read out, laser off, lamp back) and gives the Raman shift from the controller's own calibration, the same numbers as the Optosky program.
- Raman window: laser power, integration, average, dark; *Find spot* (the laser spot's place in the frame, shown as a red ring on the map); the sample's spectra listed and drawn (Si 520 marked), *Go there*, notes. Kept in the project as frame.png, spectrum.csv (the Optosky columns) and spectrum.json; magenta dots on the map; into the lab journal.
- Server: `spectrum` command (Python: `m.spectrum(...)`), `--laser-max` for when the controller does not report its laser limit (it answers FF), `--sim` simulates the spectrometer (a silicon line) and allows the laser.
- Stacked scanning removed (quality scans and the Stacked autofocus mode); the lab journal no longer draws a surface from the autofocus.

## 0.6.34
- Stacked quality scans (Settings, off by default): the whole area once at each of N heights a step apart (around the start z, from the lowest up), then each place's layers lined up and merged so everything is sharp, and the relief measured into relief.csv. Layers and step are set in Settings; a yellow warning says how much longer it takes. Autofocus is off for stacked scans (it stays for quick scans).
- Stacked is no longer an autofocus mode (Fast / Precise); a saved Stacked reads as Precise.
- Lab journal: the 3D surface and heat map are drawn only from Stacked scans' relief, not from the autofocus z.

## 0.6.33
- Queue: Pause stops the scan running between two frames (the stage stays) and holds the queue, Resume goes on from there; Stop; drag a row by its handle to reorder; icons drawn by the program (no icon font needed).
- The queue is kept in the project (project.json): after closing or a crash it is back at the next start, and a scan cut short is put back at the top, paused. The view and the arrows are kept per project too.
- Notes in Markdown on the project, the sample and every selection: an editor with a toolbar, a live preview and templates; the first line shows in the selection's card.
- Lab journal with every export (Settings → Lab journal, on by default): journal/journal.pdf and journal.md, in historical order: the sample, every scan with its map, the 3D surface from the autofocus, the quality numbers, the objects found (size, square of the drawing), the notes; the lattice, alignment and exports between them; charts of object sizes, a timeline and where the time went. Made by journal.py with MStitch's Python (matplotlib and reportlab are now installed with MStitch).
- activity.jsonl in the project: one line per action (selections, scans queued / started / done with their times, crosses signed, align, export, calibrations, pauses, notes) and the time spent in each tool: the journal's history and the statistics for making the work faster.
- mc-operator introduces itself to the server as user@PC.
- mc-server: a log file of every day next to the exe (logs/mc-server-YYYY-MM-DD.log; --log FILE elsewhere, --no-log-file none); who joined and left with their role, user@PC and address, how long they stayed and what they did (commands, frames, moves), who took and gave back control, who is online after each change.

## 0.6.32
- Autofocus, three ways (Settings, with Autofocus on): **Fast** (only clearly blurred frames, climbing in z), **Precise** (default: also every 4th frame and at any drop below 90 %: 5 frames half a depth of field apart from the top down, the peak from a Gaussian through the best three, approached from below), **Stacked** (Precise, and 3 frames per place merged cell by cell from the sharpest). Steps from the objective's depth of field (10x about 9.7 um, 50x about 1.1 um).
- Sharpness is now Tenengrad: the squared Sobel gradient of the full-resolution green plane above the sensor's noise (Immerkaer), over the most detailed quarter of the frame; it was the variance of the Laplacian at half resolution, which noise flattened. The default for "blurred below" is 80 % (was 50 %).
- MStitch installs itself: at start the program checks it; if missing it fetches uv, Python 3.12 and the latest MStitch release (a prebuilt wheel, no compiler) into %LOCALAPPDATA%\MControl\mstitch and uses it; that copy is updated when a new release is out. Settings → MStitch → Install / update. A Python of your own is left alone.

## 0.6.31
- No more *Make base* (and no "base" mark): *Move map* stays as it is.
- Selection cards all as wide as the panel, their buttons alike (one size, wrapped onto a second row when narrow), space between cards.
- More room everywhere: rows, buttons and windows spaced a little wider than egui's defaults.
- README: the pipeline drawn as a loop with a curved arrow; a new screenshot.

## 0.6.30
- The MControl logo: the icon of mc-operator.exe and its window; mc-server prints it in its banner.
- README rewritten: what MControl solves, Quick start, how to scan a sample step by step, the operator program, how the stitching reaches a micron, the drawing for AutoCAD, Summary; screenshots from MControl with a real chip; the diagrams' arrows straight (no small steps, into the right side of a box).
- Fixed: a selection whose edge lay exactly on a lattice line (to rounding) got a row or column of squares beyond it, numbered past it.

## 0.6.29
- DXF layers in the list's order: each selection's layers are named by its place in the list (01_<name>, 01_<name>_OUTLINE, 02_...), so AutoCAD's layer list shows them as the selections list does; the top of the list is drawn on top, as on the screen.
- Cross numbers only from 1 (and up to the drawing's last cross): no cell or number before cross 1 even without a drawing; signing a cross 0, negative or past the drawing refused.

## 0.6.28
- Fixed: AutoCAD / DWG TrueView showed the DXF without its pictures. The RASTERVARIABLES class was declared twice (once in the template, once more with the pictures); now each class once.

## 0.6.27
- Fixed: the exported pictures could be upside down against the drawing. Two signed crosses in a row cannot tell which way the drawing's Y runs, and on a stage mirrored against the sample the lattice took the wrong way: the crosses still fell on crosses (they are symmetric), but everything between them was mirrored (seen on a real export: 156 of 160 crosses with their numbers match the drawing only flipped). Now the map round the signed crosses is compared with the lithography drawing both ways (the numbers by each cross are not symmetric) and the lattice takes the way the map shows; the Lattice panel says what it found. Crosses signed so that they contradict the drawing: a red warning. Export again after updating (the stitched maps are fine).
- Export for AutoCAD: picture paths written as AutoCAD writes them (.\squares\...), so the drawing opens with its pictures wherever the folder is; the whole export folder is also packed into a .zip next to it (one file to send); *Open folder* button when done.

## 0.6.26
- One drawing for all ticked selections: each a layer of its own, 70 % transparent (Settings, *Export transparency, %*; AutoCAD's layer transparency, changeable there), so where selections overlap both show and their crosses can be compared. The drawing's extent is that of the ticked selections.
- The original lithography drawing (opt_7x7 or el_lit_mark, as chosen in the Lattice panel) at the bottom, on its own grey layers LITHO_*: every outline of the original DXF (blocks exploded, arcs and hatches as outlines) round the exported squares, in its own coordinates, the same as the pictures'. Kept in the program (litho/*.zst, made by litho/flatten.py).
- No more crosses of our own (DRAWING_CROSSES): only the drawing's.

## 0.6.25
- Export with overlap (Settings, *Export overlap, um*, default 20): each square's picture reaches that far past its four crosses on every side, so every cross is whole in each of the four pictures round it and neighbours overlap (the same map there, the same warp). In AutoCAD a picture can be checked against its neighbours and moved by hand. 0: edge to edge as before.

## 0.6.24
- With a drawing chosen (30x30 or 56x56 crosses) only its squares exist: the red lattice on the map, its numbers, the exported squares, the DXF's lattice, numbers and crosses stop at crosses 1 and n. No square past the last cross (31,30 with 30x30), none before the first.

## 0.6.23
- No dark lines where pictures meet:
  - a stitched map is grown by 2 px into the empty space around it (a map ends where its frames' pixel centres end, up to a pixel short, so two maps side by side missed each other by a fraction of a pixel);
  - the zoomed-out levels average only real pixels (black "no picture" was averaged into the edge pixels);
  - in the DXF each cell's picture reaches 2 px over its neighbours (the same map there, the same warp), so a CAD viewer no longer leaves a hairline where two cell edges meet on a fraction of a screen pixel.

## 0.6.22
- Quality scans in rounds (Settings, *Quality rounds*, default 3; quick: always 1). Each round is scanned and stitched anew, and they really differ: round 1 as usual; round 2 column by column, 5 % more overlap, the frames' grid shifted so the objects the earlier rounds found (MStitch's objects.csv, 0.6.4+) sit whole and near the middle of a frame; round 3 from the far corner back, 10 % more overlap, shifted elsewhere; further rounds go round these. A shift is never within a fifth of a pitch of one used before; the overlap comes back down if a round would go over the frame limit.
- When all rounds are done they are voted on by every Summary number with a target: each ranks the rounds, the ranks are averaged (crosses' and pairs' numbers count double), the lowest wins and becomes the selection's map. Summary shows round k/N and (chosen). Every round's settings (overlap, shift, order), its numbers and the vote are appended to rounds.csv in the project, for finding the best settings later.

## 0.6.21
- Crosses found right next to their numbers: for the drawing's crosses (arms 5 um each way, numbers about 10 um off) the search goes only 6.5 um around the expected place, so a number is not taken for the cross: in the stitch's pins (anchors.csv now carries the radius; MStitch 0.6.2+), Fit to all crosses, Summary and the export. Before, the 15 - 25 um window took the numbers in, and most crosses were found wrong and dropped (Summary: 1 cross pinned).
- Cross finder: with a small window the fine pass was narrower than about two arm widths, so the arm filled it and nothing was found; it is now several arm widths across (MStitch 0.6.3 the same).
- Fit to all crosses grows outwards: the crosses near the signed ones first, the lattice fitted through them, then farther, then all; the export likewise looks for a cross not found where the lattice says where its found neighbours say.
- Summary: stitches newest first (by when they were stitched); crosses given to pin and found in frames shown.

## 0.6.20
- Fix: the exported DXF was the empty template (layers, images, lines all missing) in the Windows builds. Git on Windows checks the template out with CR LF line ends, so its markers were never found. Now found either way and the drawing is written with plain LF; .gitattributes keeps the template as it is.

## 0.6.19
- Lattice panel, *Fit to all crosses*: every cross of the lattice looked for on the base map (where the lattice puts it, numbered by it) and the lattice fitted through all of them with the signed ones, least squares (specks taken for crosses dropped). Two signed crosses fix the lattice only near them: far away a small error in either grows (0.2 um over one pitch is 2 um ten pitches on). The message says how far the crosses were off the 2-cross lattice and what is left; much left means the map itself is not true (then Stitch again with the crosses pinned, Summary, Correct um/px). Kept while the signed crosses stay as they were; *Signed crosses only* to drop it.

## 0.6.18
- Seams hardly seen (MStitch 0.6.1, nothing to set): frames evened out against each other before blending (brightness and tilted light, per colour), then blended over 40 px in the background. Summary: the largest correction (%).

## 0.6.17
- Crosses pinned in the stitch (MStitch 0.6.0): every scan and *Stitch again* gives MStitch the lattice's crosses around the selection (anchors.csv), at their true places: with the sample's drawing, at the drawing's pitch (the marks' turn and centre kept). Each found in the frames is pinned in the global solve, so drift cannot pile up along the map.
- Summary: crosses pinned, what is left after pinning (px), the drift they took out, and the camera's scale against the drawing (ppm, from crosses two by two in a frame). *Correct um/px of <objective>* applies it to the objective; then scan or Stitch again.

## 0.6.16
- The lens, more of it: radial k3 (r^6) and decentering p1, p2 (Brown-Conrady) besides k1, k2. *Calibrate, Distortion* fits k1, k2 first, then all five, and keeps the five only if they lower what is left by more than 10 % (else they would fit the noise). Settings shows and edits them. On a synthetic lens with all five: what is left < 0.05 px, p1, p2 found to 3e-4.
- *Calibrate, Scale vs focus*: the scale measured from whole frames at z - dz, z, z + dz (dz in Settings, default 5 um): ppm per um of focus. Each scanned frame is then brought to the scale at the scan's start (resampled with the distortion, one pass), so frames taken at another focus do not stretch the map.

## 0.6.15
- The sample's lithography crosses, chosen once per sample (Lattice panel, *Crosses*): *Optical 30 x 30, 200 um* (opt_7x7_with_el_lit_1) or *E-beam 56 x 56, 90 um* (el_lit_mark); cross (X, Y) at its drawing coordinates. Changing it after crosses are signed asks twice. Numbers outside the drawing are shown in red; the pitch the stage sees against the drawing's (ppm).
- With a drawing the lattice is square (one pitch, right angle; 3+ crosses: least squares, mirrored or not).
- Export with a drawing: in the drawing's own coordinates (X right, Y up, cross (X, Y) at its place), with a DRAWING_CROSSES layer to check the overlay on the lithography drawing.
- Export: every square is cut between its four crosses as they really are on the map (each found near its lattice place; a corner not found follows the found ones), so in the drawing each cross lands exactly on its place, whatever is left of scale, skew or drift in the map.
- Summary: scale against the drawing's pitch when the sample has one.

## 0.6.14
- *Summary* (top bar): every stitch of the project and, for the one picked, its numbers against their targets and their history (mean +- 3 sigma of earlier stitches with the same objective and mode): green within the target, yellow within it but out of the usual range, red out of the target. Crosses around the lattice (rms, max), scale (ppm) and skew (mrad) against it, what Align left, the pairs after the solve, overlap likeness, frames to reshoot, objects whole / cut, the brightness step over overlaps, the background left after the flat field, the stage's landing, blurred frames, the z spread, the surface's tilt, curvature and roughness, the optics calibration left. Kept as summary.json next to each map; *Export CSV* writes metrics.csv. Needs MStitch 0.5.2 for its part.

## 0.6.13
- The base selection: the one the lattice's crosses were marked on (shown *base*; *Make base* to choose another). The lattice moves with its map (*Move map*: arrows 1 map px, Shift 10), and *Align* brings every other map onto the base map cross to cross: each lattice cross in both selections found on both maps, this map moved so its crosses lie on the base's (shift and turn; scale too only for another objective). Without a base map in common, onto the lattice as before, now also without scale. A map is no longer stretched to a lattice marked by hand.
- Crosses marked on a map that was moved (by hand or Align) are found where the map is drawn now (before: where it was stitched).
- *Stitch again* in a selection: the last scan's frames stitched once more (a newer MStitch: objects whole, transparent edges), nothing scanned.
- Settings, *Autofocus window*: z never leaves +- this around where the scan started (or where Focus was pressed); 0 = no limit. Default 50 um.
- The black strips at maps' edges come from MStitch < 0.5.1 (black where no frame reaches); 0.5.1 saves those transparent: update MStitch and *Stitch again*.

## 0.6.12
- Settings, *Autofocus while scanning*: on / off, shown plainly; off means every frame at the z the scan began at (before, z still followed the surface measured earlier). The focus button stays for focusing by hand.

## 0.6.11
- Flat field corrects better: the sensor's dark level is measured too (the light off for a moment, 2 frames at the same exposure, the light back as it was) and taken out before dividing, I' = (I - D) / F + D; without it the edges of darker parts of the sample stayed a little dark. 25 frames (5 x 5) instead of 9: less noise. Not used if the exposure changed while dark (automatic exposure) or it was not dark (room light).
- Settings, *Flat field strength* (0.5 - 2, 1 as measured): the gain raised to this power, for what is left.

## 0.6.10
- *Calibrate, Orientation* works on a plain substrate: the frames (here, a quarter field along x, along y) are compared whole (correlation, coarse to fine, the slow shading taken out first), so an edge, a corner or dust is enough; no texture needed. The scale (um/px) is measured as well, from any starting guess (on the simulator: 0.35 um/px turned and mirrored -> 0.2200, straight).
- From a corner uses the same, so the scale is right there too.

## 0.6.9
- From a corner: which edge runs left-right is answered by watching the stage: *Show me* moves it 1 mm along the red edge and back; the substrate went left-right, or away and back. (Telling it from the map alone is still there.)

## 0.6.8
- Controls, the arrows: *left with right* and *up with down* together with *swap* work as named: first the keys are exchanged (the right key does what the left one did), then swapped. Before, with *swap* on, *left with right* changed the up / down keys instead.

## 0.6.7
- *Controls, From a corner of the substrate*: put a corner on the crosshair and say which it is as you see the substrate (top / bottom, left / right). Three frames (here, a little along x, along y) give the camera's orientation against the stage (which of the 8 straight ways the frames agree with; the corner's edges are enough, no texture needed) and where the substrate is from the corner; its two edges are drawn red and blue on the map, you say which runs left-right for you. Then the screen is turned / mirrored to show the substrate as you see it, and the arrows are set the same way: they move the view (default) or the stage itself (a choice there).

## 0.6.6
- *Calibrate, Flat field* (also in Settings): the frame darker to its edges (vignetting, uneven light) measured for the objective on now: 9 frames around the current spot, half a field apart; per Bayer plane the median of the frames (the sample's features fall out), smoothed by a polynomial of degree 4, mean 1. Kept per objective (project folder `flat/`); *Flat field off*.
- With it, live pictures and scanned frames are divided by it on the raw sensor values (before the distortion is taken out); MStitch then gets an even flat field and does not estimate its own.

## 0.6.5
- mc-server's banner: Control / Data / Web show an address the PC really has now (one of *Addresses*), not a stale one of a network it has left.

## 0.6.4
- mc-server's banner lists every address of the PC with its adapter (*Addresses*); a self-assigned one (169.254.x.x, no DHCP on that network) is marked. Without a route out (no gateway) Control / Data / Web show one of these instead of 127.0.0.1.

## 0.6.3
- *Keys* window (top bar): every action and its key in one table — stage arrows, Z (two pairs, Shift x5), Stop, light, laser on / off, focus here, snap, follow, fit, the tools, cancel / done. *Change*, then press the key (with Shift / Ctrl if wanted); *None* takes the key away, *Default* gives back the original, *All back to the defaults*. A key used by two actions is red. Kept for next time; the button names show the current keys.

## 0.6.2
- Camera orientation without tilt: *Orientation* picks one of the 8 straight ways only (0/90/180/270 degrees, mirrored or not) and the scale; buttons *Rotate 90*, *Rotate 180*, *Mirror x*, *Mirror y*, *Straight* (takes a tilt away); the current orientation is shown.
- Controls, the arrows: *Exchange left with right*, *up with down*, *swap* (up moves right, down left, right up, left down) — only which way they move the stage, the picture stays; on top of taught arrows too.

## 0.6.1
- mc-server has a web page for anyone in the lab: `http://<PC 1>:8080` (shown in the banner; `--web-port N`, `--no-web`), inside the exe. The live picture (small MJPEG; each open page takes one viewer place), what the operator's program is doing (state, task, progress bar, time left and when it will be done, or when it finished), the operator's PC and address, project, sample, objective, queue, the stage, light and laser, and the last 10 commands. For computers, laptops and tablets. Read only.
- mc-operator tells the server what it is doing every 2 s (the `work` command).

## 0.6.0
- *Controls* window, to make the program comfortable for whoever sits at the microscope, however it stands:
  1. the picture on the screen: rotate left / right by 90 degrees, mirror left-right / up-down (the view only);
  2. the arrows, taught by watching the stage: it moves a little along X and comes back, you click where you saw it go, the same for Y; then each arrow moves the stage the way it points for you, whatever the screen shows; or each arrow set to +-X / +-Y by hand;
  3. the camera: its orientation found from 3 frames, or turned / mirrored by hand.
- The arrow checkboxes of 0.5.9 are replaced by this.

## 0.5.9
- Settings, *Arrow keys*: swap up/down and left/right, reverse left/right, reverse up/down (both: 180 degrees) — only which way the arrows move the stage; the map stays as it is.

## 0.5.8
- Export takes the ticked selections (with a stitched map) only; the tick shows a selection on the map and sends it to export.
- *Move map* on a selection: the arrows move its map by hand (1 map pixel, Shift 10), not the stage; Enter or Esc: done. To bring neighbouring selections together before Align.
- Align continues from where a map stands now (a shift by hand included) instead of from the stitched placement.
- Opacity per selection (slider on its card): on the map and in the exported squares (PNG alpha, shown by AutoCAD); saved in the project.

## 0.5.7
- Top bar, *Calibrate* menu: **Orientation** (3 frames: how the camera is turned or mirrored against the stage, and its scale; the distortion kept), **Distortion** (9 frames: k1, k2 with orientation and scale), **White balance** (the live picture made grey).

## 0.5.6
- Z also on the . and , keys (> and < on them); the step is set in Settings, Shift makes it five times larger.
- Settings: *swap x and y* beside the mirrors, so the map can be laid out as the stage stands in front of you (any of the 8 ways together with the mirrors); arrows and everything else follow.
- Camera turned or mirrored against the stage: *Calibrate optics: Measure here* first finds which of the 8 orientations (4 turns, mirrored or not) the frames agree with, then measures scale and distortion; Settings → *Camera orientation*: Turn 90°, Mirror x, Mirror y by hand, and *View like the camera* (the map turned so the live picture stands upright, frame horizontal).
- Dark frames on the preview map no longer get holes: a pure black pixel was taken for "no picture" (and showed the frames below through it); dark pixels are now dark.
- *Clear preview* button: forgets the small pictures of where the camera has been (stitched maps stay).

## 0.5.5
- Z by hand: PageUp / PageDown (step in Settings, 5 um by default); x, y, z of the stage in the status bar.
- *Focus* button: finds focus where the stage stands, as a scan does, and stays at the sharpest z (kept in surface.csv).

## 0.5.4
- Crosses get no numbers of their own: the operator signs each with its X, Y; the lattice and the numbers of all squares appear once 2 crosses are signed.
- The number in a square's top left corner is that corner cross's own number (it was the square's lower index); the same in the DXF and the square files. A lattice whose X runs up or down the screen is drawn as on the screen.
- Dragging the map pans it in every tool (Select and Lattice too), handy on a touchpad; a click still selects.
- MStitch runs without a console window on Windows.

## 0.5.3
- Objective changed on the microscope but not in the program: a notice in the corner of the map (the live picture changed while the stage stood still); when the picture matches another objective's scale, it names it and switches with one click.
- A new selection goes to the top of the list; the list is the drawing priority, top drawn over the rest (map and DXF).

## 0.5.2
- Light and laser: F2 light on/off, Shift+F3 laser on, F3 or Space off; buttons in the top bar, level and power in Settings; LASER ON in red in the status bar; Stop also switches the laser off.
- Keyboard shortcuts work after a click on the map (the map no longer keeps the keyboard).
- Stitch check: frames MStitch marks as fine are no longer reported; the warning is one short line (count and the worst three).
- Progress bars: plain green blocks; stitching shows the time so far against what it took per frame before.

## 0.5.1
- mc-operator, Settings: camera exposure, gain and auto exposure (shown as the camera has them; locked while scanning).
- Exposure and gain are remembered per objective and given to the camera again when that objective is put on or the program reconnects.

## 0.5.0
- `mc-operator.exe` is now the operator's program (Rust, GPU): map of the stage with the live picture and a preview map, selections snapped to the motor step, a scan queue grouped by objective (one stop per objective change) with MStitch stitching beside the next scan, status bar with progress and time left.
- Limits per selection, with the overlap: quick ≤ 1200 frames, quality ≤ 225.
- Lattice of crosses from 2–3 marked crosses (sub-pixel), numbers in the top left of each square, *Level grid* for a sample turned on the stage, *Align* of every map onto the lattice, cutting all selections along one lattice into squares, DXF for AutoCAD (layers in list order, µm).
- Optics per objective calibrated with the stage: scale, camera turn, lens distortion (frames corrected before stitching); white balance.
- Autofocus while scanning: sharpness of every frame; a blurred one is looked for at ±5, ±10, ±20, ±50, ±100 µm, then refined to 2.5 µm; x, y, z and sharpness of every frame kept (`focus.csv`, `surface.csv`), the next frame starts from the surface so far.
- Export takes every selection with a stitched map (no separate checkbox).
- The command line tool is `mc-cli.exe`.
- Simulator: the camera starts where the stage is; `--sim-k1` (lens distortion) and `--sim-tilt` (sample turned) for tests.
- Tests: a server is waited for until it is gone before the next one starts (stable on slow machines).

## 0.4.0
- Scripts read as plain Python: `m.goto()`, `m.move()`, `m.sleep()`, `m.snap()` straight on the microscope, one per line.
- `with m.block():` instead of chains: the commands inside run with nothing from other clients between them; each returns its result at once. A block ends with the `with`, on stop, when its client leaves, or after 30 s idle.

## 0.3.1
- Log: queued commands as `#n Snap ...`, with a capital after the number.

## 0.3.0
- One queue on PC 1 for everything that changes the instrument: commands run one at a time in the order they came, each numbered `#n`; `stop` acts at once, ends the running chain and drops what waits (E116); reads are not queued.
- Chains: `m.chain().goto(...).wait(ms).snap(...).run()` runs as one block, nothing between its steps.
- History: the server keeps the last 2000 commands and messages; `m.history()`, `m.queued()`; the log shows `#n`.
- Assistant role (for MStitch): the operator's rights through the same queue; joins from the operator's PC, or with `m.lease_key`.
- Messages between clients: `send`, `on_message`, `request` / `reply`.
- Python: event handlers run on their own thread, so a handler may send commands.

## 0.2.2
- The Python package lives in `mcontrol/` at the top of the repository and the walk-through is `example.ipynb` next to it, so `from mcontrol import Microscope` works in a notebook opened there, also without installing.

## 0.2.1
- PC 1 keeps its devices while the server runs: the controller is checked every 2 s when idle and reopened if it went away (light and motors given back, laser stays off); a camera that stops giving frames is opened again with the operator's exposure and gain; Windows does not go to sleep.

## 0.2.0
- Frame packing on PC 1: `lossless` (exact, ~2:1), `jpeg` (Bayer planes, ~5–10:1), `raw`; `auto` (default) keeps snaps exact and steps live frames down to JPEG when the link is slow: 10–20 fps on 100 Mbit.
- Network settings: `--bind`, port fallback, `--discovery-port` / `--no-discovery`, `mc-server.conf`.
- Access: `--allow` (local networks by default), `--operators`, `--token` (required beyond local networks), at most 5 viewers (`--max-viewers`).
- Viewers: previews at 25 fps (up to 30); every operator command is sent to all clients as an event (started / done / failed); `Viewer().watch()`.
- Python: `live(seconds=...)`, token remembered per server, `Frame.codec` / `Frame.exact`.
- Error table with what to do (`mc-server errors`); log with a level column; diagrams in the README.

## 0.1.0
- First version: `mc-server.exe` (controller, camera worker, guard), Python client, simulator.
