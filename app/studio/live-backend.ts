"use client";

import { CAPS, reduce, type Backend, type Command, type Feature } from "./backend";
import { FX_FEEDBACK, MAIN_GRID_NOTES, type Layer } from "../performer-midi";
import { initialState, NATIVE_UGC_FIELDS, type Capability, type NativeCueVectorFrame, type NativeUgcField, type StudioState } from "./model";

type Packet = { type: string; requestId?: string; error?: string; [key: string]: unknown };
type Pending = { kind: string; resolve: (p: Packet) => void; reject: (e: Error) => void; timer: ReturnType<typeof setTimeout> };
// Native Show load/save, ILDA import and render start can legitimately be slow.
const SLOW_REQUESTS = new Set(["loadShow", "saveShow", "loadProgrammer", "saveNativeWorkspace", "saveWorkspaceViaMenu",
  "listNativeWorkspaces", "listShows", "startRender", "previewFxFrame", "updateNativeCueAnimation",
  "updateNativeCueFrame", "storeNativeCueIlda", "queryNativeCueThumbnails", "queryNativeCueRawFrames", "queryNativeZoneMesh"]);
const REQUEST_TIMEOUT_MS = 12000;
const SLOW_REQUEST_TIMEOUT_MS = 60000;
const PROTOCOL = "beyond-studio/v1";
const CAPS_LIVE: Record<Feature, Capability> = {
  ...CAPS.BeyondPangoScript,
  projector: "writeOnly",
  colorCalibration: "writeOnly",
  shapeEditor: "writeOnly",
  fxEditor: "writeOnly",
  zoneMesh: "supported",
  bam: "writeOnly",
  safety: "writeOnly",
};
const NO_DIRTY = new Set(["setBpm", "resyncBeat", "selectLasers", "focusCue", "playCue", "stopCue", "stopAll", "quickFx", "setPause", "setPage", "previewNativeCueFrame", "previewFxFrame", "queryNativeFxNames"]);

function blankStudio(countP = 1, countZ = 1): StudioState {
  const s = initialState();
  const lasers = Array.from({ length: Math.max(countZ, 1) }, (_, i) => ({
    ...s.lasers[i % s.lasers.length], id: i + 1, name: "Laser " + (i + 1),
    zoneIds: [i + 1], pos: { x: 0, y: 0 }, size: { x: 0.6, y: 0.6 },
    color: { r: 1, g: 1, b: 1, a: 1 },
  }));
  return {
    ...s,
    connected: false,
    lasers, selection: [], touched: {},
    groups: [{ id: "all", name: "ALL", builtin: true, members: lasers.map((l) => l.id) }],
    presets: [],
    activePresets: { position: null, color: null, shape: null, fx: null, zone: null, output: null },
    cues: s.cues.map((c) => ({ ...c, name: "", color: "", running: false, content: {} })),
    shapes: [], fx: [],
    quickfx: s.quickfx.map((q) => ({ ...q, name: "", used: false, playing: false })),
    zones: Array.from({ length: Math.max(countZ, 1) }, (_, i) => ({
      ...s.zones[i % s.zones.length], id: i + 1, name: "Zone " + (i + 1),
      projectorIds: [], routing: "",
      mesh: { ...s.zones[0].mesh },
      bam: { cols: 8, rows: 6, cells: Array<number>(48).fill(1) },
    })),
    projectors: Array.from({ length: Math.max(countP, 1) }, (_, i) => ({
      ...s.projectors[i % s.projectors.length], id: i + 1, name: "Projector " + (i + 1),
      serial: "", online: false, enabled: false, scanRate: 0,
      colorLevels: { r: 1, g: 1, b: 1 },
      colorShiftScalar: 0,
    })),
    master: { ...s.master, brightness: 1 },
    safety: { ...s.safety, outputEnabled: false, blackout: false, masks: [], audienceScanning: false },
    timeline: { ...s.timeline, clips: [], tracks: [], markers: [], playing: false, playhead: 0 },
    workspace: {
      ...s.workspace, name: "BEYOND Live", path: "", recent: [], page: 1,
      pages: ["Page 1", "Page 2", "Page 3", "Page 4"], dirty: false,
    },
    log: [],
  };
}

function bridgeUrl() {
  const url = new URLSearchParams(window.location.search).get("bridge");
  if (url) return url;
  const host = window.location.hostname;
  const target = host.startsWith("100.") ? host
    : host.startsWith("10.0.0.") ? "10.0.0.43" : "192.168.0.135";
  return "ws://" + target + ":8766/ws";
}

export class LiveBackend implements Backend {
  readonly name = "Windows / BEYOND native";
  readonly capabilities = CAPS_LIVE;
  private state: StudioState = blankStudio();
  private subs = new Set<(s: StudioState) => void>();
  private socket: WebSocket | null = null;
  private seq = 0;
  private readonly clientTag = "studio" + Date.now().toString(36) + Math.random().toString(36).slice(2, 8);
  private pending = new Map<string, Pending>();
  private projectorQueries = new Map<string, { id: number; seen: Set<string> }>();
  // Actual BEYOND 5.5 Zone names and single assigned ProjectorIndex.
  private zoneQueries = new Map<string, {
    id: number; field: "Name" | "ProjectorIndex" | "SizeX" | "SizeY"
      | "PositionX" | "PositionY" | "Brightness"
  }>();
  private cueQueries = new Map<string, { page: number; slot: number; kind: "empty" | "playing" | "captionColor" | "caption" | "brightness" | "cueType" | "animationSpeed" }>();
  private masterQueries = new Set<string>();
  // Reuse BeyondWing's verified Status.LaserEnabled Object Tree readback.
  private laserEnabledQueries = new Set<string>();
  private cuePages = new Set<number>();
  private fxNameQueries = new Map<string, { layer: number; slot: number }>();
  private pageReadbacks = new Map<string, (index: number) => void>();

  private readNativePageIndex(): Promise<number> {
    if (this.socket?.readyState !== WebSocket.OPEN) {
      return Promise.reject(new Error("BEYOND bridge offline during page readback"));
    }
    const requestId = this.clientTag + "_page_" + (++this.seq);
    return new Promise((resolve, reject) => {
      const timeout = window.setTimeout(() => {
        this.pageReadbacks.delete(requestId);
        reject(new Error("BEYOND did not return native Grid.PageIndex"));
      }, 2200);
      this.pageReadbacks.set(requestId, (index) => {
        window.clearTimeout(timeout);
        resolve(index);
      });
      this.socket!.send(JSON.stringify({
        protocol: PROTOCOL, type: "queryObject", requestId,
        property: "Grid.PageIndex",
      }));
    });
  }

  private ensureCuePage(page: number, slots = 40) {
    const base = this.state.cues[0];
    if (!base) return;
    const existing = new Set(this.state.cues.filter((c) => c.page === page).map((c) => c.slot));
    const extra = Array.from({ length: slots }, (_, slot) => slot + 1)
      .filter((slot) => !existing.has(slot))
      .map((slot) => ({
        ...base, page, slot, name: "", color: "", running: false,
        content: {}, nativeThumbnail: undefined, nativeCueType: undefined,
        nativeBrightness: undefined, nativeAnimationSpeed: undefined,
      }));
    if (extra.length) this.emit({ ...this.state, cues: [...this.state.cues, ...extra] });
  }

  private async syncNativeThumbnails(page: number) {
    const result = await this.request("queryNativeCueThumbnails",
      { page }, "nativeCueThumbnails");
    const raw = Array.isArray(result.thumbnails) ? result.thumbnails : [];
    const images = new Map<number, string>();
    for (const item of raw) {
      if (!item || typeof item !== "object") continue;
      const obj = item as { slot?: unknown; pngBase64?: unknown };
      if (typeof obj.slot === "number" && typeof obj.pngBase64 === "string") {
        images.set(obj.slot, "data:image/png;base64," + obj.pngBase64);
      }
    }
    const cueInfo = new Map<number, { name: string; empty: boolean }>();
    const liveCues = Array.isArray(result.cues) ? result.cues : [];
    for (const item of liveCues) {
      if (!item || typeof item !== "object") continue;
      const obj = item as { slot?: unknown; name?: unknown; empty?: unknown };
      if (typeof obj.slot === "number") {
        cueInfo.set(obj.slot, {
          name: typeof obj.name === "string" ? obj.name : "",
          empty: obj.empty === true,
        });
      }
    }
    const lastUsed = Math.max(40, ...images.keys(),
      ...[...cueInfo].filter(([, c]) => !c.empty).map(([slot]) => slot));
    this.ensureCuePage(page, lastUsed);
    const state = this.state;
    const nativePages = Array.isArray(result.pages)
      ? result.pages.filter((name): name is string => typeof name === "string")
      : [];
    const count = Math.max(state.workspace.pages.length, Number(result.pageCount ?? 0));
    const pages = Array.from({ length: count }, (_, i) =>
      nativePages[i] ?? state.workspace.pages[i] ?? "Page " + (i + 1));
    const nativeMode = result.cueMode === "single" || result.cueMode === "multi"
      ? result.cueMode : state.cueMode;
    const activeNativePath = typeof result.activeWorkspacePath === "string"
      ? result.activeWorkspacePath : state.workspace.activeNativePath;
    let changed = activeNativePath !== state.workspace.activeNativePath
      || nativeMode !== state.cueMode
      || pages.length !== state.workspace.pages.length
      || pages.some((name, i) => name !== state.workspace.pages[i]);
    const nativePlayers = Array.isArray(result.activePlayers) ? result.activePlayers : null;
    const playing = nativePlayers && new Set(nativePlayers
      .filter((p): p is { page: number; slot: number } =>
        p != null && typeof p.page === "number" && typeof p.slot === "number")
      .map((p) => p.page + ":" + p.slot));
    const cues = state.cues.map((cue) => {
      const running = playing ? playing.has(cue.page + ":" + cue.slot) : cue.running;
      if (cue.page !== page) {
        if (running !== cue.running) changed = true;
        return running === cue.running ? cue : { ...cue, running };
      }
      const meta = cueInfo.get(cue.slot);
      const name = meta ? (meta.empty ? "" : meta.name) : cue.name;
      const nativeThumbnail = images.get(cue.slot);
      if (name === cue.name && nativeThumbnail === cue.nativeThumbnail
        && running === cue.running) return cue;
      changed = true;
      return { ...cue, name, nativeThumbnail, running };
    });
    if (changed) {
      this.emit({ ...state, cueMode: nativeMode,
        workspace: { ...state.workspace, pages, activeNativePath }, cues });
    }
  }
  private showsDirectory = "";
  private nativeWorkspacesDirectory = "";
  private statusTimer: ReturnType<typeof setInterval> | null = null;
  private statusPolling = false;
  private zonePollTicks = 0;
  private thumbTimer: ReturnType<typeof setInterval> | null = null;
  private thumbPolling = false;
  private queue: Promise<void> = Promise.resolve();
  private renderQueue: Promise<void> = Promise.resolve();
  private renderTimer: ReturnType<typeof setTimeout> | null = null;
  private renderActive = false;
  private fxPreviewBusy = false;
  private ready = false;
  // Bumped on every disconnect so commands queued before it never replay on the new session.
  private epoch = 0;

  constructor() { if (typeof window !== "undefined") this.connect(); }
  snapshot(): StudioState { return this.state; }
  subscribe(fn: (s: StudioState) => void) { this.subs.add(fn); return () => { this.subs.delete(fn); }; }
  private emit(s: StudioState) { this.state = s; this.subs.forEach((f) => f(s)); }
  private log(message: string) {
    this.emit({ ...this.state, log: [new Date().toLocaleTimeString() + " " + message, ...this.state.log].slice(0, 45) });
  }
  private connect() {
    const socket = new WebSocket(bridgeUrl());
    this.socket = socket;
    socket.onmessage = (ev) => {
      if (this.socket !== socket) return; // reply from a superseded connection
      let p: Packet;
      try { p = JSON.parse(ev.data as string) as Packet; } catch { return; }
      if (p.type === "feedback") { this.onFeedback(p); return; }
      if (p.type === "nativeCuePlayers" && Array.isArray(p.activePlayers)) {
        const playing = new Set(p.activePlayers
          .filter((item): item is { page: number; slot: number } =>
            item != null && typeof item.page === "number" && typeof item.slot === "number")
          .map((item) => item.page + ":" + item.slot));
        const cues = this.state.cues.map((cue) => {
          const running = playing.has(cue.page + ":" + cue.slot);
          return cue.running === running ? cue : { ...cue, running };
        });
        if (cues.some((cue, i) => cue !== this.state.cues[i])) {
          this.emit({ ...this.state, cues });
        }
        return;
      }
      if (p.type === "midi" && Array.isArray(p.midi)) {
        this.onMidi(p.midi as number[]);
        return;
      }
      if (p.type === "renderState" && !p.requestId
        && p.renderId === "ZEN_Studio_Live" && p.error) {
        this.log("SDK renderer: " + String(p.error));
      }
      if (p.requestId && this.pending.has(p.requestId)) {
        const req = this.pending.get(p.requestId)!;
        if (p.type === "error") {
          this.settle(p.requestId);
          req.reject(new Error(p.error ?? "BEYOND error"));
        }
        else if (p.type === req.kind) {
          // ack only; native readback arrives later as feedback, so keep side tables a while.
          this.settle(p.requestId, 30000);
          req.resolve(p);
        }
        return;
      }
      if (p.type === "hello") {
        this.emit({ ...this.state, nativeCueAnimationWriter: p.nativeCueAnimationWriter === true });
        void this.initialize().catch((e: Error) => this.log("Bridge: " + e.message));
      }
    };
    socket.onclose = () => {
      if (this.socket !== socket) return;
      this.ready = false;
      this.epoch++;
      if (this.statusTimer) clearInterval(this.statusTimer);
      if (this.thumbTimer) clearInterval(this.thumbTimer);
      this.statusTimer = null;
      this.thumbTimer = null;
      this.thumbPolling = false;
      this.statusPolling = false;
      this.emit({ ...this.state, connected: false, nativeCueAnimationWriter: false });
      for (const [id, req] of [...this.pending]) {
        this.settle(id);
        req.reject(new Error("Windows bridge disconnected"));
      }
      this.pending.clear();
      this.pageReadbacks.clear();
      this.fxNameQueries.clear();
      this.projectorQueries.clear();
      this.cueQueries.clear();
      this.zoneQueries.clear();
      this.masterQueries.clear();
      this.laserEnabledQueries.clear();
      this.cuePages.clear();
      if (this.renderTimer) clearTimeout(this.renderTimer);
      this.renderTimer = null;
      this.renderActive = false;
      this.fxPreviewBusy = false;
      setTimeout(() => { if (this.socket === socket) this.connect(); }, 1500);
    };
    socket.onerror = () => {};
  }
  private request(type: string, data: Record<string, unknown>, kind = "ack"): Promise<Packet> {
    if (this.socket?.readyState !== WebSocket.OPEN) return Promise.reject(new Error("Windows bridge offline"));
    const requestId = this.clientTag + "_" + (++this.seq);
    if (type === "queryProjector") this.projectorQueries.set(requestId, {
      id: Number(data.id), seen: new Set<string>(),
    });
    if (type === "queryCue") {
      this.cueQueries.set(requestId, {
        page: Number(data.page), slot: Number(data.slot),
        kind: data.kind as "empty" | "playing" | "captionColor" | "caption" | "brightness",
      });
    }
    if (type === "queryObject" && typeof data.property === "string") {
      const nativeCue = /^WS\.(\d+)\.(\d+)\.(CueType|AnimationSpeed)$/.exec(data.property);
      if (nativeCue) this.cueQueries.set(requestId, { page: Number(nativeCue[1]) + 1, slot: Number(nativeCue[2]) + 1,
        kind: nativeCue[3] === "CueType" ? "cueType" : "animationSpeed" });
      const fxName = /^FX\.(\d+)\.(\d+)\.Name$/.exec(data.property);
      if (fxName) this.fxNameQueries.set(requestId, {
        layer: Number(fxName[1]) + 1, slot: Number(fxName[2]) + 1,
      });
      const zone = /^Zone\.(\d+)\.(Name|ProjectorIndex|SizeX|SizeY|PositionX|PositionY|Brightness)$/.exec(data.property);
      if (zone) this.zoneQueries.set(requestId, {
        id: Number(zone[1]) + 1,
        field: zone[2] as "Name" | "ProjectorIndex" | "SizeX" | "SizeY" | "PositionX" | "PositionY" | "Brightness",
      });
    }
    if (type === "queryObject" && data.property === "Master.Brightness") this.masterQueries.add(requestId);
    if (type === "queryObject" && data.property === "Status.LaserEnabled") this.laserEnabledQueries.add(requestId);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        const req = this.pending.get(requestId);
        if (!req) return;
        this.settle(requestId);
        req.reject(new Error("BEYOND bridge did not answer " + type + " (timeout)"));
      }, SLOW_REQUESTS.has(type) ? SLOW_REQUEST_TIMEOUT_MS : REQUEST_TIMEOUT_MS);
      this.pending.set(requestId, { kind, resolve, reject, timer });
      try {
        this.socket!.send(JSON.stringify({ protocol: PROTOCOL, type, requestId, ...data }));
      } catch (e) {
        this.settle(requestId);
        reject(e instanceof Error ? e : new Error(String(e)));
      }
    });
  }
  // One place that forgets every per-request side table, so no query keeps a dead requestId.
  private settle(requestId: string, keepReadbackMs = 0) {
    const req = this.pending.get(requestId);
    if (req) clearTimeout(req.timer);
    this.pending.delete(requestId);
    if (keepReadbackMs > 0) {
      setTimeout(() => this.settle(requestId), keepReadbackMs);
      return;
    }
    this.projectorQueries.delete(requestId);
    this.zoneQueries.delete(requestId);
    this.cueQueries.delete(requestId);
    this.masterQueries.delete(requestId);
    this.laserEnabledQueries.delete(requestId);
    this.fxNameQueries.delete(requestId);
  }

  private async initialize() {
    const sdk = await this.request("sdkStatus", {}, "sdkStatus");
    if (!sdk.loaded || !sdk.beyondReady) throw new Error("BEYOND SDK is not ready");
    const countP = Number(sdk.projectorCount ?? 0);
    const countZ = Number(sdk.zoneCount ?? 0);
    if (!countP || !countZ) throw new Error("No native projectors / zones");
    const base = blankStudio(countP, countZ);
    this.emit({
      ...base, connected: true,
      nativeCueAnimationWriter: this.state.nativeCueAnimationWriter,
      timeline: {
        ...base.timeline, playhead: Number(sdk.timelinePositionMs ?? 0) / 1000,
        length: Number(sdk.timelineDurationMs ?? 0) / 1000,
        playing: Boolean(sdk.timelinePlaying),
      },
      log: ["Native BEYOND connected, build " + String(sdk.beyondVersion)],
    });
    let programmer: Packet;
    try { programmer = await this.request("programmerState", {}, "programmerState"); }
    catch {
      const state = this.state;
      programmer = await this.request("loadProgrammer", {
        state: {
          lasers: state.lasers, groups: state.groups, presets: state.presets, cues: state.cues,
          selection: state.selection, activePresets: state.activePresets, focusedCue: state.focusedCue,
          cueMode: state.cueMode, touched: state.touched,
        },
      }, "programmerState");
    }
    this.programmerState(programmer);
    this.ready = true;
    if (!this.statusTimer) {
      this.statusTimer = setInterval(() => {
        void this.pollSdkStatus();
      }, 1000);
    }
    for (let id = 1; id <= countP; id++) {
      void this.request("queryProjector", { id }).catch((e: Error) => this.log("Projector " + id + " " + e.message));
    }
    for (let id = 1; id <= countZ; id++) {
      void this.readNativeCalibration(id)
        .catch((e: Error) => this.log("Zone " + id + " native calibration: " + e.message));
      const index = id - 1;
      for (const field of ["Name", "ProjectorIndex"] as const) {
        void this.request("queryObject", { property: "Zone." + index + "." + field })
          .catch((e: Error) => this.log("Zone " + id + " " + field + ": " + e.message));
      }
    }
    void this.request("queryObject", { property: "Master.Brightness" }).catch(() => {});
    void this.queryLaserEnabled();
    this.loadCuePage(1);
    if (!this.thumbTimer) {
      this.thumbTimer = setInterval(() => { void this.pollLiveCue(); }, 500);
    }
    void this.pollLiveCue();
    void this.refreshShows().catch((e: Error) => this.log("Studio shows: " + e.message));
    void this.refreshNativeWorkspaces().catch((e: Error) => this.log("BEYOND workspaces: " + e.message));
  }

  private async pollLiveCue() {
    if (!this.ready || this.thumbPolling || this.socket?.readyState !== WebSocket.OPEN) return;
    this.thumbPolling = true;
    try {
      await this.syncNativeThumbnails(this.state.workspace.page);
    } catch (e) {
      // The normal BEYOND connection state remains independent of the live
      // thumbnail stream, including while BEYOND restarts its MoboLaser server.
      this.log("BEYOND live Cue: " + (e instanceof Error ? e.message : String(e)));
    } finally {
      this.thumbPolling = false;
    }
  }

  private async readNativeCalibration(zoneId: number) {
    // Read original calibration from MoboLaser, without involving the UI.
    const packet = await this.request("queryNativeZoneCalibration",
      { zone: zoneId }, "nativeZoneCalibration");
    this.applyNativeCalibration(zoneId, packet);
  }

  private applyNativeCalibration(zoneId: number, packet: Packet) {
    // Native MoboLaser Y signs are authoritative; PangoScript differs.
    const ugc = packet.ugc as Record<string, unknown> | undefined;
    const mesh = packet.mesh as Record<string, unknown> | undefined;
    if (!ugc || !mesh) throw new Error("BEYOND native calibration response is incomplete");
    const nativeUgc: Partial<Record<NativeUgcField, number>> = {};
    for (const field of NATIVE_UGC_FIELDS) {
      const key = field.charAt(0).toLowerCase() + field.slice(1);
      const value = ugc[key];
      if (typeof value === "number" && Number.isFinite(value)) nativeUgc[field] = value;
    }
    const points = ["ax", "ay", "bx", "by", "cx", "cy", "dx", "dy"] as const;
    const validMesh = points.every((field) => typeof mesh[field] === "number"
      && Number.isFinite(mesh[field]));
    if (Object.keys(nativeUgc).length !== NATIVE_UGC_FIELDS.length || !validMesh) {
      throw new Error("BEYOND native UGC/Mesh fields missing");
    }
    const nativeMeshCorners = Object.fromEntries(points.map((field) =>
      [field, mesh[field] as number])) as {
      ax: number; ay: number; bx: number; by: number;
      cx: number; cy: number; dx: number; dy: number;
    };
    this.emit({ ...this.state, zones: this.state.zones.map((z) =>
      z.id === zoneId ? { ...z, nativeUgc, nativeMeshCorners } : z) });
  }

  private async readNativeMeshNodes(zoneId: number) {
    const packet = await this.request("queryNativeZoneMesh",
      { zone: zoneId }, "nativeZoneMesh");
    this.applyNativeMeshNodes(zoneId, packet);
  }

  private applyNativeMeshNodes(zoneId: number, packet: Packet) {
    const cols = Number(packet.cols), rows = Number(packet.rows);
    const nodes = packet.points as Array<{ x: number; y: number }> | undefined;
    if (!Number.isInteger(cols) || !Number.isInteger(rows)
      || !Array.isArray(nodes) || nodes.length !== cols * rows
      || !nodes.every((p) => Number.isFinite(p.x) && Number.isFinite(p.y))) {
      throw new Error("BEYOND native Mesh nodes are incomplete");
    }
    this.emit({ ...this.state, zones: this.state.zones.map((z) =>
      z.id === zoneId ? { ...z, nativeMeshGrid: {
        cols, rows, points: nodes.map((p) => ({ x: p.x, y: p.y })),
      }} : z) });
  }

  private async queryLaserEnabled() {
    await this.request("queryObject", { property: "Status.LaserEnabled" });
  }

  private async pollSdkStatus() {
    if (!this.ready || this.statusPolling || this.socket?.readyState !== WebSocket.OPEN) return;
    this.statusPolling = true;
    try {
      const sdk = await this.request("sdkStatus", {}, "sdkStatus");
      void this.queryLaserEnabled().catch(() => {});
      void this.request("queryObject", { property: "Master.Brightness" }).catch(() => {});
      // Pick up native Zone assignments changed directly in BEYOND without reload.
      this.zonePollTicks++;
      if (this.zonePollTicks % 5 === 0) {
        for (const zone of this.state.zones) {
          if (zone.nativeMeshGrid) void this.readNativeMeshNodes(zone.id)
            .catch((e: Error) => this.log("Zone " + zone.id + " native Mesh: " + e.message));
          for (const field of ["Name", "ProjectorIndex"] as const) {
            void this.request("queryObject", { property: "Zone." + (zone.id - 1) + "." + field }).catch(() => {});
          }
        }
      }
      // Reuse this existing 1 s status loop; BEYOND Projector Object Tree
      // supplies all 23 original scalar fields asynchronously over OSC.
      if (this.zonePollTicks % 20 === 0) {
        for (const projector of this.state.projectors) {
          void this.request("queryProjector", { id: projector.id })
            .catch((e: Error) => this.log("Projector " + projector.id + " readback: " + e.message));
        }
        for (const zone of this.state.zones) {
          void this.readNativeCalibration(zone.id)
            .catch((e: Error) => this.log("Zone " + zone.id + " native calibration: " + e.message));
          for (const field of ["SizeX", "SizeY", "PositionX", "PositionY", "Brightness"] as const) {
            void this.request("queryObject", { property: "Zone." + (zone.id - 1) + "." + field })
              .catch((e: Error) => this.log("Zone " + zone.id + " native readback: " + e.message));
          }
        }
      }
      const state = this.state;
      const nextTimeline = {
        ...state.timeline,
        playing: typeof sdk.timelinePlaying === "boolean" ? sdk.timelinePlaying : state.timeline.playing,
        playhead: typeof sdk.timelinePositionMs === "number" ? sdk.timelinePositionMs / 1000 : state.timeline.playhead,
        length: typeof sdk.timelineDurationMs === "number" ? sdk.timelineDurationMs / 1000 : state.timeline.length,
      };
      const ms = Number(sdk.timecodeMs);
      const nextTimecode = Number.isFinite(ms) && ms >= 0
        ? { ...state.timecode, frames: Math.round(ms * state.timecode.fps / 1000),
            sync: state.timecode.source === "internal" ? state.timecode.sync : "locked" as const }
        : state.timecode;
      const online = sdk.beyondReady === true;
      if (online !== state.connected
          || nextTimeline.playing !== state.timeline.playing
          || nextTimeline.playhead !== state.timeline.playhead
          || nextTimeline.length !== state.timeline.length
          || nextTimecode.frames !== state.timecode.frames
          || nextTimecode.sync !== state.timecode.sync) {
        this.emit({ ...state, connected: online, timeline: nextTimeline, timecode: nextTimecode });
      }
    } catch (error) {
      if (this.socket?.readyState === WebSocket.OPEN) {
        this.log("BEYOND status: " + (error as Error).message);
      }
    } finally {
      this.statusPolling = false;
    }
  }

  private async refreshShows() {
    const packet = await this.request("listShows", {}, "showList");
    this.showsDirectory = String(packet.directory);
    const names = packet.names as string[];
    this.emit({
      ...this.state,
      workspace: {
        ...this.state.workspace,
        recent: names.map((name) => name + ".zenlaser"),
      },
    });
  }

  private async refreshNativeWorkspaces() {
    const packet = await this.request("listNativeWorkspaces", {}, "nativeWorkspaceList");
    this.nativeWorkspacesDirectory = String(packet.directory);
    this.emit({
      ...this.state,
      workspace: {
        ...this.state.workspace,
        nativeWorkspaces: packet.names as string[],
      },
    });
  }

  private async openNativeWorkspace(name: string) {
    if (!this.nativeWorkspacesDirectory) await this.refreshNativeWorkspaces();
    if (!this.state.workspace.nativeWorkspaces?.includes(name)) {
      throw new Error("BEYOND Workspace not found: " + name);
    }
    const path = this.nativeWorkspacesDirectory + "/" + name;
    // Existing core OpenWorkspace sends BEYOND's official OSC LoadWorkspace
    // request. An OSC send acknowledgement is NOT confirmation of full load.
    await this.command("openWorkspace", { path });
    this.log("BEYOND LoadWorkspace requested: " + name);
  }

  private async studioShowPath(fileName: string): Promise<string> {
    if (!this.showsDirectory) await this.refreshShows();
    return this.showsDirectory + "/" + fileName;
  }

  private async saveStudioShow(name: string) {
    const fileName = name + ".zenlaser";
    const path = await this.studioShowPath(fileName);
    const workspace = { ...this.state.workspace, name, path, dirty: false };
    // The fast-changing rendered Frame preview is not part of a Studio Show.
    const { fxFramePreview: _preview, ...persisted } = this.state;
    const savedState = { ...persisted, workspace };
    await this.request("saveShow", { path, state: savedState }, "showSaved");
    this.emit({
      ...savedState,
      workspace: {
        ...workspace,
        autosave: new Date().toLocaleTimeString(),
        recent: [fileName, ...this.state.workspace.recent.filter((item) => item !== fileName)],
      },
    });
  }

  private async loadStudioShow(fileName: string) {
    const name = fileName.replace(/\.zenlaser$/, "");
    const path = await this.studioShowPath(name + ".zenlaser");
    const result = await this.request("loadShow", { path }, "showLoaded");
    const saved = result.state as StudioState;
    if (!saved || !Array.isArray(saved.lasers) || !Array.isArray(saved.cues)
        || !Array.isArray(saved.shapes) || !Array.isArray(saved.zones)) {
      throw new Error("This Studio show has no valid Studio state");
    }
    const original = this.state;
    const program = await this.request("loadProgrammer", {
      state: {
        lasers: saved.lasers, groups: saved.groups, presets: saved.presets,
        cues: saved.cues, selection: saved.selection,
        activePresets: saved.activePresets, focusedCue: saved.focusedCue,
        cueMode: saved.cueMode, touched: saved.touched,
      },
    }, "programmerState");
    this.emit({
      ...saved,
      connected: true,
      projectors: original.projectors,
      safety: {
        ...saved.safety,
        outputEnabled: original.safety.outputEnabled,
        blackout: original.safety.blackout,
      },
      workspace: {
        ...saved.workspace,
        name, path, dirty: false,
        recent: original.workspace.recent,
        nativeWorkspaces: original.workspace.nativeWorkspaces,
      },
    });
    this.programmerState(program);
    this.scheduleRender();
  }

  private loadCuePage(page: number) {
    if (this.cuePages.has(page)) return;
    this.cuePages.add(page);
    for (let slot = 1; slot <= 40; slot++) {
      void this.request("queryCue", { page, slot, kind: "empty" }).catch(() => {});
    }
  }

  private programmerState(packet: Packet) {
    const p = packet.state as Partial<StudioState> | undefined;
    if (!p) return;
    this.emit({
      ...this.state,
      lasers: p.lasers ?? this.state.lasers,
      groups: p.groups ?? this.state.groups,
      presets: p.presets ?? this.state.presets,
      cues: p.cues?.map((cue) => {
        const old = this.state.cues.find((c) => c.page === cue.page && c.slot === cue.slot);
        // BEYOND's original Cue caption and color are authoritative for
        // populated native cells. A later Studio programmer update must not
        // paint its older local copy over a newly renamed native Cue.
        return old ? { ...cue,
          ...(old.nativeThumbnail || old.nativeCueType !== undefined
            ? { name: old.name, color: old.color } : {}),
          nativeCueType: old.nativeCueType,
          nativeBrightness: old.nativeBrightness,
          nativeAnimationSpeed: old.nativeAnimationSpeed,
          nativeThumbnail: old.nativeThumbnail } : cue;
      }).concat(this.state.cues.filter((old) =>
        !p.cues!.some((cue) => cue.page === old.page && cue.slot === old.slot))) ?? this.state.cues,
      selection: p.selection ?? this.state.selection,
      touched: p.touched ?? this.state.touched,
      cueMode: p.cueMode ?? this.state.cueMode,
      focusedCue: p.focusedCue ?? this.state.focusedCue,
      activePresets: p.activePresets ?? this.state.activePresets,
    });
  }

  private onMidi(midi: number[]) {
    if (midi.length < 3) return;
    const [status, note, rawValue] = midi.map((v) => v & 0xff);
    const command = status & 0xf0;
    const channel = (status & 0x0f) + 1;
    const isOff = command === 0x80 || (command === 0x90 && rawValue === 0);
    if (channel === 2 && (command === 0x90 || command === 0x80)
        && note >= 1 && note <= 64) {
      const layer = Math.ceil(note / 16) as Layer;
      const slot = (note - 1) % 16 + 1;
      const feedback = FX_FEEDBACK[layer];
      const value = isOff ? 0 : rawValue;
      const playing = value === feedback.playing;
      const used = playing || value === feedback.used || value === feedback.focused;
      this.emit({
        ...this.state,
        quickfx: this.state.quickfx.map((fx) => fx.layer === layer && fx.slot === slot
          ? { ...fx, playing, used }
          : fx),
      });
    } else if (channel === 1 && (command === 0x90 || command === 0x80)) {
      const slot = MAIN_GRID_NOTES.indexOf(note as typeof MAIN_GRID_NOTES[number]) + 1;
      const page = this.state.workspace.page;
      if (slot < 1 || slot > 40 || !this.ready) return;
      // MIDI on/off alone is not a reliable playback flag. Confirm with BEYOND.
      void this.request("queryCue", { page, slot, kind: "playing" }).catch(() => {});
    }
  }

  private onFeedback(packet: Packet) {
    const items = packet.items as Array<{ key: string; value: number | string | boolean }> | undefined;
    if (!Array.isArray(items)) return;
    let state = this.state;
    for (const item of items) {
      const prefix = "/beyond-studio/query/";
      if (!item.key.startsWith(prefix)) continue;
      const tail = item.key.slice(prefix.length);
      const requestId = tail.split("/")[0];
      if (!requestId.startsWith(this.clientTag + "_")) continue;
      const nativePage = this.pageReadbacks.get(requestId);
      if (nativePage && typeof item.value === "number" && Number.isInteger(item.value)) {
        this.pageReadbacks.delete(requestId);
        nativePage(item.value);
        continue;
      }

      // The BEYOND Object Tree exposes WS.<page>.<slot>.Caption as OSC text.
      // Keep authoritative labels, rather than pretending every Cue is "Cue N".
      if (typeof item.value === "string") {
        const fx = this.fxNameQueries.get(requestId);
        if (fx) {
          this.fxNameQueries.delete(requestId);
          state = { ...state, quickfx: state.quickfx.map((q) =>
            q.layer === fx.layer && q.slot === fx.slot
              ? { ...q, name: item.value as string, used: q.playing || (item.value as string).trim().length > 0 } : q) };
          continue;
        }
        const zone = this.zoneQueries.get(requestId);
        if (zone?.field === "Name") {
          this.zoneQueries.delete(requestId);
          state = { ...state, zones: state.zones.map((z) =>
            z.id === zone.id ? { ...z, name: item.value as string } : z) };
          continue;
        }
        const query = this.cueQueries.get(requestId);
        if (query?.kind === "caption") {
          this.cueQueries.delete(requestId);
          state = { ...state, cues: state.cues.map((cue) =>
            cue.page === query.page && cue.slot === query.slot
              ? { ...cue, name: item.value as string }
              : cue,
          ) };
        }
        continue;
      }
      if (typeof item.value !== "number" || !Number.isFinite(item.value)) continue;
      const field = tail.split("/").at(-1);
      const v = item.value;
      const projectorQuery = this.projectorQueries.get(requestId);
      if (projectorQuery && tail.startsWith(requestId + "/projector/" + projectorQuery.id + "/")) {
        const id = projectorQuery.id;
        if (field) projectorQuery.seen.add(field);
        if (projectorQuery.seen.size >= 23) this.projectorQueries.delete(requestId);
        state = { ...state, projectors: state.projectors.map((p) => {
          if (p.id !== id) return p;
          switch (field) {
            case "Connected": return { ...p, online: v > 0.5 };
            case "Serial": return { ...p, serial: String(Math.round(v)) };
            case "DefaultSampleRate": return { ...p, scanRate: v > 0 ? v : 0 };
            case "SizeX": return { ...p, sizeX: v / 100 };
            case "SizeY": return { ...p, sizeY: v / 100 };
            case "PositionX": return { ...p, posX: v / 100 };
            case "PositionY": return { ...p, posY: v / 100 };
            case "SwapXY": return { ...p, swapXY: v > 0.5 };
            case "InvertX": return { ...p, invX: v > 0.5 };
            case "InvertY": return { ...p, invY: v > 0.5 };
            case "MaxRed": return { ...p, colorLevels: { ...p.colorLevels, r: v / 100 } };
            case "MaxGreen": return { ...p, colorLevels: { ...p.colorLevels, g: v / 100 } };
            case "MaxBlue": return { ...p, colorLevels: { ...p.colorLevels, b: v / 100 } };
            case "ColorShift": return { ...p, colorShiftScalar: v };
            case "PreRotation": return { ...p, nativeReadback: { ...p.nativeReadback, preRotation: v } };
            case "PostRotation": return { ...p, nativeReadback: { ...p.nativeReadback, postRotation: v } };
            case "IdleCenterOffsetX": return { ...p, nativeReadback: { ...p.nativeReadback, idleCenterOffsetX: v } };
            case "IdleCenterOffsetY": return { ...p, nativeReadback: { ...p.nativeReadback, idleCenterOffsetY: v } };
            case "MaxSampleRate": return { ...p, nativeReadback: { ...p.nativeReadback, maxSampleRate: v } };
            case "MinimumPoints": return { ...p, nativeReadback: { ...p.nativeReadback, minimumPoints: v } };
            case "MinRed": return { ...p, nativeReadback: { ...p.nativeReadback, minRed: v / 100 } };
            case "MinGreen": return { ...p, nativeReadback: { ...p.nativeReadback, minGreen: v / 100 } };
            case "MinBlue": return { ...p, nativeReadback: { ...p.nativeReadback, minBlue: v / 100 } };
            default: return p;
          }
        }) };
      } else if (this.masterQueries.has(requestId)) {
        this.masterQueries.delete(requestId);
        state = { ...state, master: { ...state.master, brightness: v / 100 } };
      } else if (this.laserEnabledQueries.has(requestId)) {
        this.laserEnabledQueries.delete(requestId);
        state = { ...state, safety: { ...state.safety, outputEnabled: v > 0.5 } };
      } else if (this.zoneQueries.has(requestId)) {
        const zone = this.zoneQueries.get(requestId)!;
        this.zoneQueries.delete(requestId);
        if (zone.field === "ProjectorIndex") {
          // BEYOND Object Tree exposes 1-based ProjectorIndex; it is one
          // native projector per zone, unlike Studio's local multi routing.
          const projector = Math.round(v);
          const ids = projector > 0 && projector <= state.projectors.length ? [projector] : [];
          state = { ...state, zones: state.zones.map((z) =>
            z.id === zone.id ? { ...z, projectorIds: ids,
              routing: ids.length ? "Projector " + projector : "" } : z) };
        } else {
          const field = ({
            SizeX: "sizeX", SizeY: "sizeY", PositionX: "positionX",
            PositionY: "positionY", Brightness: "brightness",
          } as const)[zone.field as "SizeX" | "SizeY" | "PositionX" | "PositionY" | "Brightness"];
          state = { ...state, zones: state.zones.map((z) =>
            z.id === zone.id ? { ...z, nativeReadback: { ...z.nativeReadback, [field]: v } } : z) };
        }
      } else if (this.cueQueries.has(requestId)) {
        const query = this.cueQueries.get(requestId)!;
        this.cueQueries.delete(requestId);
        state = { ...state, cues: state.cues.map((cue) => {
          if (cue.page !== query.page || cue.slot !== query.slot) return cue;
          if (query.kind === "playing") return { ...cue, running: v > 0.5 };
          if (query.kind === "brightness") return { ...cue, nativeBrightness: v };
          if (query.kind === "cueType") return { ...cue, nativeCueType: Math.round(v) };
          if (query.kind === "animationSpeed") return { ...cue, nativeAnimationSpeed: v };
          if (query.kind === "captionColor") {
            const rgb = Math.round(v) & 0xffffff;
            const hex = (n: number) => n.toString(16).padStart(2, "0");
            return { ...cue, color: "#" + hex(rgb & 0xff) + hex((rgb >>> 8) & 0xff) + hex((rgb >>> 16) & 0xff) };
          }
          return v < 0.5 ? { ...cue, name: cue.name || "Cue " + cue.slot, color: cue.color || "#3b7bff", shape: "point" } : cue;
        }) };
        if (query.kind === "empty" && v < 0.5) {
          void this.request("queryCue", { page: query.page, slot: query.slot, kind: "playing" }).catch(() => {});
          void this.request("queryCue", { page: query.page, slot: query.slot, kind: "captionColor" }).catch(() => {});
          void this.request("queryCue", { page: query.page, slot: query.slot, kind: "caption" }).catch(() => {});
          void this.request("queryCue", { page: query.page, slot: query.slot, kind: "brightness" }).catch(() => {});
          void this.request("queryObject", { property: "WS." + (query.page - 1) + "." + (query.slot - 1) + ".CueType" }).catch(() => {});
          void this.request("queryObject", { property: "WS." + (query.page - 1) + "." + (query.slot - 1) + ".AnimationSpeed" }).catch(() => {});
        }
      }
    }
    if (state !== this.state) this.emit(state);
  }

  // Use BEYOND's native Win32 SDK Zone Image and the existing Rust Shape->FX->BAM->Safety pipeline.
  // The Projector's real output enable is never changed by frame editing.
  private scheduleRender() {
    if (this.renderTimer) clearTimeout(this.renderTimer);
    this.renderTimer = setTimeout(() => {
      this.renderTimer = null;
      this.renderQueue = this.renderQueue.then(() => this.syncRender()).catch((e: Error) => {
        this.log("SDK renderer: " + e.message);
      });
    }, 80);
  }
  private async syncRender() {
    if (!this.ready) return;
    const imageName = "ZEN_Studio_Live";
    const renderId = imageName;
    if (!this.state.shapes.length) {
      if (this.renderActive) {
        await this.request("stopRender", { renderId }, "renderState");
        await this.request("deleteSdkImage", { imageName });
        this.renderActive = false;
      }
      return;
    }
    const selected = this.state.lasers.filter((l) => this.state.selection.includes(l.id));
    const zones = [...new Set(
      selected.length ? selected.flatMap((l) => l.zoneIds) : [this.state.zones[0]?.id ?? 1],
    )].filter((id) => this.state.zones.some((z) => z.id === id));
    if (!zones.length) throw new Error("No matching BEYOND zone for the SDK image");
    const zone = this.state.zones.find((z) => z.id === zones[0])!;
    const packet = await this.request("startRender", {
      renderId, imageName, primaryZone: zones[0], zones,
      shapes: this.state.shapes,
      fx: this.state.fx,
      bam: this.state.safety.bam ? zone.bam : null,
      safety: { safeArea: this.state.safety.safeArea, masks: this.state.safety.masks },
      bpm: 120, fps: 25,
      frame: this.state.frame,
    }, "renderState");
    if (packet.error) throw new Error(String(packet.error));
    this.renderActive = true;
  }

  send(cmd: Command): void {
    if (!this.ready || this.socket?.readyState !== WebSocket.OPEN) {
      this.log("Offline: " + cmd.t);
      this.fail("BEYOND 離線，指令沒有送出（" + cmd.t + "）");
      return;
    }
    if (cmd.t === "queryNativeFxNames" || cmd.t === "previewFxFrame") {
      // Read-only native queries never queue ahead of live controls.
      void this.dispatch(cmd).catch((e: Error) => this.log(cmd.t + ": " + e.message));
      return;
    }
    const epoch = this.epoch;
    this.queue = this.queue.then(() => {
      if (epoch !== this.epoch) throw new Error("dropped, bridge reconnected before it ran");
      return this.dispatch(cmd);
    }).catch((e: Error) => { this.log(cmd.t + ": " + e.message); this.fail(e.message); });
  }
  private fail(text: string) {
    this.emit({ ...this.state, engineError: { text, at: Date.now() } });
  }
  private async command(op: string, args?: unknown) {
    await this.request("command", { command: args === undefined ? { op } : { op, args } });
  }
  private async programmer(cmd: Command) {
    const state = await this.request("programmerCommand", { command: cmd }, "programmerState");
    this.programmerState(state);
  }
  private apply(cmd: Command) {
    const s = reduce(this.state, cmd);
    this.emit(NO_DIRTY.has(cmd.t) ? s : { ...s, workspace: { ...s.workspace, dirty: true } });
  }
  private async dispatch(cmd: Command) {
    const c = (op: string, args?: unknown) => this.command(op, args);
    switch (cmd.t) {
      case "selectLasers": case "saveGroup": case "setPosition": case "setAttr":
      case "applyPreset": case "storePreset": case "presetOp": case "movePreset":
      case "focusCue": case "setLaserZones":
      case "undo": case "redo": case "clear": case "clearAll":
        await this.programmer(cmd); return;
      case "cueOp": {
        if (cmd.op === "rename") {
          if (!cmd.name?.trim()) throw new Error("Native Cue caption cannot be empty");
          // The same native setter as the Cue Editor: the programmer's
          // local-only rename never changed the actual BEYOND Grid.
          await this.request("setCueCaption", {
            page: cmd.page, slot: cmd.slot, caption: cmd.name,
          });
          // BEYOND is authoritative: don't paint the local name until the
          // original Cue grid reports the changed caption.
          await this.request("queryCue", {
            page: cmd.page, slot: cmd.slot, kind: "caption",
          });
          await this.syncNativeThumbnails(cmd.page);
          return;
        }
        if (cmd.op === "store" || cmd.op === "update") {
          // Native Store: bake the current Studio shapes + FX into BEYOND by
          // replacing an existing (placeholder) Cue. The bridge selects the page
          // by name, refuses empty cells and verifies no other cell changed.
          const target = this.state.cues.find((q) => q.page === cmd.page && q.slot === cmd.slot);
          if (!target || (!target.name && !target.nativeThumbnail)) {
            throw new Error("BEYOND 空格不能直接存：先在這格放一個占位 Cue，再按 Store");
          }
          if (!this.state.shapes.length) throw new Error("Studio 目前沒有圖形可以存");
          const name = cmd.name?.trim() || target.name || "Cue " + cmd.slot;
          await this.request("storeNativeCueIlda", {
            page: cmd.page, slot: cmd.slot, name, frames: 60, fps: 30,
            startTimeSeconds: 0, bpm: this.state.master.bpm,
            shapes: this.state.shapes, fx: this.state.fx.filter((f) => f.enabled), frame: this.state.frame,
          }, "nativeCueStored");
          await this.syncNativeThumbnails(cmd.page);
          this.log(`Stored ${name} into BEYOND page ${cmd.page} cell ${cmd.slot}`);
          return;
        }
        // Other operations still manage the Studio programmer only.
        await this.programmer(cmd);
        return;
      }
      case "previewFxFrame": {
        if (this.fxPreviewBusy) return;
        if (!this.state.shapes.length) {
          this.emit({ ...this.state, fxFramePreview: { timeMs: cmd.timeMs, points: [] } });
          return;
        }
        this.fxPreviewBusy = true;
        try {
          const selected = this.state.lasers.filter((laser) =>
            this.state.selection.includes(laser.id));
          const zoneId = selected[0]?.zoneIds[0] ?? this.state.zones[0]?.id;
          const zone = this.state.zones.find((item) => item.id === zoneId);
          const packet = await this.request("previewFxFrame", {
            shapes: this.state.shapes, fx: this.state.fx,
            frame: this.state.frame, timeSeconds: cmd.timeMs / 1000, bpm: 120,
            bam: this.state.safety.bam ? zone?.bam ?? null : null,
            safety: { safeArea: this.state.safety.safeArea, masks: this.state.safety.masks },
          }, "fxFramePreview");
          if (!Array.isArray(packet.points)) throw new Error("Rust FX Frame unavailable");
          this.emit({ ...this.state, fxFramePreview: {
            timeMs: cmd.timeMs,
            points: packet.points as { x: number; y: number; color: number }[],
          } });
        } finally {
          this.fxPreviewBusy = false;
        }
        return;
      }
      case "queryNativeFxNames": {
        // Native Object Tree names, one row at a time. The read is kept off
        // the performance page until its FX panel is actually opened.
        const layer = cmd.layer;
        if (!Number.isInteger(layer) || layer < 1 || layer > 4) return;
        for (let slot = 1; slot <= 16; slot++) {
          try {
            await this.request("queryObject", {
              property: "FX." + (layer - 1) + "." + (slot - 1) + ".Name",
            });
          } catch (error) {
            this.log("FX name " + layer + "/" + slot + ": " + (error as Error).message);
          }
        }
        return;
      }
      case "setCue": {
        if (cmd.patch.nativeBrightness !== undefined) {
          await this.request("setCueBrightness", {
            page: cmd.page, slot: cmd.slot, brightness: cmd.patch.nativeBrightness,
          });
        }
        if (cmd.patch.nativeAnimationSpeed !== undefined) {
          await this.request("setObject", {
            property: "WS." + (cmd.page - 1) + "." + (cmd.slot - 1) + ".AnimationSpeed",
            value: cmd.patch.nativeAnimationSpeed,
          });
        }
        if (cmd.patch.name !== undefined) {
          await this.request("setCueCaption", {
            page: cmd.page, slot: cmd.slot, caption: cmd.patch.name,
          });
        }
        if (cmd.patch.color !== undefined) {
          const hex = cmd.patch.color;
          if (!/^#[0-9a-f]{6}$/i.test(hex)) throw new Error("Cue caption color must be #RRGGBB");
          const rgb = parseInt(hex.slice(1), 16);
          const gdiColor = ((rgb & 0xff) << 16) | (rgb & 0xff00) | ((rgb >>> 16) & 0xff);
          await this.request("setCueCaptionColor", {
            page: cmd.page, slot: cmd.slot, color: gdiColor,
          });
        }
        const { nativeBrightness, nativeAnimationSpeed, ...programmerPatch } = cmd.patch;
        if (Object.keys(programmerPatch).length > 0) {
          await this.programmer({ ...cmd, patch: programmerPatch });
        }
        if (nativeBrightness !== undefined) {
          void this.request("queryCue", {
            page: cmd.page, slot: cmd.slot, kind: "brightness",
          }).catch((e: Error) => this.log("Cue brightness readback: " + e.message));
        }
        if (nativeAnimationSpeed !== undefined) {
          void this.request("queryObject", {
            property: "WS." + (cmd.page - 1) + "." + (cmd.slot - 1) + ".AnimationSpeed",
          }).catch((e: Error) => this.log("Cue speed readback: " + e.message));
        }
        if (cmd.patch.name !== undefined) {
          void this.request("queryCue", {
            page: cmd.page, slot: cmd.slot, kind: "caption",
          }).catch((e: Error) => this.log("Cue name readback: " + e.message));
        }
        if (cmd.patch.color !== undefined) {
          void this.request("queryCue", {
            page: cmd.page, slot: cmd.slot, kind: "captionColor",
          }).catch((e: Error) => this.log("Cue caption readback: " + e.message));
        }
        return;
      }
      case "loadNativeCuePoints": {
        try {
          const packet = await this.request("queryNativeCueRawFrames", {
            page: cmd.page, slot: cmd.slot,
          }, "nativeCueRawFrames");
          if (!Array.isArray(packet.frames)) {
            throw new Error("BEYOND did not provide native Cue vector Frames");
          }
          this.emit({ ...this.state, nativeCueVectors: {
            page: cmd.page, slot: cmd.slot,
            frames: packet.frames as NativeCueVectorFrame[],
          }, nativeCuePointError: undefined });
        } catch (error) {
          this.emit({ ...this.state, nativeCuePointError: (error as Error).message });
        }
        return;
      }
      case "updateNativeCueAnimation": {
        if (!this.state.shapes.length) throw new Error("Studio has no shapes to bake into the Cue");
        try {
          const written = await this.request("updateNativeCueAnimation", {
            page: cmd.page, slot: cmd.slot,
            startTimeSeconds: cmd.timeMs / 1000, fps: cmd.fps,
            shapes: this.state.shapes, fx: this.state.fx,
            frame: this.state.frame, bpm: cmd.bpm ?? 120,
            // BEYOND applies its own projection Zone geometry, BAM and
            // safety after a native Cue Frame is rendered. Do not bake them
            // into source points and accidentally apply them twice.
            bam: null, safety: null,
          }, "nativeCueAnimationUpdated");
          const total = Number(written.framesWritten);
          if (!Number.isInteger(total) || total < 1) {
            throw new Error("BEYOND returned no native animation Frames");
          }
          const readback = await this.request("queryNativeCueRawFrames", {
            page: cmd.page, slot: cmd.slot,
          }, "nativeCueRawFrames");
          if (!Array.isArray(readback.frames) || readback.frames.length !== total) {
            throw new Error("BEYOND original animation Frame count did not match update");
          }
          this.emit({ ...this.state,
            nativeCueVectors: {
              page: cmd.page, slot: cmd.slot,
              frames: readback.frames as NativeCueVectorFrame[],
            }, nativeCuePointError: undefined,
          });
          this.log("BEYOND Cue " + cmd.page + "." + cmd.slot +
            " 原生動畫完成：" + total + " Frames，" + Number(written.pointsWritten) + " 掃描點");
          try {
            const image = await this.request("queryNativeCueFrame", {
              page: cmd.page, slot: cmd.slot, timeMs: 0,
            }, "nativeCueFrame");
            if (typeof image.pngBase64 === "string") {
              this.emit({ ...this.state, cues: this.state.cues.map(cue =>
                cue.page === cmd.page && cue.slot === cmd.slot
                  ? { ...cue, nativeThumbnail: "data:image/png;base64," + image.pngBase64 }
                  : cue),
              });
            }
          } catch (error) {
            this.log("Native animation updated; thumbnail: " + (error as Error).message);
          }
        } catch (error) {
          this.emit({ ...this.state, nativeCuePointError: (error as Error).message });
        }
        return;
      }
      case "updateNativeCueFrame": {
        if (!this.state.shapes.length) throw new Error("Studio has no shapes to write into native Cue");
        try {
          await this.request("updateNativeCueFrame", {
            page: cmd.page, slot: cmd.slot, frameIndex: cmd.frame,
            shapes: this.state.shapes, fx: this.state.fx,
            frame: this.state.frame, timeSeconds: cmd.timeMs / 1000,
            bpm: cmd.bpm ?? 120,
            // BEYOND applies its own projection Zone geometry, BAM and
            // safety after a native Cue Frame is rendered. Do not bake them
            // into source points and accidentally apply them twice.
            bam: null, safety: null,
          });
          const packet = await this.request("queryNativeCueRawFrames", {
            page: cmd.page, slot: cmd.slot,
          }, "nativeCueRawFrames");
          if (!Array.isArray(packet.frames)) throw new Error("Native Frame readback unavailable");
          const updated = (packet.frames as NativeCueVectorFrame[])
            .find(frame => frame.index === cmd.frame);
          if (!updated?.pointCount || !updated.points?.length) {
            throw new Error("BEYOND native Frame write did not return valid scan points");
          }
          this.emit({ ...this.state, nativeCueVectors: {
            page: cmd.page, slot: cmd.slot,
            frames: packet.frames as NativeCueVectorFrame[],
          }, nativeCuePointError: undefined });
          this.log("BEYOND Cue " + cmd.page + "." + cmd.slot +
            " Frame " + cmd.frame + " 原生讀回 " + updated.pointCount + " 點");
          try {
            const image = await this.request("queryNativeCueFrame", {
              page: cmd.page, slot: cmd.slot, timeMs: 0,
            }, "nativeCueFrame");
            if (typeof image.pngBase64 === "string") {
              const dataUrl = "data:image/png;base64," + image.pngBase64;
              this.emit({ ...this.state,
                cues: this.state.cues.map(cue =>
                  cue.page === cmd.page && cue.slot === cmd.slot
                    ? { ...cue, nativeThumbnail: dataUrl } : cue),
              });
            }
          } catch (error) {
            this.log("Native Frame updated; thumbnail refresh: " + (error as Error).message);
          }
        } catch (error) {
          this.emit({ ...this.state, nativeCuePointError: (error as Error).message });
        }
        return;
      }
      case "insertNativeCuePoint":
      case "deleteNativeCuePoint":
      case "setNativeCuePoint": {
        const { t: _t, ...point } = cmd;
        try {
          await this.request(cmd.t, point);
          const packet = await this.request("queryNativeCueRawFrames", {
            page: cmd.page, slot: cmd.slot,
          }, "nativeCueRawFrames");
          if (!Array.isArray(packet.frames)) throw new Error("Native Cue readback unavailable");
          this.emit({ ...this.state, nativeCueVectors: {
            page: cmd.page, slot: cmd.slot,
            frames: packet.frames as NativeCueVectorFrame[],
          }, nativeCuePointError: undefined });
          // The original BEYOND image has changed: re-read its native
          // time-zero thumbnail without restarting the playing Cue.
          try {
            const image = await this.request("queryNativeCueFrame", {
              page: cmd.page, slot: cmd.slot, timeMs: 0,
            }, "nativeCueFrame");
            if (typeof image.pngBase64 === "string") {
              const dataUrl = "data:image/png;base64," + image.pngBase64;
              const preview = this.state.nativeFramePreview;
              const active = preview?.page === cmd.page && preview.slot === cmd.slot;
              this.emit({
                ...this.state,
                cues: this.state.cues.map((cue) =>
                  cue.page === cmd.page && cue.slot === cmd.slot
                    ? { ...cue, nativeThumbnail: dataUrl } : cue),
                nativeFramePreview: active && preview.timeMs === 0
                  ? { ...preview, dataUrl } : preview,
              });
              if (active && preview.timeMs !== 0) {
                const timeline = await this.request("queryNativeCueFrame", {
                  page: cmd.page, slot: cmd.slot, timeMs: preview.timeMs,
                }, "nativeCueFrame");
                if (typeof timeline.pngBase64 === "string") {
                  this.emit({ ...this.state, nativeFramePreview: {
                    ...preview, dataUrl: "data:image/png;base64," + timeline.pngBase64,
                  } });
                }
              }
            }
          } catch (error) {
            this.log("Native Cue preview: " + (error as Error).message);
          }
        } catch (error) {
          this.emit({ ...this.state, nativeCuePointError: (error as Error).message });
        }
        return;
      }
      case "previewNativeCueFrame": {
        const result = await this.request("queryNativeCueFrame", {
          page: cmd.page, slot: cmd.slot, timeMs: cmd.timeMs,
        }, "nativeCueFrame");
        if (typeof result.pngBase64 !== "string") {
          throw new Error("BEYOND did not return native Frame PNG");
        }
        this.emit({ ...this.state, nativeFramePreview: {
          page: cmd.page, slot: cmd.slot, timeMs: cmd.timeMs,
          dataUrl: "data:image/png;base64," + result.pngBase64,
        } });
        return;
      }
      case "playCue": await c("playCue", { page: cmd.page, slot: cmd.slot, action: cmd.how }); break;
      case "stopCue": await c("stopCue", { page: cmd.page, slot: cmd.slot }); break;
      case "stopAll":
        await c("stopAll");
        if (this.renderActive) {
          const imageName = "ZEN_Studio_Live";
          await this.request("stopRender", { renderId: imageName }, "renderState");
          await this.request("deleteSdkImage", { imageName });
          this.renderActive = false;
        }
        break;
      case "setCueMode": await c("setCueMode", cmd.mode === "single" ? "one" : "multi"); break;
      case "setPage": {
        // The native OSC Object Tree ACK alone is not a page change: on
        // BEYOND 5.5, writing a lower Grid.PageIndex sometimes does nothing.
        // Verify the actual value and fall back to BEYOND Talk navigation.
        const target = cmd.page - 1;
        if (target < 0 || target >= this.state.workspace.pages.length) {
          throw new Error("BEYOND page outside native Workspace");
        }
        let actual = await this.readNativePageIndex();
        if (actual !== target) {
          await this.request("setObject", {
            property: "Grid.PageIndex", value: target,
          });
          actual = await this.readNativePageIndex();
        }
        // Native SelectNext/PrevPageGrid1 is the reliable route when the
        // direct setter reports success but the BEYOND Grid did not move.
        let steps = 0;
        while (actual !== target && steps++ < this.state.workspace.pages.length) {
          const direction = target > actual ? "next" : "prev";
          await c("navigatePage", direction);
          const readback = await this.readNativePageIndex();
          if (readback === actual) {
            throw new Error("BEYOND did not change native Grid page");
          }
          actual = readback;
        }
        if (actual !== target) throw new Error("BEYOND native page did not match requested page");
        window.localStorage.setItem("beyondActivePage", String(cmd.page));
        this.ensureCuePage(cmd.page);
        this.loadCuePage(cmd.page);
        void this.pollLiveCue();
        break;
      }
      case "setZoneGeometry": await c("setZoneGeometry", { zone: cmd.zone, key: cmd.key, value: cmd.value }); break;
      case "setZoneMesh": {
        const z = this.state.zones.find((x) => x.id === cmd.zone);
        await c("setZoneMesh", { zone: cmd.zone, cols: cmd.cols ?? z?.mesh.cols ?? 2,
          rows: cmd.rows ?? z?.mesh.rows ?? 2, points: cmd.points });
        break;
      }
      case "setZone": {
        if (cmd.patch.enabled !== undefined) await c("setZoneMute", { zone: cmd.zone, muted: !cmd.patch.enabled });
        for (const [key, value] of Object.entries(cmd.patch.live ?? {})) {
          await c("setZoneLive", { zone: cmd.zone, key, value });
        }
        break;
      }
      case "resetLive": await c("resetZoneLive", { ids: cmd.ids }); break;
      case "setProjector": {
        if (Object.keys(cmd.patch).some((key) => ["enabled", "name", "serial", "online"].includes(key))) {
          throw new Error("That projector field is not a native BEYOND setter");
        }
        await this.request("projectorPatch", { id: cmd.id, patch: cmd.patch });
        // OSC ACK only acknowledges dispatch; an offline projector can ignore
        // the command. Never fake success in the Studio Projector values.
        await this.request("queryProjector", { id: cmd.id });
        return;
      }
      case "setSafety": {
        if (cmd.patch.audienceScanning !== undefined) {
          throw new Error("Audience-scanning enable is not wired to the hardware safety system");
        }
        const { outputEnabled, blackout, ...localPatch } = cmd.patch;
        if (outputEnabled !== undefined) {
          await c("setOutputEnabled", outputEnabled);
          // SDK success means the command arrived, not that the laser enable state changed.
          // The real state is read back from Status.LaserEnabled, discovered by BeyondWing.
          await this.queryLaserEnabled();
        }
        if (blackout === true) {
          if (this.renderTimer) clearTimeout(this.renderTimer);
          this.renderTimer = null;
          await this.renderQueue;
          // Always stop the Studio SDK stream, even when this page did not start it
          // (another page, a script or an earlier session may have): BEYOND's own
          // BlackOut does not remove an SDK image, so it would keep playing.
          {
            const imageName = "ZEN_Studio_Live";
            await this.request("stopRender", { renderId: imageName }, "renderState").catch(() => {});
            await this.request("deleteSdkImage", { imageName }).catch(() => {});
            this.renderActive = false;
          }
          // BEYOND BlackOut is a one-shot, not an ON/OFF latch.
          await c("setBlackout", true);
          this.log("BEYOND BlackOut triggered");
        }
        if (Object.keys(localPatch).length) {
          this.apply({ t: "setSafety", patch: localPatch });
        }
        if ("bam" in localPatch || "masks" in localPatch || "safeArea" in localPatch) {
          this.scheduleRender();
        }
        return;
      }
      case "setPause": await c("setPause", cmd.on); break;
      case "setBpm": {
        const bpm = Math.max(1, Math.min(600, cmd.bpm));
        await c("setBpm", bpm);
        this.apply({ t: "setBpm", bpm });
        return;
      }
      case "resyncBeat": await c("resyncBeat", true); return;
      case "setLiveControl": await c("setLiveControl", { key: cmd.key, value: cmd.value }); break;
      case "quickFx": await c("quickFx", { layer: cmd.layer, slot: cmd.slot, on: cmd.on }); break;
      case "setTimeline": {
        if (cmd.patch.playing !== undefined) await c("timeline", { type: cmd.patch.playing ? "play" : "stop" });
        if (cmd.patch.playhead !== undefined) await c("timeline", { type: "setPosition", value: cmd.patch.playhead });
        break;
      }
      case "setTimecode": {
        if (cmd.patch.frames !== undefined) {
          await this.request("setTimecode", { milliseconds: Math.round(cmd.patch.frames * 1000 / this.state.timecode.fps) });
        }
        break;
      }
      case "setShapes": case "setFrame": case "setEffect":
      case "storeLook": case "deleteLook":
      case "setZoneBam":
        this.apply(cmd);
        this.scheduleRender();
        return;
      case "setZoneUgc": {
        // Rust MoboLaser writes the original Zone Setup calibration, verifies
        // BEYOND's returned scalar, and returns its complete authoritative UGC.
        // Do not update a local copy before the native write succeeds.
        const field = cmd.field.charAt(0).toLowerCase() + cmd.field.slice(1);
        const packet = await this.request("setNativeZoneUgc", {
          zone: cmd.zone, field, value: cmd.value,
        }, "nativeZoneCalibration");
        this.applyNativeCalibration(cmd.zone, packet);
        return;
      }
      case "setZoneMeshGridSize": {
        const packet = await this.request("setNativeZoneMeshGridSize", {
          zone: cmd.zone, size: cmd.size,
        }, "nativeZoneMesh");
        this.applyNativeMeshNodes(cmd.zone, packet);
        await this.readNativeCalibration(cmd.zone);
        return;
      }
      case "setZoneMeshNode": {
        const packet = await this.request("setNativeZoneMeshNode", {
          zone: cmd.zone, col: cmd.col, row: cmd.row, x: cmd.x, y: cmd.y,
        }, "nativeZoneMesh");
        this.applyNativeMeshNodes(cmd.zone, packet);
        // Keep the original MoboLaser Mesh corners in sync with FGeo, too.
        await this.readNativeCalibration(cmd.zone);
        return;
      }
      case "setZoneMeshNodes": {
        const packet = await this.request("setNativeZoneMeshNodes", {
          zone: cmd.zone, edits: cmd.edits,
        }, "nativeZoneMesh");
        this.applyNativeMeshNodes(cmd.zone, packet);
        await this.readNativeCalibration(cmd.zone);
        return;
      }
      case "setZoneMeshCorner": {
        // The original Free-form Mesh protocol supports sparse corner edits;
        // BEYOND may recalculate interior nodes, so refresh the whole grid.
        const packet = await this.request("setNativeZoneMeshCorner", {
          zone: cmd.zone, field: cmd.field, value: cmd.value,
        }, "nativeZoneCalibration");
        this.applyNativeCalibration(cmd.zone, packet);
        await this.readNativeMeshNodes(cmd.zone);
        return;
      }
      case "queryZoneUgc": {
        await this.readNativeCalibration(cmd.zone);
        return;
      }
      case "queryZoneMeshNodes": {
        await this.readNativeMeshNodes(cmd.zone);
        return;
      }
      case "queryZoneGeometry": {
        const packet = await this.request("queryNativeZoneGeometry",
          { zone: cmd.zone }, "nativeZoneGeometry");
        this.emit({ ...this.state, zones: this.state.zones.map((zone) =>
          zone.id === cmd.zone ? { ...zone, nativeGeometry: {
            ugcFirst: Boolean(packet.ugcFirst),
            correctionType: String(packet.correctionType),
          }} : zone),
        });
        return;
      }
      case "queryZoneBam": {
        const packet = await this.request("queryNativeZoneBam",
          { zone: cmd.zone }, "nativeZoneBam");
        this.emit({ ...this.state, zones: this.state.zones.map((zone) =>
          zone.id === cmd.zone ? { ...zone, nativeBam: {
            enabled: typeof packet.enabled === "boolean" ? packet.enabled : null,
            applyToCursor: typeof packet.applyToCursor === "boolean" ? packet.applyToCursor : null,
            cursorEnabled: typeof packet.cursorEnabled === "boolean" ? packet.cursorEnabled : null,
            bamAfterGeometry: Boolean(packet.bamAfterGeometry),
          }} : zone),
        });
        return;
      }
      case "queryZoneDistribution": case "setZoneDistribution": {
        const result = cmd.t === "queryZoneDistribution"
          ? await this.request("queryNativeZoneDistribution", { zone: cmd.zone }, "nativeZoneDistribution")
          : await this.request("setNativeZoneDistribution", {
              zone: cmd.zone, destination: cmd.destination, enabled: cmd.enabled,
            }, "nativeZoneDistribution");
        const names = Array.isArray(result.destinations)
          ? result.destinations.filter((name): name is string => typeof name === "string")
          : [];
        this.emit({ ...this.state, zones: this.state.zones.map((z) =>
          z.id === cmd.zone ? { ...z, alsoToZoneNames: names } : z) });
        return;
      }
      case "setZoneRouting": {
        const projector = cmd.projectorIds[0];
        if (cmd.projectorIds.length !== 1 || projector === undefined) {
          throw new Error("BEYOND native primary routing requires one projector");
        }
        await this.request("setNativeZoneProjector", { zone: cmd.zone, projectorIndex: projector });
        // BEYOND's own Zone is the source of truth; don't apply a local-only route.
        await this.request("queryObject", {
          property: "Zone." + (cmd.zone - 1) + ".ProjectorIndex",
        });
        return;
      }
      case "saveNativeWorkspace": {
        // BEYOND has no save command; the bridge presses its own File > Save Workspace
        // (after backing the file up) and proves the file changed.
        const result = await this.request("saveWorkspaceViaMenu", {}, "workspaceSavedViaMenu");
        this.log("BEYOND Workspace saved: " + String(result.path ?? "") + " (" + String(result.bytes ?? "") + " bytes)");
        this.emit({ ...this.state, workspace: { ...this.state.workspace, dirty: false, autosave: new Date().toLocaleTimeString() } });
        return;
      }
      case "saveWorkspace":
        await this.saveStudioShow(cmd.as ?? this.state.workspace.name);
        return;
      case "openWorkspace":
        await this.loadStudioShow(cmd.name);
        return;
      case "openNativeWorkspace":
        await this.openNativeWorkspace(cmd.name);
        return;
      default: throw new Error("No bridge mapping");
    }
    this.apply(cmd);
  }
}
