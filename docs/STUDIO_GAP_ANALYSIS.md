# BEYOND Studio — Phase 1 status and gap analysis (2026-11-30)

Route: `/studio` (`?layout=touch` or `?layout=desk`; auto-picks touch on coarse pointers / narrow screens, toggle in the status bar).
Old Performer Console stays at `/` untouched.

Notes on BEYOND control surfaces below are **not yet verified against the BEYOND manual or a live BEYOND**; they are the research list, not facts.

## What exists now

- One data model (`app/studio/model.ts`) and one command layer (`app/studio/backend.ts`) driving both layouts.
- Mock engine: applies commands with a small delay and pushes authoritative state back, so the UI already runs on "backend value wins".
- Rust core (`core/`): same Command / Feature / Capability contract, capability gate, Mock and an OSC placeholder backend; `cargo test` passes.
- Pages, all operable on fake state: Program (selection, groups, Stage view, encoder bar, preset pools), Cues (pages, toggle/flash/restart, one/multi cue, store/edit/rename/move/copy/delete), QuickFX (layers), Shape editor, Effects chain, Zones (geometry 17 params + mesh 2×2…9×9 with undo/redo/copy/paste/mirror/fine), Projectors, Live control (master/cue/zone), Timeline + Timecode, Safety (separate red page), File/workspace + capability table.
- Desk: F1–F11 page keys, Ctrl+S save, Ctrl+A select all, 1–8 select laser (Shift adds), Esc clear, Space play timeline, mouse wheel on encoders, Shift-drag = fine.
- Touch: everything reachable without keyboard/right-click; long press not required; multi-finger on stage (pinch = spread, twist = rotate), shape canvas (pinch/rotate), mesh (each finger drags its own point).

## Reused from the Performer Console

- Pointer-capture-per-pointer pattern, relative drag from backend value on touch-down (soft takeover), feedback-wins-when-idle rule.
- WebSocket bridge + feedback cache (`app/bridge-transport.ts`) are kept as-is; next step is a `BridgeBackend` implementing `Backend` on top of them.
- Landscape iPad sizing, touch-action/gesture suppression.

## Missing UI (phase 2)

- 3D stage view; top view is a placeholder toggle.
- Cue thumbnail = generated shape icon; real BEYOND thumbnails need a frame source.
- Shape editor: text content entry, custom path point editing, per-point blank/colour, layers.
- Effects: per-effect specific params (only the common set), waveform curves, beat-grid preview.
- Timeline: automation curve editing, clip properties panel, multiple loop regions, audio waveform.
- Preset "modified" tracking is in the model but nothing sets it yet; "used by cue" marker is mocked.
- Projector colour calibration curves (only levels/shift now).
- Undo/redo is only on the mesh page; needs to become global in the core.

## Backend capability gaps (to research)

| Area | Likely path | Status |
|---|---|---|
| Cue play/stop, pages, master brightness/speed, blackout, pause, QuickFX | MIDI/OSC/PangoScript | Performer Console already proves MIDI path; OSC/PangoScript to verify |
| Laser/zone selection, position, size, rotation, colour | PangoScript live control commands | verify names + readback |
| Zone geometry (size/pos/rot/linearity/symmetry/keystone/pin/bow/shear) | PangoScript zone commands? | verify write + read |
| Mesh / grid geometry | unknown | research |
| Projector settings, scan rate, swap/invert, colour levels/shift | likely only BEYOND UI / config files | research |
| BAM, masks, audience scanning | safety-critical; may be UI-only by design | research; keep read-only until proven |
| Shape/frame authoring | BEYOND SDK frame output or writing BEYOND content files | research (biggest gap) |
| Effects authoring | BEYOND effect files / PangoScript | research |
| Timeline editing | BEYOND timeline is in the workspace file | research |
| Timecode source/offset/run | settings + LTC/MTC input | verify readback |
| Workspace open/save/save-as/recent | PangoScript or file ops | verify |
| Feedback for everything | needs a polling or event channel from BEYOND | key research item |

## Data models still to define properly

- Real BEYOND cue identity (workspace/page/cell vs. global ID) and how our pages map to BEYOND pages.
- Zone ↔ projector ↔ FB4 routing (many-to-many), and BEYOND's zone numbering.
- Preset semantics: BEYOND has no MA-style preset pool, so presets live in our core and get applied as live-control writes — needs a storage file next to the workspace.
- Effect chain → BEYOND effect object mapping.
- Mesh point count limits per BEYOND version.
- Safety: which values may ever be written from a tablet (proposal: BAM/masks read-only unless an explicit unlock).

## BEYOND Live Control facts (Pangolin wiki, read 2026-11-30)

- Four groups of Live Control objects: Cue, Master, Projection Zone, ProTracks; the LC panel can target several selected zones at once; Blackout can "Reset Live Control of all Zones". So each zone has its own LC, and our "lasers sharing a zone" are the same LC object: last write wins (implemented).
- Calculation order: Cue LC → Master LC → Zone LC by default; the configuration can swap Master and Zone. Within one LC, size first, zoom last.
- Not documented: how layers combine (multiply/add/override) for position/size/rotation, and whether LC output is clipped by BAM/safety. Our preview treats masks/safe area as a black cloth (beam may be aimed anywhere; covered parts are not output), matching how masks blank output; BEYOND BAM/zone limits still apply. Verify the combination maths on a real BEYOND.
- Sources: https://wiki.pangolin.com/beyond:livecontrol , https://wiki.pangolin.com/doku.php?id=beyond%3Aconfiguration_dialog_box

## External control surface (PangoScript command list + drohi-r/beyond-mcp README, read 2026-11-30, not yet tested on our BEYOND)

Can write (no confirmed read-back yet):
- Cues/grid/pages/categories: StartCue, StopCue, ToggleCue, RestartCue, SelectCue, FocusCell, SetPage, SelectTab, OneCue/MultiCue …
- Zone selection + Zone Live Control: SelectZone / ControlZone / ControlSelZones then Size, Position, Angle, Brightness, Hue, ColorRGB, Zoom, ScanRate, VisiblePoints, AnimationSpeed …
- Master and Cue Live Control: ControlMaster / ControlCue then the same set.
- Zone geometry: via zone setup params (xsize, ysize, xposition, yposition, zrotation, keystone, pincushion, bow, shear …) and SetZoneMeshPointPos; zone mute/unmute.
- Projector: size, position, swap XY, invert X/Y (toggles only).
- Output enable/disable, BlackOut, MasterPause, limiter profiles.
- Effects: FX / SetFX / StopFX / FX actions and multipliers (apply existing effects only).
- Timeline transport (play/stop/set position/markers), playlist; BPM, tap, resync; QuickFX / virtual LJ; LoadWorkspace.

Not found (no external control known):
- Cue store/rename/delete/move; shape/frame creation or editing; effect definition editing.
- BAM, masks, projector scan rate and colour levels, zone→projector routing, linearity.
- Timeline clip/keyframe editing; reading timecode; workspace save.

Feedback: BEYOND OSC feedback exists (sends OSC when watched variables change; ResetOscFeedback resends all) and a Talk TCP/UDP server and Pub/Sub commands are listed, but how to configure them is not documented in these sources. beyond-mcp itself has no read-back (UDP OSC, fire-and-forget, default port 12000).

Implication: the things not found must be done by our own core (presets, cue authoring, shape editor, timeline) and either written into BEYOND files or rendered by us (e.g. via the BEYOND SDK / frame output). Needs research next: HTTP server / Talk server protocol, OSC feedback setup, BEYOND workspace file format, SDK.

## Deployment notes (2026-12-03)

- The Studio bridge must run in BEYOND's interactive desktop session **and** with the same elevation as BEYOND. Launched over SSH it lands in Session 0 and sees nothing; launched non-elevated it finds BEYOND's window but Windows UIPI silently drops the WM_USER queries, so the SDK reports version 0 / 0 projectors / 0 zones and the UI stays "offline".
- Current launch: `beyond_bridge_watch.exe` (core/src/bin/beyond_bridge_watch.rs) runs hidden from scheduled task "ZEN BEYOND Bridge Watch" (AtLogOn user zen, Interactive, RunLevel Highest). It starts the bridge when BEYOND.exe appears, stops it when BEYOND exits, restarts it if it dies. Log: StudioBridge\watch.log.
- The Mini serves the web UI with `python3 -m http.server 3000 --directory out`. That server does not map `/live` to `live.html` (it shows the `out/live/` RSC folder instead), so all in-app links use `live.html`, `studio.html`, `timecode.html`.

## Native Cue Store (verified 2026-12-03, BEYOND 5.5 build 2030)

- BEYOND `LoadCue` replaces the content of the focused Cue in the visible main grid. It cannot create a Cue in an empty cell (it then hits whichever Cue was focused before).
- `SetPage N` / `SelectPage N` follow the tabs of the visible category and can leave another page on screen while `FocusCellIndex` moves focus on that wrong page. `SelectPageName "<name>"` switches category and page together — the bridge now uses it.
- Bridge `storeNativeCueIlda`: snapshots every page (names/empty via MoboLaser 8085), requires a unique page name and an existing placeholder Cue in the target cell, imports, waits for the requested native Frames, sets the caption, then re-snapshots and fails loudly if any other cell changed.
- Tested on page 78 "BeamBrush Test" cell 3: 24-frame star, 12-frame spiral, then 60-frame Tunnel stored from the Studio UI; empty cell refused; independent before/after diff of all 78 pages showed only the target cell changed. Workspace not saved (saving is still manual in BEYOND).
- Studio: Store/Update on a BEYOND cell bakes the current shapes + enabled FX (60 frames @ 30 fps) into that cell. Failed commands now show a red toast.

## BEYOND computer remote-access notes (2026-12-03)
- The BEYOND PC reaches the internet through **Wi-Fi**. With "allow the computer to turn off this device to save power" enabled on that adapter, the Remote Desktop Commander (RDC) cloud link dropped after idle time. Turned off via WMI MSPower_DeviceEnable and Wi-Fi power-saving set to Maximum Performance. RDC itself is `node ... desktop-commander remote` started by hand; it is NOT in any startup key or task, so it will not come back after a reboot.

## BEYOND Lab: saving the workspace from outside (verified 2026-12-03, BEYOND 5.5 build 2030)

- BEYOND exposes no save command (not in PangoScript, not in the 189 OSC addresses, not in MoboLaser). Its File menu is a real Win32 HMENU, but the items are owner-drawn (no captions), so they are identified by **position** taken from BEYOND's own form definition: File → #0 New Workspace, #1 Open, **#2 Save Workspace**, #3 Save Workspace as…, #4 separator.
- Bridge packets: `listBeyondMenu` (read-only, 211 items with command ids) and `saveWorkspaceViaMenu`. The latter refuses unless the layout matches (13 top menus, File has 25 items, #2/#3 enabled with consecutive ids, #4 absent), copies the file to `Workspaces\Backup\zen_before_menu_save_<unix>.BeyondWorkspace`, posts the item's WM_COMMAND to BEYOND's main window (the bridge must be elevated like BEYOND), then waits for the file time to change and the size to settle (up to 120 s). It fails loudly if nothing changed (e.g. a dialog is open).
- Tested: workspace 387,612,424 → 388,538,572 bytes, file time updated, backup identical to the pre-save file, BEYOND responding, no dialog left, all 78 pages unchanged by the save. Studio File page "Save BEYOND Workspace" and the shared MCP (`zen_beyond_edit` with `saveWorkspaceViaMenu` / `listBeyondMenu`) use it.
- Same technique can drive other menu-only features later by adding positions to `ui_menu::ALLOWED` after checking them against the form definition.

## Native Cue Store into an EMPTY cell (verified 2026-12-03, BEYOND 5.5 build 2030)

- BEYOND cannot import into an empty cell, but its own **Edit > Copy cue / Paste cue** can fill one. `storeNativeCueIlda` now does this itself when the target is empty: pick a Cue of the same page as template → `SelectCue page,cell,0` for every cell of the page (stray marks make BEYOND ask "Would you like to paste into marked Cues?" in a **Paste multiple cue** box) → focus + mark the template → menu Copy cue → unmark it, focus + mark the target → menu Paste cue → if a *Paste multiple cue* box appears the bridge closes it (WM_CLOSE = Cancel) and fails → wait for the cell to become non-empty → LoadCue the Studio animation into it → caption → snapshot all pages and fail loudly if any other cell changed.
- Menu item enabled states (Copy/Paste cue) are only refreshed when a menu is about to be shown, so the bridge sends WM_INITMENUPOPUP to BEYOND first. Menu items are pressed only by verified position (Edit: #1/#0 Copy cue, #1/#2 Paste cue; layout check: 13 top menus, Edit has 37 items, neighbour ids consecutive).
- A BEYOND dialog can only be closed by an elevated process (BEYOND runs elevated; UIPI blocks a normal one) — the bridge runs elevated, so it can.
- Tested on page 78 "BeamBrush Test": empty cells 6 and 7 became "ZEN NEW" / "ZEN NEW 2" (30 frames, 7560 points read back), 78-page diff: exactly one changed cell each time, no dialog left.
- Template limitation: the page needs at least one Cue to copy. The pasted copy inherits the template's cue settings (type icon etc.); LoadCue replaces the frames/icon but other cue properties (Zone, speed) come from the template.
