// Shared data model for the BEYOND Studio front-end.
// One model drives both the touch and the desk layout.

export type Capability = "supported" | "readOnly" | "writeOnly" | "unsupported";

export type Vec2 = { x: number; y: number };

export type Laser = {
  id: number;
  name: string;
  stage: Vec2; // -1..1 top view
  zoneIds: number[]; // a laser can play through several zones
  pos: Vec2; // beam aim -1..1
  size: Vec2; // 0..1
  rotation: number; // deg
  zoom: number; // 0..1
  color: { r: number; g: number; b: number; a: number };
  fx: Record<string, number>;
};

export type Group = { id: string; name: string; members: number[]; builtin?: boolean };

export type PoolKind = "position" | "color" | "shape" | "fx" | "zone" | "output";
export type Preset = {
  id: number;
  name: string;
  kind: PoolKind;
  values: Record<number, Partial<Laser>>; // per-laser values
  modified?: boolean;
};

export type CueState = "empty" | "used" | "running" | "focused";
export type Cue = {
  page: number;
  slot: number;
  name: string;
  color: string;
  shape: ShapeKind;
  running: boolean;
  mode: "toggle" | "flash" | "restart";
  transition: number; // s
  nativeCueType?: number; // original BEYOND CueType code, read-only
  nativeThumbnail?: string; // BEYOND's own PNG export, not a locally drawn placeholder
  nativeAnimationSpeed?: number; // original BEYOND Cue live-control speed, percent
  nativeBrightness?: number; // original BEYOND Cue grid brightness in 0..100
  fadeIn: number; // s
  fadeOut: number; // s
  delay: number; // s
  // Stored programmer values per laser (only the attributes that were touched).
  content: Record<number, Partial<Laser>>;
};

export type ShapeKind =
  | "line" | "point" | "circle" | "arc" | "rect" | "polygon" | "star"
  | "wave" | "spiral" | "text" | "path";

export type ShapeObj = {
  id: number;
  kind: ShapeKind;
  x: number; y: number; // -1..1
  sx: number; sy: number;
  rot: number;
  color: string;
  group?: number;
};

export type FrameSettings = {
  blankPoints: number;
  cornerPoints: number;
  visiblePoints: number;
  density: number;
  scanRate: number;
};

export type FxCategory = "geometry" | "color" | "animation" | "clone" | "position";
export type FxNode = {
  id: number;
  type: string;
  category: FxCategory;
  enabled: boolean;
  amount: number; speed: number; phase: number; offset: number;
  direction: 1 | -1; repeat: number; beatSync: boolean;
};

// BEYOND 5.5 native Zone.UGC members verified by original OSC feedback.
export const NATIVE_UGC_FIELDS = [
  "SizeX", "SizeY", "PositionX", "PositionY", "RotationZ",
  "LinearityX", "LinearityY", "KeystoneX", "KeystoneY",
  "PincussionX", "PincussionY", "PincussionOffsetX", "PincussionOffsetY",
  "BowX", "BowY", "BowOffsetX", "BowOffsetY", "ShearX", "ShearY",
  "SymmetryX", "SymmetryY", "SymmetryOffsetX", "SymmetryOffsetY",
] as const;
export type NativeUgcField = (typeof NATIVE_UGC_FIELDS)[number];

export type ZoneGeometry = {
  sizeX: number; sizeY: number; posX: number; posY: number; rotation: number;
  linX: number; linY: number; symX: number; symY: number; symOffset: number;
  keystoneX: number; keystoneY: number; pincushion: number; pinOffset: number;
  bow: number; bowOffset: number; shear: number;
};

export type Zone = {
  id: number;
  name: string;
  projectorIds: number[]; // BEYOND native primary projector; local backend may use multiple
  alsoToZoneNames?: string[]; // native BEYOND "Also to..." Zone->Zone distribution
  enabled: boolean;
  routing: string;
  // Raw native BEYOND Zone Object Tree scalars, separate from Zone Setup geometry.
  nativeReadback?: {
    sizeX?: number; sizeY?: number;
    positionX?: number; positionY?: number; brightness?: number;
  };
  geometry: ZoneGeometry;
  mesh: { cols: number; rows: number; points: Vec2[] };
  // Live Control of the zone: the Program page's position/size/rotation write here,
  // never into geometry (calibration) or the projector.
  live: { brightness: number; size: number; speed: number; posX: number; posY: number; sizeX: number; sizeY: number; rotation: number };
  // Beam Attenuation Map: brightness multiplier per cell (0 = blocked, 1 = full).
  bam: { cols: number; rows: number; cells: number[] };
  // Real BEYOND Zone Setup UGC calibration (percent-style values, not Live Control).
  nativeUgc?: Partial<Record<NativeUgcField, number>>;
  // BEYOND's native Mesh response exposes four corners, not interior nodes.
  nativeMeshCorners?: {
    ax: number; ay: number; bx: number; by: number;
    cx: number; cy: number; dx: number; dy: number;
  };
  // Entire original BEYOND Free-form Mesh, row-major, native XY f32 (±32767).
  nativeMeshGrid?: { cols: number; rows: number; points: Vec2[] };
  nativeGeometry?: {
    ugcFirst: boolean;
    correctionType: string;
  };
  nativeBam?: {
    enabled: boolean | null;
    applyToCursor: boolean | null;
    cursorEnabled: boolean | null;
    bamAfterGeometry: boolean;
  };
};

export type Projector = {
  id: number;
  name: string;
  serial: string;
  online: boolean;
  enabled: boolean;
  sizeX: number; sizeY: number; posX: number; posY: number;
  swapXY: boolean; invX: boolean; invY: boolean;
  scanRate: number;
  colorLevels: { r: number; g: number; b: number };
  colorShiftScalar: number;
  // Native BEYOND Object Tree values; not additional writable sliders.
  nativeReadback?: {
    preRotation?: number; postRotation?: number;
    idleCenterOffsetX?: number; idleCenterOffsetY?: number;
    maxSampleRate?: number; minimumPoints?: number;
    minRed?: number; minGreen?: number; minBlue?: number;
  };
};

export type Safety = {
  outputEnabled: boolean;
  blackout: boolean;
  bam: boolean;
  audienceScanning: boolean;
  masks: { id: number; name: string; enabled: boolean; rect: [number, number, number, number] }[];
  safeArea: [number, number, number, number];
};

export type Master = {
  brightness: number; size: number; posX: number; posY: number;
  rotation: number; hue: number; animation: number; speed: number;
  bpm: number;
};

export type QuickFx = { layer: number; slot: number; name: string; used: boolean; playing: boolean };

export type TrackKind = "cue" | "fx" | "zone" | "automation";
export type Clip = { id: number; track: number; start: number; length: number; label: string };
export type Track = { id: number; name: string; kind: TrackKind };
export type Timeline = {
  tracks: Track[];
  clips: Clip[];
  markers: { t: number; name: string }[];
  playhead: number;
  playing: boolean;
  loop: [number, number] | null;
  zoom: number; // px per second
  snap: boolean;
  length: number;
};

export type Timecode = {
  source: "internal" | "LTC" | "MTC" | "ArtNet";
  running: boolean;
  follow: boolean;
  offset: number;
  fps: 24 | 25 | 29.97 | 30;
  slot: number;
  frames: number;
  sync: "locked" | "free" | "lost";
};

export type Workspace = {
  name: string;
  path: string;
  dirty: boolean;
  autosave: string;
  recent: string[];
  nativeWorkspaces?: string[]; // BEYOND's real .BeyondWorkspace files, not Studio .zenlaser
  activeNativePath?: string; // file loaded in BEYOND, returned by MoboLaser
  page: number;
  pages: string[];
};

export type NativeCuePoint = {
  x: number; y: number; z: number;
  r: number; g: number; b: number; blanked: boolean;
};

export type NativeCueVectorFrame = {
  index: number;
  pointCount: number;
  byteLength: number;
  format: number;
  points: NativeCuePoint[];
};

export type UserLook = { id: number; name: string; shapes: ShapeObj[]; fx: FxNode[] };

export type StudioState = {
  connected: boolean;
  nativeCueAnimationWriter?: boolean;
  paused: boolean;
  lasers: Laser[];
  selection: number[];
  // Programmer: attributes touched since the last Clear, per laser (like MA's red values).
  touched: Record<number, string[]>;
  groups: Group[];
  presets: Preset[];
  activePresets: Record<PoolKind, number | null>;
  cues: Cue[];
  focusedCue: string | null;
  cueMode: "single" | "multi";
  nativeFramePreview?: { page: number; slot: number; timeMs: number; dataUrl: string };
  fxFramePreview?: { timeMs: number; points: { x: number; y: number; color: number }[] };
  nativeCueVectors?: {
    page: number; slot: number;
    frames: NativeCueVectorFrame[];
  };
  nativeCuePointError?: string;
  // Last failed engine command, shown as a toast (cleared by the UI).
  engineError?: { text: string; at: number };
  shapes: ShapeObj[];
  frame: FrameSettings;
  fx: FxNode[];
  zones: Zone[];
  projectors: Projector[];
  safety: Safety;
  master: Master;
  quickfx: QuickFx[];
  userLooks: UserLook[];
  timeline: Timeline;
  timecode: Timecode;
  workspace: Workspace;
  log: string[];
};

// Zone Live Control neutral values: a laser at these values has no live offset.
export const LIVE_DEFAULT = { pos: { x: 0, y: 0 }, size: { x: 0.6, y: 0.6 }, rotation: 0 };
export const hasLiveOffset = (l: Laser) =>
  Math.abs(l.pos.x - LIVE_DEFAULT.pos.x) > 1e-3 || Math.abs(l.pos.y - LIVE_DEFAULT.pos.y) > 1e-3 ||
  Math.abs(l.size.x - LIVE_DEFAULT.size.x) > 1e-3 || Math.abs(l.size.y - LIVE_DEFAULT.size.y) > 1e-3 ||
  Math.abs(l.rotation - LIVE_DEFAULT.rotation) > 1e-3;

// Programmer attribute families.
export const attrFamily = (attr: string) =>
  attr === "x" || attr === "y" ? "pos" : attr === "sizeX" || attr === "sizeY" ? "size" : ["r", "g", "b", "a"].includes(attr) ? "color" : attr;

export const cueKey = (c: { page: number; slot: number }) => `${c.page}:${c.slot}`;

export const defaultGeometry = (): ZoneGeometry => ({
  sizeX: 1, sizeY: 1, posX: 0, posY: 0, rotation: 0,
  linX: 0, linY: 0, symX: 0, symY: 0, symOffset: 0,
  keystoneX: 0, keystoneY: 0, pincushion: 0, pinOffset: 0,
  bow: 0, bowOffset: 0, shear: 0,
});

export function gridMesh(cols: number, rows: number): Vec2[] {
  const pts: Vec2[] = [];
  for (let r = 0; r < rows; r++)
    for (let c = 0; c < cols; c++)
      pts.push({ x: -1 + (2 * c) / (cols - 1), y: -1 + (2 * r) / (rows - 1) });
  return pts;
}

const CUE_COLORS = ["#ff3b3b", "#ffb020", "#f4e04d", "#3ddc6a", "#2fd2e0", "#3b7bff", "#a35bff", "#ff4fd8"];
const SHAPES: ShapeKind[] = ["circle", "line", "wave", "star", "spiral", "rect", "polygon", "arc", "text", "point"];
const CUE_NAMES = ["Tunnel", "Fan Beam", "Wave", "Star Burst", "Spiral", "Grid", "Liquid Sky", "Cone", "Logo", "Strobe Dots", "Sheet", "Comet"];

export function initialState(): StudioState {
  const N = 8;
  const lasers: Laser[] = Array.from({ length: N }, (_, i) => ({
    id: i + 1,
    name: `Laser ${i + 1}`,
    stage: { x: -0.85 + (1.7 * i) / (N - 1), y: 0.55 },
    zoneIds: [i + 1],
    pos: { x: 0, y: 0 },
    size: { x: 0.6, y: 0.6 },
    rotation: 0,
    zoom: 0.5,
    color: { r: 0.2, g: 0.6, b: 1, a: 1 },
    fx: { speed: 0.5, amount: 0, phase: 0, offset: 0, direction: 1, repeat: 1, clone: 1, wave: 0, rotation: 0 },
  }));
  const all = lasers.map((l) => l.id);
  const cues: Cue[] = [];
  for (let p = 1; p <= 4; p++)
    for (let s = 1; s <= 40; s++) {
      const used = p === 1 ? s <= 26 : p === 2 ? s <= 12 : s <= 4;
      cues.push({
        page: p, slot: s,
        name: used ? `${CUE_NAMES[(s + p) % CUE_NAMES.length]} ${s}` : "",
        color: used ? CUE_COLORS[(s * 3 + p) % CUE_COLORS.length] : "",
        shape: SHAPES[(s + p) % SHAPES.length],
        running: false, mode: "toggle", transition: 0, fadeIn: 0, fadeOut: 0, delay: 0,
        content: used ? { 1: { pos: { x: (s % 5) / 5 - 0.4, y: 0.2 } } } : {},
      });
    }
  const presets: Preset[] = [];
  const mk = (kind: PoolKind, names: string[], f: (i: number, id: number) => Partial<Laser>) =>
    names.forEach((name, i) =>
      presets.push({ id: i + 1, name, kind, values: Object.fromEntries(all.map((id) => [id, f(i, id)])) }));
  mk("position", ["Center", "Up", "Down", "Fan Out", "Fan In", "Cross", "Audience Edge"], (i, id) => {
    const t = (id - 1) / (N - 1) - 0.5;
    return { pos: [{ x: 0, y: 0 }, { x: 0, y: 0.6 }, { x: 0, y: -0.6 }, { x: t * 1.6, y: 0.2 }, { x: -t * 0.6, y: 0.2 }, { x: -t * 1.6, y: 0.4 }, { x: t, y: -0.85 }][i] };
  });
  const rgb = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [1, 1, 1], [0, 1, 1], [1, 0, 1], [1, 0.6, 0], [0.6, 0, 1]];
  mk("color", ["Red", "Green", "Blue", "White", "Cyan", "Magenta", "Amber", "UV"], (i) => ({ color: { r: rgb[i][0], g: rgb[i][1], b: rgb[i][2], a: 1 } }));
  mk("shape", ["Small", "Large", "Wide", "Tall"], (i) => ({ size: [{ x: 0.25, y: 0.25 }, { x: 0.9, y: 0.9 }, { x: 1, y: 0.3 }, { x: 0.3, y: 1 }][i] }));
  mk("fx", ["Slow Wave", "Fast Spin", "Clone x4"], (i) => ({ fx: [{ wave: 0.4, speed: 0.2 }, { rotation: 1, speed: 0.9 }, { clone: 4, speed: 0.5 }][i] as Record<string, number> }));
  mk("zone", ["Stage", "Audience Safe", "Ceiling"], () => ({}));
  mk("output", ["Full", "Half", "Show Safe"], () => ({}));

  const zones: Zone[] = lasers.map((l) => ({
    id: l.id, name: `Zone ${l.id} – ${l.name}`, projectorIds: [l.id], enabled: true,
    routing: `FB4 #${l.id}`, geometry: defaultGeometry(),
    mesh: { cols: 2, rows: 2, points: gridMesh(2, 2) },
    live: { brightness: 1, size: 1, speed: 1, posX: 0, posY: 0, sizeX: 0.6, sizeY: 0.6, rotation: 0 },
    bam: { cols: 8, rows: 6, cells: Array.from({ length: 48 }, (_, i) => (i >= 40 ? 0.3 : 1)) },
  }));
  const projectors: Projector[] = lasers.map((l) => ({
    id: l.id, name: `FB4 ${l.id}`, serial: `FB4-${(1200 + l.id * 17).toString(16).toUpperCase()}`,
    online: l.id !== 7, enabled: true, sizeX: 1, sizeY: 1, posX: 0, posY: 0,
    swapXY: false, invX: false, invY: false, scanRate: 30000,
    colorLevels: { r: 1, g: 1, b: 1 }, colorShiftScalar: 0,
  }));

  return {
    connected: true, paused: false, lasers, selection: [], touched: {},
    groups: [
      { id: "all", name: "ALL", members: all, builtin: true },
      { id: "odd", name: "ODD", members: all.filter((i) => i % 2), builtin: true },
      { id: "even", name: "EVEN", members: all.filter((i) => i % 2 === 0), builtin: true },
      { id: "left", name: "LEFT", members: all.slice(0, N / 2), builtin: true },
      { id: "right", name: "RIGHT", members: all.slice(N / 2), builtin: true },
      { id: "g1", name: "Outer", members: [1, 2, 7, 8] },
    ],
    presets,
    activePresets: { position: null, color: null, shape: null, fx: null, zone: null, output: null },
    cues, focusedCue: null, cueMode: "multi",
    shapes: [
      { id: 1, kind: "circle", x: 0, y: 0, sx: 0.5, sy: 0.5, rot: 0, color: "#2fd2e0" },
      { id: 2, kind: "star", x: -0.5, y: 0.4, sx: 0.25, sy: 0.25, rot: 0, color: "#f4e04d" },
    ],
    frame: { blankPoints: 8, cornerPoints: 4, visiblePoints: 600, density: 0.6, scanRate: 30000 },
    fx: [
      { id: 1, type: "Clone", category: "clone", enabled: true, amount: 0.5, speed: 0.3, phase: 0, offset: 0, direction: 1, repeat: 4, beatSync: false },
      { id: 2, type: "Rotate", category: "geometry", enabled: true, amount: 0.7, speed: 0.4, phase: 0, offset: 0, direction: 1, repeat: 1, beatSync: true },
      { id: 3, type: "Wave", category: "animation", enabled: true, amount: 0.3, speed: 0.6, phase: 0.25, offset: 0, direction: -1, repeat: 2, beatSync: false },
      { id: 4, type: "Color Cycle", category: "color", enabled: false, amount: 1, speed: 0.2, phase: 0, offset: 0.1, direction: 1, repeat: 1, beatSync: true },
    ],
    zones, projectors,
    safety: {
      outputEnabled: false, blackout: false, bam: true, audienceScanning: false,
      masks: [{ id: 1, name: "Truss", enabled: true, rect: [-1, 0.75, 1, 1] }, { id: 2, name: "DJ Booth", enabled: true, rect: [-0.2, -1, 0.2, -0.7] }],
      safeArea: [-0.95, -0.6, 0.95, 0.95],
    },
    master: { brightness: 0.8, size: 1, posX: 0, posY: 0, rotation: 0, hue: 0, animation: 1, speed: 1, bpm: 120 },
    quickfx: Array.from({ length: 4 * 16 }, (_, i) => ({
      layer: Math.floor(i / 16) + 1, slot: (i % 16) + 1,
      name: i % 16 < 10 ? ["Strobe", "Rainbow", "Wave", "Zoom", "Rotate", "Mirror", "Fade", "Clone", "Jitter", "Bounce"][i % 16] : "",
      used: i % 16 < 10, playing: false,
    })),
    timeline: {
      tracks: [
        { id: 1, name: "Cues A", kind: "cue" }, { id: 2, name: "Cues B", kind: "cue" },
        { id: 3, name: "FX", kind: "fx" }, { id: 4, name: "Zones", kind: "zone" },
        { id: 5, name: "Master Dim", kind: "automation" },
      ],
      clips: [
        { id: 1, track: 1, start: 0, length: 8, label: "Tunnel" },
        { id: 2, track: 1, start: 10, length: 6, label: "Wave" },
        { id: 3, track: 2, start: 4, length: 12, label: "Fan Beam" },
        { id: 4, track: 3, start: 6, length: 4, label: "Rotate" },
        { id: 5, track: 4, start: 0, length: 20, label: "Stage" },
        { id: 6, track: 5, start: 0, length: 24, label: "Dim ramp" },
      ],
      markers: [{ t: 0, name: "Intro" }, { t: 16, name: "Drop" }],
      playhead: 0, playing: false, loop: null, zoom: 40, snap: true, length: 60,
    },
    timecode: { source: "internal", running: false, follow: true, offset: 0, fps: 30, slot: 1, frames: 0, sync: "free" },
    workspace: {
      name: "Demo Show", path: "C:/BEYOND/Workspaces/Demo Show.bwx", dirty: false,
      autosave: "—", recent: ["Demo Show.bwx", "Club Night.bwx", "Festival 2026.bwx"],
      page: 1, pages: ["Intro", "Main", "Drops", "Outro"],
    },
    userLooks: [],
    log: [],
  };
}
