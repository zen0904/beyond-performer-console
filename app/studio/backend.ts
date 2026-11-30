// Backend abstraction. The UI only speaks Commands; a Backend turns them into
// BEYOND actions (OSC, PangoScript, SDK, ...) and answers with authoritative state.
import {
  cueKey, defaultGeometry, LIVE_DEFAULT, gridMesh, initialState,
  type Capability, type FxNode, type Zone, type Laser, type Master, type PoolKind, type Projector,
  type ShapeObj, type StudioState, type Timeline, type Timecode, type Vec2, type ZoneGeometry,
} from "./model";

export type Command =
  | { t: "selectLasers"; ids: number[] }
  | { t: "saveGroup"; name: string; members: number[] }
  | { t: "setPosition"; ids: number[]; pos: Record<number, Vec2> }
  | { t: "setAttr"; ids: number[]; attr: string; value: number }
  | { t: "applyPreset"; kind: PoolKind; id: number; ids: number[] }
  | { t: "storePreset"; kind: PoolKind; id: number; ids: number[]; name?: string }
  | { t: "presetOp"; kind: PoolKind; op: "delete" | "rename" | "release"; id: number; name?: string }
  | { t: "movePreset"; kind: PoolKind; from: number; to: number; copy: boolean }
  | { t: "playCue"; page: number; slot: number; how: "toggle" | "flashOn" | "flashOff" | "restart" }
  | { t: "stopCue"; page: number; slot: number }
  | { t: "stopAll" }
  | { t: "cueOp"; op: "store" | "rename" | "delete" | "move" | "copy"; page: number; slot: number; to?: number; name?: string }
  | { t: "focusCue"; page: number; slot: number }
  | { t: "setCueMode"; mode: "single" | "multi" }
  | { t: "setShapes"; shapes: ShapeObj[] }
  | { t: "setFrame"; key: string; value: number }
  | { t: "setEffect"; fx: FxNode[] }
  | { t: "setZoneGeometry"; zone: number; key: keyof ZoneGeometry | "reset"; value: number }
  | { t: "setZoneMesh"; zone: number; points: Vec2[]; cols?: number; rows?: number }
  | { t: "setZone"; zone: number; patch: { enabled?: boolean; live?: Partial<Zone["live"]> } }
  | { t: "resetLive"; ids: number[] }
  | { t: "setZoneRouting"; zone: number; projectorIds: number[] }
  | { t: "setLaserZones"; laser: number; zoneIds: number[] }
  | { t: "setProjector"; id: number; patch: Partial<Projector> }
  | { t: "setSafety"; patch: Partial<StudioState["safety"]> }
  | { t: "setLiveControl"; key: keyof Master; value: number }
  | { t: "setPause"; on: boolean }
  | { t: "quickFx"; layer: number; slot: number; on: boolean }
  | { t: "setTimeline"; patch: Partial<Timeline> }
  | { t: "setTimecode"; patch: Partial<Timecode> }
  | { t: "saveWorkspace"; as?: string }
  | { t: "openWorkspace"; name: string }
  | { t: "setPage"; page: number };

export type Feature =
  | "selection" | "position" | "color" | "presets" | "cues" | "shapeEditor" | "fxEditor"
  | "zoneGeometry" | "zoneMesh" | "projector" | "colorCalibration" | "safety" | "bam"
  | "liveMaster" | "liveCue" | "liveZone" | "quickfx" | "timeline" | "timecode" | "workspace";

export interface Backend {
  readonly name: string;
  readonly capabilities: Record<Feature, Capability>;
  send(cmd: Command): void;
  subscribe(fn: (s: StudioState) => void): () => void;
  snapshot(): StudioState;
}

// Capability tables: what each backend can really do today (research status, not final).
export const CAPS: Record<string, Record<Feature, Capability>> = {
  Mock: Object.fromEntries(
    ["selection","position","color","presets","cues","shapeEditor","fxEditor","zoneGeometry","zoneMesh","projector",
     "colorCalibration","safety","bam","liveMaster","liveCue","liveZone","quickfx","timeline","timecode","workspace"]
      .map((f) => [f, "supported"])) as Record<Feature, Capability>,
  BeyondOSC: {
    selection: "supported", position: "writeOnly", color: "writeOnly", presets: "unsupported", cues: "supported",
    shapeEditor: "unsupported", fxEditor: "unsupported", zoneGeometry: "writeOnly", zoneMesh: "unsupported",
    projector: "unsupported", colorCalibration: "unsupported", safety: "writeOnly", bam: "unsupported",
    liveMaster: "supported", liveCue: "writeOnly", liveZone: "writeOnly", quickfx: "supported",
    timeline: "writeOnly", timecode: "readOnly", workspace: "unsupported",
  },
  BeyondPangoScript: {
    selection: "supported", position: "supported", color: "supported", presets: "writeOnly", cues: "supported",
    shapeEditor: "unsupported", fxEditor: "writeOnly", zoneGeometry: "supported", zoneMesh: "writeOnly",
    projector: "writeOnly", colorCalibration: "unsupported", safety: "supported", bam: "readOnly",
    liveMaster: "supported", liveCue: "supported", liveZone: "supported", quickfx: "supported",
    timeline: "writeOnly", timecode: "supported", workspace: "writeOnly",
  },
};

const clamp = (n: number, a: number, b: number) => Math.max(a, Math.min(b, n));

function setLaserAttr(l: Laser, attr: string, v: number): Laser {
  switch (attr) {
    case "x": return { ...l, pos: { ...l.pos, x: clamp(v, -1, 1) } };
    case "y": return { ...l, pos: { ...l.pos, y: clamp(v, -1, 1) } };
    case "sizeX": return { ...l, size: { ...l.size, x: clamp(v, 0, 1) } };
    case "sizeY": return { ...l, size: { ...l.size, y: clamp(v, 0, 1) } };
    case "rotation": return { ...l, rotation: clamp(v, -180, 180) };
    case "zoom": return { ...l, zoom: clamp(v, 0, 1) };
    case "r": case "g": case "b": case "a":
      return { ...l, color: { ...l.color, [attr]: clamp(v, 0, 1) } };
    default: return { ...l, fx: { ...l.fx, [attr]: v } };
  }
}

// Program-page position/size/rotation are Zone Live Control: copy each laser's values
// into the live block of the zone it plays through.
const ZONE_LIVE_CMDS = new Set(["setPosition", "setAttr", "applyPreset", "resetLive", "setLaserZones"]);

// Safety: a live position may never leave the safe area or sit inside an enabled mask.
// Inside a mask the point is pushed out to the nearest mask edge.
export function safePos(s: StudioState, p: Vec2): Vec2 {
  const [x0, y0, x1, y1] = s.safety.safeArea;
  let x = clamp(p.x, x0, x1), y = clamp(p.y, y0, y1);
  for (const m of s.safety.masks) {
    if (!m.enabled) continue;
    const [a, b, c, d] = m.rect;
    if (x > a && x < c && y > b && y < d) {
      const opts: [number, number, number][] = [[x - a, a, y], [c - x, c, y], [y - b, x, b], [d - y, x, d]];
      const ok = opts.filter(([, nx, ny]) => nx >= x0 && nx <= x1 && ny >= y0 && ny <= y1).sort((u, v) => u[0] - v[0]);
      if (ok.length) { x = ok[0][1]; y = ok[0][2]; }
    }
  }
  return { x, y };
}
const inMask = (s: StudioState, p: Vec2) =>
  s.safety.masks.some((m) => m.enabled && p.x > m.rect[0] && p.x < m.rect[2] && p.y > m.rect[1] && p.y < m.rect[3]);
// Rubber-band walls: inside a margin M before a wall, movement is compressed more and
// more the further the finger pulls; the beam approaches the wall but never reaches or
// crosses it. f(t) maps "raw distance from wall" to "shown distance from wall".
const M = 0.12;
const soft = (t: number) => (t >= M ? t : M * Math.exp((t - M) / M));

export function blockMove(s: StudioState, from: Vec2, to: Vec2): Vec2 {
  const [x0, y0, x1, y1] = s.safety.safeArea;
  let x = to.x, y = to.y;
  // safe area: each edge pushes back
  if (x - x0 < M) x = x0 + soft(x - x0);
  if (x1 - x < M) x = x1 - soft(x1 - x);
  if (y - y0 < M) y = y0 + soft(y - y0);
  if (y1 - y < M) y = y1 - soft(y1 - y);
  // masks: the face on the side the beam is coming from pushes back
  for (const m of s.safety.masks) {
    if (!m.enabled) continue;
    const [a, b, c, d] = m.rect;
    const overlapY = y > b - M && y < d + M, overlapX = x > a - M && x < c + M;
    if (from.x <= a && overlapY) { if (a - x < M) x = a - soft(a - x); }
    else if (from.x >= c && overlapY) { if (x - c < M) x = c + soft(x - c); }
    else if (from.y <= b && overlapX) { if (b - y < M) y = b - soft(b - y); }
    else if (from.y >= d && overlapX) { if (y - d < M) y = d + soft(y - d); }
  }
  const q = { x, y };
  return inMask(s, q) ? safePos(s, q) : q; // last-resort guarantee
}

// Apply walls to every laser that moved; lasers that did not move but now violate a
// changed safety setting are pushed out to the nearest edge.
const wallLasers = (prev: StudioState, next: StudioState): StudioState => ({ ...next, lasers: next.lasers.map((l) => {
  const old = prev.lasers.find((x) => x.id === l.id)!;
  const moved = old.pos.x !== l.pos.x || old.pos.y !== l.pos.y;
  const q = moved ? blockMove(next, old.pos, l.pos) : safePos(next, l.pos);
  return q.x === l.pos.x && q.y === l.pos.y ? l : { ...l, pos: q };
}) });
// BEYOND keeps one Live Control object per projection zone. Lasers sharing a zone are
// driving the same object, so the last laser moved wins and the others show that value.
function shareZones(s: StudioState, movedIds: number[]): StudioState {
  if (!movedIds.length) return s;
  const src = new Map<number, Laser>();
  for (const l of s.lasers) if (movedIds.includes(l.id)) for (const z of l.zoneIds) src.set(z, l);
  return { ...s, lasers: s.lasers.map((l) => {
    if (movedIds.includes(l.id)) return l;
    const m = l.zoneIds.map((z) => src.get(z)).find(Boolean);
    return m ? { ...l, pos: { ...m.pos }, size: { ...m.size }, rotation: m.rotation } : l;
  }) };
}
function syncZoneLive(s: StudioState, movedIds: number[] = []): StudioState {
  return { ...s, zones: s.zones.map((z) => {
    const users = s.lasers.filter((x) => x.zoneIds.includes(z.id));
    const l = users.find((x) => movedIds.includes(x.id)) ?? users[0];
    return l ? { ...z, live: { ...z.live, posX: l.pos.x, posY: l.pos.y, sizeX: l.size.x, sizeY: l.size.y, rotation: l.rotation } } : z;
  }) };
}

export function reduce(s: StudioState, c: Command): StudioState {
  const next = reduceRaw(s, c);
  if (next === s) return s;
  if (ZONE_LIVE_CMDS.has(c.t) || c.t === "setSafety") {
    const moved = "ids" in c ? c.ids : c.t === "setLaserZones" ? [c.laser] : [];
    return syncZoneLive(shareZones(wallLasers(s, next), moved), moved);
  }
  return next;
}

// Pure reducer: the "engine" for the mock and the reference semantics for real backends.
function reduceRaw(s: StudioState, c: Command): StudioState {
  const mapL = (ids: number[], f: (l: Laser) => Laser) =>
    s.lasers.map((l) => (ids.includes(l.id) ? f(l) : l));
  switch (c.t) {
    case "selectLasers": return { ...s, selection: [...new Set(c.ids)] };
    case "saveGroup":
      return { ...s, groups: [...s.groups, { id: `g${Date.now()}`, name: c.name, members: c.members }] };
    case "setPosition":
      return { ...s, lasers: mapL(c.ids, (l) => ({ ...l, pos: { x: clamp(c.pos[l.id].x, -1, 1), y: clamp(c.pos[l.id].y, -1, 1) } })) };
    case "setAttr": return { ...s, lasers: mapL(c.ids, (l) => setLaserAttr(l, c.attr, c.value)) };
    case "applyPreset": {
      const p = s.presets.find((x) => x.kind === c.kind && x.id === c.id);
      if (!p) return s;
      return {
        ...s,
        activePresets: { ...s.activePresets, [c.kind]: c.id },
        lasers: mapL(c.ids, (l) => {
          const v = p.values[l.id];
          return v ? { ...l, ...v, fx: { ...l.fx, ...(v.fx ?? {}) } } : l;
        }),
      };
    }
    case "storePreset": {
      const pick = (l: Laser): Partial<Laser> =>
        c.kind === "position" ? { pos: l.pos } : c.kind === "color" ? { color: l.color }
          : c.kind === "shape" ? { size: l.size, rotation: l.rotation, zoom: l.zoom } : c.kind === "fx" ? { fx: l.fx } : {};
      const values = Object.fromEntries(s.lasers.filter((l) => c.ids.includes(l.id)).map((l) => [l.id, pick(l)]));
      const ex = s.presets.find((x) => x.kind === c.kind && x.id === c.id);
      const presets = ex
        ? s.presets.map((x) => (x === ex ? { ...x, values: { ...x.values, ...values }, modified: false } : x))
        : [...s.presets, { id: c.id, kind: c.kind, name: c.name ?? `${c.kind} ${c.id}`, values }];
      return { ...s, presets, activePresets: { ...s.activePresets, [c.kind]: c.id } };
    }
    case "presetOp": {
      if (c.op === "release") return { ...s, activePresets: { ...s.activePresets, [c.kind]: null } };
      if (c.op === "delete") return { ...s, presets: s.presets.filter((x) => !(x.kind === c.kind && x.id === c.id)) };
      return { ...s, presets: s.presets.map((x) => (x.kind === c.kind && x.id === c.id ? { ...x, name: c.name ?? x.name } : x)) };
    }
    case "movePreset": {
      const src = s.presets.find((x) => x.kind === c.kind && x.id === c.from);
      if (!src || s.presets.some((x) => x.kind === c.kind && x.id === c.to)) return s;
      const moved = { ...src, id: c.to };
      return { ...s, presets: c.copy ? [...s.presets, moved] : s.presets.map((x) => (x === src ? moved : x)) };
    }
    case "playCue": {
      const key = `${c.page}:${c.slot}`;
      const cues = s.cues.map((q) => {
        const me = cueKey(q) === key;
        if (!me) return s.cueMode === "single" && c.how !== "flashOff" ? { ...q, running: false } : q;
        if (!q.name) return q;
        const running = c.how === "toggle" ? !q.running : c.how === "flashOff" ? false : true;
        return { ...q, running };
      });
      return { ...s, cues, focusedCue: key };
    }
    case "stopCue": return { ...s, cues: s.cues.map((q) => (q.page === c.page && q.slot === c.slot ? { ...q, running: false } : q)) };
    case "stopAll": return { ...s, cues: s.cues.map((q) => ({ ...q, running: false })), quickfx: s.quickfx.map((q) => ({ ...q, playing: false })) };
    case "focusCue": return { ...s, focusedCue: `${c.page}:${c.slot}` };
    case "setCueMode": return { ...s, cueMode: c.mode };
    case "cueOp": {
      const at = (p: number, sl: number) => s.cues.findIndex((q) => q.page === p && q.slot === sl);
      const i = at(c.page, c.slot);
      if (i < 0) return s;
      const cues = s.cues.slice();
      const src = cues[i];
      if (c.op === "store") cues[i] = { ...src, name: src.name || c.name || `Cue ${c.slot}`, color: src.color || "#3b7bff", shape: s.shapes[0]?.kind ?? "circle" };
      if (c.op === "rename") cues[i] = { ...src, name: c.name ?? src.name };
      if (c.op === "delete") cues[i] = { ...src, name: "", color: "", running: false };
      if ((c.op === "move" || c.op === "copy") && c.to) {
        const j = at(c.page, c.to);
        if (j >= 0 && !cues[j].name) {
          cues[j] = { ...src, slot: c.to, running: false };
          if (c.op === "move") cues[i] = { ...src, name: "", color: "", running: false };
        }
      }
      return { ...s, cues };
    }
    case "setShapes": return { ...s, shapes: c.shapes };
    case "setFrame": return { ...s, frame: { ...s.frame, [c.key]: c.value } };
    case "setEffect": return { ...s, fx: c.fx };
    case "setZoneGeometry":
      return { ...s, zones: s.zones.map((z) => z.id !== c.zone ? z
        : { ...z, geometry: c.key === "reset" ? defaultGeometry() : { ...z.geometry, [c.key]: c.value } }) };
    case "setZoneMesh":
      return { ...s, zones: s.zones.map((z) => z.id !== c.zone ? z : {
        ...z, mesh: { cols: c.cols ?? z.mesh.cols, rows: c.rows ?? z.mesh.rows,
          points: c.points.length ? c.points.map((p) => ({ x: clamp(p.x, -1.2, 1.2), y: clamp(p.y, -1.2, 1.2) })) : gridMesh(c.cols ?? z.mesh.cols, c.rows ?? z.mesh.rows) },
      }) };
    case "setZone":
      return { ...s, zones: s.zones.map((z) => z.id !== c.zone ? z : {
        ...z, enabled: c.patch.enabled ?? z.enabled, live: { ...z.live, ...(c.patch.live ?? {}) } }) };
    case "resetLive":
      return { ...s, lasers: mapL(c.ids, (l) => ({ ...l, pos: { ...LIVE_DEFAULT.pos }, size: { ...LIVE_DEFAULT.size }, rotation: LIVE_DEFAULT.rotation })) };
    case "setZoneRouting": return { ...s, zones: s.zones.map((z) => (z.id === c.zone ? { ...z, projectorIds: [...new Set(c.projectorIds)] } : z)) };
    case "setLaserZones": return { ...s, lasers: s.lasers.map((l) => (l.id === c.laser ? { ...l, zoneIds: [...new Set(c.zoneIds)] } : l)) };
    case "setProjector": return { ...s, projectors: s.projectors.map((p) => (p.id === c.id ? { ...p, ...c.patch } : p)) };
    case "setSafety": {
      const safety = { ...s.safety, ...c.patch };
      return { ...s, safety };
    }
    case "setLiveControl": return { ...s, master: { ...s.master, [c.key]: c.value } };
    case "setPause": return { ...s, paused: c.on };
    case "quickFx": return { ...s, quickfx: s.quickfx.map((q) => (q.layer === c.layer && q.slot === c.slot && q.used ? { ...q, playing: c.on } : q)) };
    case "setTimeline": return { ...s, timeline: { ...s.timeline, ...c.patch } };
    case "setTimecode": return { ...s, timecode: { ...s.timecode, ...c.patch } };
    case "saveWorkspace": {
      const name = c.as ?? s.workspace.name;
      return { ...s, workspace: { ...s.workspace, name, dirty: false, autosave: new Date().toLocaleTimeString(),
        recent: [`${name}.bwx`, ...s.workspace.recent.filter((r) => r !== `${name}.bwx`)].slice(0, 6) } };
    }
    case "openWorkspace":
      return { ...s, workspace: { ...s.workspace, name: c.name.replace(/\.bwx$/, ""), dirty: false } };
    case "setPage": return { ...s, workspace: { ...s.workspace, page: c.page } };
  }
}

const DIRTY_FREE = new Set(["selectLasers", "focusCue", "playCue", "stopCue", "stopAll", "quickFx", "setPause", "setPage", "saveWorkspace", "openWorkspace"]);

// Mock engine: applies commands after a small "network" delay and pushes the
// authoritative state back, so UI feedback paths are exercised exactly like a real backend.
export class MockBackend implements Backend {
  readonly name = "Mock";
  readonly capabilities = CAPS.Mock;
  private state = initialState();
  private subs = new Set<(s: StudioState) => void>();
  private timer: ReturnType<typeof setInterval> | null = null;

  constructor() {
    if (typeof window !== "undefined") {
      this.timer = setInterval(() => this.tick(), 100);
      void this.timer;
    }
  }
  snapshot() { return this.state; }
  subscribe(fn: (s: StudioState) => void) { this.subs.add(fn); return () => { this.subs.delete(fn); }; }
  send(cmd: Command) {
    setTimeout(() => {
      let next = reduce(this.state, cmd);
      if (!DIRTY_FREE.has(cmd.t)) next = { ...next, workspace: { ...next.workspace, dirty: true } };
      next = { ...next, log: [`${new Date().toLocaleTimeString()} ${cmd.t}`, ...next.log].slice(0, 40) };
      this.emit(next);
    }, 12);
  }
  // Simulated engine-side change (as if someone touched BEYOND directly).
  external(cmd: Command) { this.emit(reduce(this.state, cmd)); }
  private tick() {
    const s = this.state;
    let next = s;
    if (s.timeline.playing) {
      let ph = s.timeline.playhead + 0.1;
      if (s.timeline.loop && ph > s.timeline.loop[1]) ph = s.timeline.loop[0];
      if (ph > s.timeline.length) ph = 0;
      next = { ...next, timeline: { ...next.timeline, playhead: ph } };
    }
    if (s.timecode.running) {
      next = { ...next, timecode: { ...next.timecode, frames: next.timecode.frames + Math.round(s.timecode.fps / 10), sync: s.timecode.source === "internal" ? "free" : "locked" } };
    }
    if (next !== s) this.emit(next);
  }
  private emit(next: StudioState) { this.state = next; this.subs.forEach((f) => f(next)); }
}
