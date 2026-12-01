import { CONTROL_MAP, getControl } from "./control-map";
import {
  FX_FEEDBACK,
  type Layer,
  type MidiBinding,
} from "./performer-midi";

type ControlEventType =
  | "controlDown"
  | "controlUp"
  | "controlCancel"
  | "controlChange"
  | string;

type TransportState = "disconnected" | "connecting" | "connected";

export type FeedbackVisualState =
  | "empty"
  | "used"
  | "focused"
  | "playing";

export type FeedbackItem = {
  id: string;
  sourceId?: string;
  active?: boolean;
  value?: number;
  nativeValue?: number;
  color?: string;
  raw?: number[];
  state?: FeedbackVisualState;
};

// The live bridge, not an old browser snapshot, owns the displayed state.
const MAIN_GRID_RELEASE_GUARD_MS = 450;
export type NativeCuePage = {
  page: number; pageCount: number; pages: string[];
  cueMode?: "single" | "multi";
  cues: { slot: number; name: string; comment?: string; empty: boolean }[];
  thumbnails: { slot: number; pngBase64: string }[];
  activePlayers?: { page: number; slot: number }[];
};
let cueRequest: { page: number; sentAt: number; requestId: string } | null = null;
let cuePageSocket: WebSocket | null = null;
let frameRequest: { page: number; slot: number; timeMs: number; sentAt: number } | null = null;

let socket: WebSocket | null = null;
let telemetrySocket: WebSocket | null = null;
let telemetryReconnect: ReturnType<typeof setTimeout> | null = null;
let state: TransportState = "disconnected";
let reconnectTimer: ReturnType<typeof setTimeout> | null = null;
let laserEnabledTimer: ReturnType<typeof setInterval> | null = null;
let nativeRequestNumber = 0;
let listenersInstalled = false;
let cacheLoaded = false;
let activeControlLayer: Layer = 1;
let nativeEngineOnline = false;
let nativeQueryTick = 0;
let nativeBpm: number | null = null;
// Native BEYOND CueSpeed is a playback multiplier: on this BEYOND 5.5 build
// 1.0 reads back as its normal rate. Pause freezes the native player clocks.
let nativeCueSpeed = 1;
let nativeCuePaused = false;
let bpmTapTimes: number[] = [];
const commandPending = new Map<string, (accepted: boolean) => void>();
// User touches must outrank low-priority Object Tree/Fx name sweeps on the
// same native BEYOND Talk server.
let liveControlPriorityUntil = 0;
function prioritizeLiveControl() {
  liveControlPriorityUntil = performance.now() + 350;
}

export function setActiveControlLayer(layer: Layer) {
  activeControlLayer = layer;
}
function updateEngineState(online: boolean) {
  if (nativeEngineOnline === online) return;
  nativeEngineOnline = online;
  if (typeof window !== "undefined") {
    window.dispatchEvent(new CustomEvent("beyond-engine-state", { detail: { online } }));
  }
}

const feedbackCache = new Map<string, FeedbackItem>();
const mainGridLastOnAt = new Map<string, number>();

// The BPC MIDI input can echo the exact Note Off we send when a web button is released.
// For latched cue/QuickFX buttons that echo must not be mistaken for "playback stopped".
const GRID_RELEASE_ECHO_WINDOW_MS = 300;
const recentOutboundGridNoteOff = new Map<string, number>();

function midiKey(binding: MidiBinding): string {
  return `${binding.type}:${binding.channel}:${binding.number}`;
}

function isLatchedGridControl(controlId: string): boolean {
  return /^L[14]-GRID1-\d+$/.test(controlId) || /^FX-L[1-4]-\d+$/.test(controlId);
}

function isRelayMode(): boolean {
  return typeof window !== "undefined" && window.parent !== window;
}

function loadFeedbackCache() {
  // Never revive stale playing lights / master settings from a prior session.
  if (cacheLoaded || typeof window === "undefined") return;
  cacheLoaded = true;
  window.localStorage.removeItem("beyondWingFeedbackCacheV4");
}

function cacheFeedback(items: FeedbackItem[]) {
  loadFeedbackCache();

  items.forEach((item) => {
    const previous = feedbackCache.get(item.id);
    feedbackCache.set(item.id, { ...previous, ...item });
  });

}

function dispatchFeedback(items: FeedbackItem[]) {
  if (typeof window === "undefined" || items.length === 0) return;

  window.dispatchEvent(
    new CustomEvent("beyond-feedback", {
      detail: { controls: items },
    }),
  );
}

export function getControlFeedback(id: string): FeedbackItem | undefined {
  loadFeedbackCache();
  return feedbackCache.get(id);
}

export function replayFeedback() {
  loadFeedbackCache();
  dispatchFeedback(Array.from(feedbackCache.values()));
}

function dispatchTransportState(next: TransportState) {
  state = next;

  if (typeof window === "undefined") return;

  window.dispatchEvent(
    new CustomEvent("beyond-transport-state", {
      detail: {
        active: next === "connected" ? "wifi" : null,
        wifi: { state: next },
        usb: { state: "disabled" },
        mode: isRelayMode() ? "local-relay" : "direct",
      },
    }),
  );

  if (next === "connected") {
    window.setTimeout(replayFeedback, 0);
  }
}

function normalizeBridgeAddress(value: string): string {
  return value
    .trim()
    .replace(/^https?:\/\//i, "")
    .replace(/^wss?:\/\//i, "")
    .replace(/\/+$/, "");
}

function ensureWsPath(address: string): string {
  const normalized = normalizeBridgeAddress(address);
  const slashIndex = normalized.indexOf("/");

  if (slashIndex >= 0) return normalized;
  return `${normalized}/ws`;
}

function directBridgeUrl(): string | null {
  if (typeof window === "undefined") return null;

  const params = new URLSearchParams(window.location.search);
  const saved =
    params.get("bridge") ||
    window.localStorage.getItem("beyondBridge");

  if (saved) return `ws://${ensureWsPath(saved)}`;

  if (window.location.port === "8765") {
    return `ws://${window.location.host}/ws`;
  }

  // Original Performer Console shares the native Windows Rust Bridge with Studio.
  // Legacy MIDI mappings and soft takeover remain unchanged.
  const host = window.location.hostname;
  // The Mini already forwards the existing Windows Rust Bridge through Tailscale.
  // This keeps Live and Studio on one Bridge when the iPad uses the Mini tailnet URL.
  const target = host.startsWith("100.") ? host
    : host.startsWith("10.0.0.") ? "10.0.0.43" : "192.168.0.135";
  return "ws://" + target + ":8766/ws";
}

function scheduleReconnect() {
  if (reconnectTimer || typeof window === "undefined") return;

  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    ensureBridgeTransport();
  }, 900);
}

function controlToUiIds(controlId: string): string[] {
  const fixed: Record<string, string> = {
    "MASTER-PHYSICS": "MASTER-1",
    "MASTER-BLACKOUT": "MASTER-2",
    "MASTER-PAUSE": "MASTER-3",
    "MASTER-ENABLE": "MASTER-4",

    "BPM-HALF": "BPM-1",
    "BPM-DOUBLE": "BPM-2",
    "BPM-RESYNC": "BPM-3",
    "BPM-TAP": "BPM-4",

    "GRID-TOGGLE": "TOOL-1",
    "GRID-RESTART": "TOOL-2",
    "GRID-FLASH": "TOOL-3",
    "GRID-PAGE-UP": "TOOL-4",
    "GRID-ONE-CUE": "TOOL-5",
    "GRID-MULTI-CUE": "TOOL-6",
    "GRID-GROUPS": "TOOL-7",
    "GRID-PAGE-DOWN": "TOOL-8",
  };

  if (fixed[controlId]) return [fixed[controlId]];

  const mainGrid = controlId.match(/^L[14]-GRID1-(\d+)$/);
  if (mainGrid) return [`G1-${mainGrid[1]}`];

  const fxGrid = controlId.match(/^FX-L([1-4])-(\d+)$/);
  if (fxGrid) {
    const layer = Number(fxGrid[1]);
    const cell = Number(fxGrid[2]);
    return [`G2-${(layer - 1) * 16 + cell}`];
  }

  const aux = controlId.match(/^AUX-L[23]-(\d+)$/);
  if (aux) return [`AUX-E${aux[1]}`];

  return [controlId];
}

function feedbackColor(
  controlId: string,
  active: boolean,
  visualState?: FeedbackVisualState,
): string | undefined {
  if (!active && visualState !== "focused" && visualState !== "used") {
    return undefined;
  }

  if (controlId === "MASTER-BLACKOUT") return "#ff2448";
  if (controlId === "MASTER-PAUSE") return "#ffb020";
  if (controlId === "MASTER-ENABLE") return "#ff2448";
  if (visualState === "playing") return undefined;
  if (visualState === "focused") return "#d9e2ff";
  if (visualState === "used") return "#718096";
  return undefined;
}

function getFxFeedbackState(
  controlId: string,
  value: number,
): FeedbackVisualState | undefined {
  const match = controlId.match(/^FX-L([1-4])-\d+$/);
  if (!match) return undefined;

  const layer = Number(match[1]) as Layer;
  const values = FX_FEEDBACK[layer];

  if (value === values.playing) return "playing";
  if (value === values.focused) return "focused";
  if (value === values.used) return "used";
  return "empty";
}

function isMainGridControl(controlId: string): boolean {
  return /^L[14]-GRID1-\d+$/.test(controlId);
}

function normalizeMainGridFeedback(
  controlId: string,
  value: number,
): { active: boolean; state: FeedbackVisualState; value: number } {
  const now = performance.now();
  const uiId = controlToUiIds(controlId)[0];
  const previous = feedbackCache.get(uiId);

  if (value > 0) {
    mainGridLastOnAt.set(controlId, now);
    return { active: true, state: "playing", value };
  }

  const lastOn = mainGridLastOnAt.get(controlId) ?? -Infinity;
  const looksLikeImmediateKeyRelease = now - lastOn <= MAIN_GRID_RELEASE_GUARD_MS;

  // BEYOND/BPC can emit an immediate release after the trigger even though the cue
  // remains running. Keep PLAYING through only that immediate release. A later OFF
  // from BEYOND still clears the cue normally.
  if (looksLikeImmediateKeyRelease && previous?.active) {
    return {
      active: true,
      state: previous.state ?? "playing",
      value: previous.value ?? 127,
    };
  }

  mainGridLastOnAt.delete(controlId);
  return { active: false, state: "empty", value: 0 };
}

function applyMidiFeedback(bytes: number[]) {
  if (typeof window === "undefined" || bytes.length < 3) return;

  const [status, number, rawValue] = bytes.map((n) => n & 0xff);
  const command = status & 0xf0;
  const channel = (status & 0x0f) + 1;
  const isNoteOff = command === 0x80 || (command === 0x90 && rawValue === 0);
  const value = isNoteOff ? 0 : rawValue;

  const type: MidiBinding["type"] | null =
    command === 0x90 || command === 0x80
      ? "note"
      : command === 0xb0
        ? "cc"
        : null;

  if (!type) return;

  if (command === 0x90 && value > 0 && channel === 1 && number >= 0x40 && number <= 0x43) {
    activeControlLayer = (number - 0x40 + 1) as Layer;
  }
  const matching = Object.values(CONTROL_MAP).filter((entry) =>
    entry.midi && entry.midi.type === type &&
    entry.midi.channel === channel && entry.midi.number === number);
  const explicitLayer = matching.filter((entry) =>
    entry.layer === activeControlLayer &&
    (entry.id.startsWith("AUX-L") || entry.id.startsWith("L1-GRID1") || entry.id.startsWith("L4-GRID1")));
  const chosen = explicitLayer.length && (type === "cc" || channel === 1 && type === "note" && number >= 0x10 && number <= 0x3f)
    ? explicitLayer
    : matching.filter((entry) =>
        !entry.id.startsWith("L1-GRID1") && !entry.id.startsWith("L4-GRID1")
        || entry.layer === activeControlLayer);
  const controls = chosen
    .filter((entry) => !isNativeBridge()
      || (entry.id !== "MASTER-BLACKOUT" && entry.id !== "MASTER-PAUSE" && entry.id !== "MASTER-ENABLE"))
    .flatMap((entry) => {
      if (isNoteOff && entry.midi && isLatchedGridControl(entry.id)) {
        const key = midiKey(entry.midi);
        const sentAt = recentOutboundGridNoteOff.get(key) ?? 0;
        if (Date.now() - sentAt <= GRID_RELEASE_ECHO_WINDOW_MS) {
          // Ignore only the immediate echo of our own release. A later BEYOND Note Off
          // is still processed and will clear the playing state normally.
          recentOutboundGridNoteOff.delete(key);
          return [];
        }
      }

      const fxState = getFxFeedbackState(entry.id, value);
      const mainGrid = isMainGridControl(entry.id)
        ? normalizeMainGridFeedback(entry.id, value)
        : null;
      const visualState = fxState ?? mainGrid?.state;
      const active = mainGrid
        ? mainGrid.active
        : fxState
          ? fxState === "playing"
          : value > 0;
      const normalizedValue = mainGrid?.value ?? value;

      return controlToUiIds(entry.id).map((id) => ({
        id,
        sourceId: entry.id,
        active,
        value: normalizedValue,
        state: visualState,
        color: feedbackColor(entry.id, active, visualState),
        raw: bytes,
      } satisfies FeedbackItem));
    });

  window.dispatchEvent(
    new CustomEvent("beyond-raw-feedback", {
      detail: { midi: bytes, controls },
    }),
  );

  if (controls.length) {
    cacheFeedback(controls);
    dispatchFeedback(controls);
  }
}

function isNativeBridge() {
  return socket?.url.includes(":8766/ws") ?? false;
}

function telemetryReady(): WebSocket | null {
  return telemetrySocket?.readyState === WebSocket.OPEN ? telemetrySocket : null;
}

// Send low-priority PangoScript reads in short bursts instead of locking
// BEYOND Talk for hundreds of milliseconds on each 60/64-property sweep.
const telemetryQueue: string[] = [];
let telemetryTimer: ReturnType<typeof setTimeout> | null = null;
function enqueueTelemetry(packet: object) {
  telemetryQueue.push(JSON.stringify(packet));
  if (telemetryTimer !== null) return;
  const drain = () => {
    telemetryTimer = null;
    const read = telemetryReady();
    if (!read) { telemetryQueue.length = 0; return; }
    const remainingPriority = liveControlPriorityUntil - performance.now();
    if (remainingPriority > 0) {
      telemetryTimer = setTimeout(drain, Math.min(remainingPriority, 120));
      return;
    }
    // Smaller bursts prevent the 64-name FX sweep from occupying BEYOND's
    // Talk command mutex in front of PageUp/Down or any live fader operation.
    for (let i = 0; i < 2 && telemetryQueue.length; i++) {
      read.send(telemetryQueue.shift()!);
    }
    if (telemetryQueue.length) telemetryTimer = setTimeout(drain, 45);
  };
  // Accumulate all synchronous queries from the same read sweep before
  // dispatching the first four; otherwise each enqueue flushes immediately.
  telemetryTimer = setTimeout(drain, 0);
}

function connectTelemetry() {
  if (typeof window === "undefined" || !isNativeBridge()) return;
  if (telemetrySocket?.readyState === WebSocket.CONNECTING
      || telemetrySocket?.readyState === WebSocket.OPEN) return;
  const url = directBridgeUrl();
  if (!url) return;
  const read = new WebSocket(url);
  telemetrySocket = read;
  read.onopen = () => {
    if (read !== telemetrySocket) return;
    // Cue metadata needs to be available before the 64 FX-name lookups.
    window.dispatchEvent(new Event("beyond-telemetry-ready"));
    queryNativeLiveState();
  };
  read.onmessage = (event) => handleBridgeMessage(String(event.data), true);
  read.onerror = () => read.close();
  read.onclose = () => {
    if (read !== telemetrySocket) return;
    telemetrySocket = null;
    if (telemetryTimer) clearTimeout(telemetryTimer);
    telemetryTimer = null;
    telemetryQueue.length = 0;
    if (!cuePageSocket) cueRequest = null;
    frameRequest = null;
    if (state === "connected" && !telemetryReconnect) {
      telemetryReconnect = setTimeout(() => {
        telemetryReconnect = null;
        connectTelemetry();
      }, 900);
    }
  };
}

function queryNativeLiveState() {
  const read = telemetryReady();
  if (!read) return;
  read.send(JSON.stringify({
    protocol: "beyond-studio/v1", type: "sdkStatus",
    requestId: "performer-sdk-" + ++nativeRequestNumber,
  }));
  // These are real PangoScript object getters verified on BEYOND 5.5 Build 2030.
  const fast = [
    ["laser", "Status.LaserEnabled"],
    ["bright", "Master.Brightness"],
    ["pause", "Master.Pause"],
    ["gridmode", "GetGrid1Mode"],
    ["layer", "GetMidiDeviceLayer"],
    ["page", "Grid.PageIndex"],
    ["secondarypage", "Grid2.PageIndex"],
    ["secondarymode", "GetGrid2Mode"],
    ["bpm", "Master.BPM"],
    ["cuespeed", "Master.CueSpeed"],
    ...Array.from({ length: 4 }, (_, i) => ["fxsel" + i, "Master.Fx" + (i + 1)]),
  ];
  const readback = [
    ["sizex", "Master.SizeX"], ["sizey", "Master.SizeY"],
    ["posx", "Master.PositionX"], ["posy", "Master.PositionY"],
    ...Array.from({ length: 8 }, (_, i) => ["channel" + (i + 1), "Channels." + (i + 1) + ".Value"]),
    ...Array.from({ length: 8 }, (_, i) => ["qf" + i, "QShift." + i + ".Action"]),
    ["speed", "Master.CueSpeed"],
    ["hue", "Master.HueShift"],
    ["saturation", "Master.Saturation"],
    ["anim", "Master.AnimationSpeed"],
    ["zoom", "Master.Zoom"],
    ["points", "Master.VisiblePoints"],
    ["scan", "Master.ScanRate"],
    ["clockshift", "Master.CueClockShift"],
    ["beambrush", "Master.BeamBrush"],
    ["color", "Master.ColorSlider"],
    ...Array.from({ length: 4 }, (_, i) => ["fxaction" + i, "Master.Fx" + (i + 1) + "Action"]),
  ];
  for (const [label, property] of (
    ++nativeQueryTick % 3 === 0 ? [...fast, ...readback] : fast
  )) {
    enqueueTelemetry({
      protocol: "beyond-studio/v1", type: "queryObject",
      requestId: "performer-" + label + "-" + ++nativeRequestNumber,
      property,
    });
  }
}

// Reuse the existing Rust Bridge command protocol; the callback follows
// its command ACK, while visual state remains owned by the BEYOND readback.
export function sendNativeCommand(
  op: string, args: unknown, onAck?: (accepted: boolean) => void,
): boolean {
  if (!isNativeBridge() || socket?.readyState !== WebSocket.OPEN) return false;
  prioritizeLiveControl();
  const requestId = "performer-command-" + ++nativeRequestNumber;
  // The native PangoScript ACK arrives after RestartCue / CueDown was issued.
  // Use that event to reset the corresponding preview clock, including when
  // restarting a Cue that was already playing (player list stays unchanged).
  const cue = op === "playCue" && args && typeof args === "object"
    ? args as { page?: number; slot?: number; action?: string } : null;
  if (cue && (cue.action === "restart" || cue.action === "flashOn")) {
    commandPending.set(requestId, (accepted) => {
      onAck?.(accepted);
      if (accepted && Number.isInteger(cue.page) && Number.isInteger(cue.slot)) {
        window.dispatchEvent(new CustomEvent("beyond-native-cue-trigger", {
          detail: { page: cue.page, slot: cue.slot },
        }));
      }
    });
  } else if (onAck) commandPending.set(requestId, onAck);
  socket.send(JSON.stringify({
    protocol: "beyond-studio/v1", type: "command", requestId,
    command: { op, args },
  }));
  return true;
}

export function sendNativeObject(property: string, value: number): boolean {
  if (!isNativeBridge() || socket?.readyState !== WebSocket.OPEN || !Number.isFinite(value)) return false;
  prioritizeLiveControl();
  socket.send(JSON.stringify({
    protocol: "beyond-studio/v1", type: "setObject",
    requestId: "performer-qshift-" + ++nativeRequestNumber,
    property, value,
  }));
  return true;
}

// Continuous fader/encoder drags keep the first position immediate, then
// coalesce intermediate values: never queue 100+ obsolete positions in front
// of the user's next button press. Release flushes the latest final value.
const lastContinuousWrite = new Map<string, number>();
const pendingContinuous = new Map<string, number>();
const continuousTimers = new Map<string, ReturnType<typeof setTimeout>>();

export function sendNativeContinuousObject(property: string, value: number): boolean {
  if (!isNativeBridge() || socket?.readyState !== WebSocket.OPEN || !Number.isFinite(value)) {
    return false;
  }
  const time = performance.now();
  const last = lastContinuousWrite.get(property) ?? -Infinity;
  if (time - last >= 25 && !continuousTimers.has(property)) {
    lastContinuousWrite.set(property, time);
    return sendNativeObject(property, value);
  }
  pendingContinuous.set(property, value);
  if (!continuousTimers.has(property)) {
    continuousTimers.set(property, setTimeout(() => {
      continuousTimers.delete(property);
      const latest = pendingContinuous.get(property);
      pendingContinuous.delete(property);
      if (latest !== undefined) {
        lastContinuousWrite.set(property, performance.now());
        sendNativeObject(property, latest);
      }
    }, Math.max(1, 25 - (time - last))));
  }
  return true;
}

function flushNativeContinuousObjects() {
  for (const [property, value] of pendingContinuous) {
    const timer = continuousTimers.get(property);
    if (timer) clearTimeout(timer);
    continuousTimers.delete(property);
    lastContinuousWrite.set(property, performance.now());
    sendNativeObject(property, value);
  }
  pendingContinuous.clear();
}

// Names are queried directly from the BEYOND Object Tree FX.<line>.<cell>.Name.
// No local preset names or simulated FX states are substituted.
let fxNamesLastReadAt = -Infinity;
export function queryNativeFxNames(): boolean {
  const read = telemetryReady();
  if (!read) return false;
  // Home can mount as the read WS opens; do not enqueue the same 64 FX names
  // twice during one startup. Periodic refresh still runs every 60s.
  if (performance.now() - fxNamesLastReadAt < 5000) return true;
  fxNamesLastReadAt = performance.now();
  for (let line = 0; line < 4; line++) {
    for (let cell = 0; cell < 16; cell++) {
      enqueueTelemetry({
        protocol: "beyond-studio/v1", type: "queryObject",
        requestId: "performer-fx-" + line + "-" + cell + "-" + ++nativeRequestNumber,
        property: "FX." + line + "." + cell + ".Name",
      });
    }
  }
  return true;
}

export function queryNativeCuePage(page: number): boolean {
  if (page < 1) return false;
  if (cueRequest?.page === page && Date.now() - cueRequest.sentAt < 8000) return false;
  const requestId = "performer-cues-" + ++nativeRequestNumber;
  const payload = JSON.stringify({
    protocol: "beyond-studio/v1", type: "queryNativeCueThumbnails",
    requestId, page,
  });
  // The performer page request must not wait behind telemetry FX names,
  // Object Tree polls, or another page's native Cue thumbnail burst.
  // Use one replaceable WS to the SAME existing Rust Bridge; changing page
  // closes the old browser request and immediately starts the new one.
  if (isNativeBridge() && !isRelayMode() && socket?.readyState === WebSocket.OPEN) {
    const url = directBridgeUrl();
    if (url) {
      let next: WebSocket;
      try { next = new WebSocket(url); } catch { return false; }
      const old = cuePageSocket;
      cuePageSocket = next;
      cueRequest = { page, sentAt: Date.now(), requestId };
      old?.close();
      next.onopen = () => {
        if (cuePageSocket === next) next.send(payload);
        else next.close();
      };
      next.onmessage = (event) => {
        if (cuePageSocket !== next) return;
        const raw = String(event.data);
        let message: {requestId?: string};
        try { message = JSON.parse(raw); } catch { return; }
        if (message.requestId !== requestId) return;
        handleBridgeMessage(raw, true);
        next.close();
      };
      next.onerror = () => next.close();
      next.onclose = () => {
        if (cuePageSocket === next) cuePageSocket = null;
        if (cueRequest?.requestId === requestId) cueRequest = null;
      };
      return true;
    }
  }
  const read = telemetryReady();
  if (!read) return false;
  cueRequest = { page, sentAt: Date.now(), requestId };
  read.send(payload);
  return true;
}
// Full-grid native animation has its OWN WebSocket to the existing Rust Bridge.
// A slow/failing thumbnail batch cannot block Flash CueDown/CueUp on the
// primary control WebSocket. Native BEYOND supplies all images in one 8085 burst.
export type NativeCueAnimationBatch = {
  page: number;
  timeMs: number;
  frames: Map<number, string>;
};

export function startNativeCueAnimation(
  page: number, slots: number[], currentPreviewSlot: () => number | null,
): () => void {
  if (typeof window === "undefined" || isRelayMode() || slots.length === 0) return () => {};
  const url = directBridgeUrl();
  if (!url || !url.includes(":8766/ws")) return () => {};

  let stopped = false;
  let ws: WebSocket | null = null;
  let nextTimer: ReturnType<typeof setTimeout> | null = null;
  let watchdog: ReturnType<typeof setTimeout> | null = null;
  let inflight = false;
  let lastSentAt = 0;
  let requestNumber = 0;
  let inputBusyUntil = 0;
  // Cache belongs to this one animation WebSocket client. No global hashes:
  // two open iPads must each receive their own first complete page.
  const frameHashes = new Map<number, string>();
  let lastPreviewSlot: number | null = null;
  // All previews advance in BEYOND timeline milliseconds. Active Cues
  // restart their timeline from the first native player notification; idle
  // previews advance at native Master CueSpeed, not an arbitrary visual tempo.
  let cueClock = 0;
  let clockAt = performance.now();
  let cueSpeed = nativeCueSpeed;
  let paused = nativeCuePaused;
  const nativePlayerStarts = new Map<number, number>();
  const nowOnCueClock = () => {
    const now = performance.now();
    if (!paused) cueClock += (now - clockAt) * cueSpeed;
    clockAt = now;
    return cueClock;
  };
  const onNativePlayers = (event: Event) => {
    const players = (event as CustomEvent<{ page: number; slot: number }[]>).detail;
    const cursor = nowOnCueClock();
    const visible = new Set(players.filter(item => item.page === page)
      .map(item => item.slot));
    for (const slot of nativePlayerStarts.keys()) {
      if (!visible.has(slot)) nativePlayerStarts.delete(slot);
    }
    for (const slot of visible) {
      if (!nativePlayerStarts.has(slot)) nativePlayerStarts.set(slot, cursor);
    }
  };
  const onNativeTrigger = (event: Event) => {
    const { page: startedPage, slot } =
      (event as CustomEvent<{ page: number; slot: number }>).detail;
    if (startedPage === page) nativePlayerStarts.set(slot, nowOnCueClock());
  };
  const onNativeCueSpeed = (event: Event) => {
    nowOnCueClock();
    const value = (event as CustomEvent<number>).detail;
    if (Number.isFinite(value) && value >= 0) cueSpeed = value;
  };
  const onNativePause = (event: Event) => {
    nowOnCueClock();
    paused = (event as CustomEvent<boolean>).detail;
  };
  const onLiveInput = () => {
    // Reserve BEYOND time for user control writes while a key or fader moves.
    // All Cue frames continue streaming, at >=4fps during active input rather
    // than saturating the same BEYOND render worker at ~8fps.
    inputBusyUntil = performance.now() + 230;
  };
  window.addEventListener("beyond-native-cue-players", onNativePlayers);
  window.addEventListener("beyond-native-cue-trigger", onNativeTrigger);
  window.addEventListener("beyond-native-cue-speed", onNativeCueSpeed);
  window.addEventListener("beyond-native-cue-pause", onNativePause);
  window.addEventListener("beyond-live-input", onLiveInput);

  const clearWait = () => {
    if (nextTimer) clearTimeout(nextTimer);
    if (watchdog) clearTimeout(watchdog);
    nextTimer = null;
    watchdog = null;
  };
  const later = (ms: number, callback: () => void) => {
    if (nextTimer) clearTimeout(nextTimer);
    if (!stopped) nextTimer = setTimeout(callback, ms);
  };
  const send = () => {
    if (stopped || inflight || ws?.readyState !== WebSocket.OPEN) return;
    const now = performance.now();
    const interval = now < inputBusyUntil ? 250 : 125;
    if (lastSentAt && now - lastSentAt < interval) {
      later(interval - (now - lastSentAt), send);
      return;
    }
    inflight = true;
    lastSentAt = now;
    const cursor = nowOnCueClock();
    const previewSlot = currentPreviewSlot();
    if (previewSlot !== lastPreviewSlot) {
      // Keep cached images consistent when the inspected Cue changes.
      // The small header and pads share the same 64px native render;
      // the separate enlarged inspector continues using 256px.
      if (previewSlot !== null) frameHashes.delete(previewSlot);
      if (lastPreviewSlot !== null) frameHashes.delete(lastPreviewSlot);
      lastPreviewSlot = previewSlot;
    }
    const position = (elapsed: number) => Math.floor(Math.max(0, elapsed)) % 2_147_483_647;
    ws.send(JSON.stringify({
      protocol: "beyond-studio/v1",
      type: "queryNativeCueAnimatedPage",
      requestId: "live-animation-" + (++requestNumber),
      page,
      slots,
      timeMs: position(cursor),
      positions: slots.map(slot => ({
        slot, timeMs: position(cursor - (nativePlayerStarts.get(slot) ?? 0)),
      })),
      previewSlot: previewSlot ?? undefined,
      knownHashes: [...frameHashes].map(([slot, hash]) => ({ slot, hash })),
    }));
    // If BEYOND is temporarily busy, reconnect just this animation channel.
    // The main control channel remains entirely independent.
    watchdog = setTimeout(() => {
      if (!stopped && inflight) ws?.close();
    }, requestNumber === 1 ? 9000 : 3500);
  };
  const connect = () => {
    if (stopped) return;
    try {
      ws = new WebSocket(url);
      ws.onopen = () => send();
      ws.onmessage = (event) => {
        let packet: {
          type?: string; requestId?: string; page?: number; timeMs?: number;
          images?: { slot: number; pngBase64: string; hash?: string }[];
          playheads?: { page: number; slot: number; timeMs: number; beatPosition: number }[];
          error?: string;
        };
        try { packet = JSON.parse(String(event.data)); } catch { return; }
        if (!packet.requestId?.startsWith("live-animation-")) return;
        inflight = false;
        if (watchdog) clearTimeout(watchdog);
        watchdog = null;
        if (packet.type === "nativeCueAnimatedPage" && packet.page === page && packet.images) {
          for (const image of packet.images) {
            if (image.hash) frameHashes.set(image.slot, image.hash);
          }
          // Exact native TlxPlayer time and BEYOND beat position, read
          // directly from Windows BEYOND memory. No timeline extrapolation.
          if (packet.playheads?.length) {
            window.dispatchEvent(new CustomEvent("beyond-native-cue-playheads", {
              detail: packet.playheads,
            }));
          }
          if (packet.images.length > 0) {
            const frames = new Map(packet.images.map((item) => [item.slot, item.pngBase64]));
            window.dispatchEvent(new CustomEvent<NativeCueAnimationBatch>(
              "beyond-native-cue-animation", {
                detail: { page, timeMs: packet.timeMs ?? 0, frames },
              },
            ));
          }
          // Full page at roughly 8 fps, BEYOND permitting. A slower response
          // naturally lowers the rate rather than accumulating stale requests.
          later(Math.max(0, 125 - (performance.now() - lastSentAt)), send);
        } else {
          // Preserve last good images when a native batch fails.
          later(700, send);
        }
      };
      ws.onerror = () => ws?.close();
      ws.onclose = () => {
        if (stopped) return;
        clearWait();
        inflight = false;
        later(900, connect);
      };
    } catch {
      later(900, connect);
    }
  };
  connect();
  return () => {
    stopped = true;
    clearWait();
    window.removeEventListener("beyond-native-cue-players", onNativePlayers);
    window.removeEventListener("beyond-native-cue-trigger", onNativeTrigger);
    window.removeEventListener("beyond-native-cue-speed", onNativeCueSpeed);
    window.removeEventListener("beyond-native-cue-pause", onNativePause);
    window.removeEventListener("beyond-live-input", onLiveInput);
    ws?.close();
    ws = null;
  };
}

export function queryNativeCueFrame(page: number, slot: number, timeMs: number): boolean {
  const read = telemetryReady();
  if (!read) return false;
  if (frameRequest && Date.now() - frameRequest.sentAt < 4000) return false;
  frameRequest = { page, slot, timeMs, sentAt: Date.now() };
  read.send(JSON.stringify({
    protocol: "beyond-studio/v1", type: "queryNativeCueFrame",
    requestId: "performer-frame-" + ++nativeRequestNumber,
    page, slot, timeMs: Math.max(0, Math.floor(timeMs)),
  }));
  return true;
}
function handleBridgeMessage(raw: string, fromTelemetry = false) {
  try {
    const message = JSON.parse(raw) as {
      type?: string;
      midi?: number[];
      requestId?: string;
      error?: string;
      items?: { key: string; value: number }[];
      page?: number; pageCount?: number; pages?: string[];
      cueMode?: "single" | "multi";
      cues?: NativeCuePage["cues"];
      thumbnails?: NativeCuePage["thumbnails"];
      activePlayers?: NativeCuePage["activePlayers"];
      slot?: number; pngBase64?: string;
      loaded?: boolean; beyondReady?: boolean;
    };
    // BEYOND broadcasts feedback/player/MIDI snapshots to EVERY WS subscriber.
    // The main control socket already receives them. Do not process a second
    // copy on the telemetry socket: it doubled FX and fader updates on iPad.
    if (fromTelemetry && (message.type === "feedback"
        || message.type === "nativeCuePlayers" || message.type === "midi")) return;
    if ((message.type === "ack" || message.type === "error")
        && message.requestId?.startsWith("performer-command-")) {
      const done = commandPending.get(message.requestId);
      commandPending.delete(message.requestId);
      if (message.type === "error") console.error("BEYOND native command:", message.error);
      done?.(message.type === "ack");
      return;
    }
    if (message.type === "sdkStatus" && message.requestId?.startsWith("performer-sdk-")) {
      updateEngineState(message.loaded === true && message.beyondReady === true);
      return;
    }
    if (message.type === "nativeCueThumbnails" && message.requestId?.startsWith("performer-cues-")) {
      if (cueRequest?.requestId === message.requestId) cueRequest = null;
      if (typeof message.page === "number") {
        window.dispatchEvent(new CustomEvent<NativeCuePage>("beyond-native-cue-page", {
          detail: {
            page: message.page, pageCount: message.pageCount ?? 0,
            pages: message.pages ?? [], cueMode: message.cueMode,
            cues: message.cues ?? [],
            thumbnails: message.thumbnails ?? [], activePlayers: message.activePlayers,
          },
        }));
      }
      return;
    }
    if (message.type === "nativeCuePlayers" && Array.isArray(message.activePlayers)) {
      window.dispatchEvent(new CustomEvent("beyond-native-cue-players", {
        detail: message.activePlayers,
      }));
      return;
    }
    if (message.type === "nativeCueFrame" && message.requestId?.startsWith("performer-frame-")) {
      const timeMs = frameRequest?.timeMs;
      frameRequest = null;
      if (message.pngBase64 && message.page && message.slot) {
        window.dispatchEvent(new CustomEvent("beyond-native-cue-frame", {
          detail: { page: message.page, slot: message.slot, timeMs, pngBase64: message.pngBase64 },
        }));
      }
      return;
    }
    if (message.type === "error" && message.requestId?.startsWith("performer-cues-")) {
      if (cueRequest?.requestId === message.requestId) cueRequest = null;
      return;
    }
    if (message.type === "error" && message.requestId?.startsWith("performer-frame-")) {
      frameRequest = null;
      return;
    }
    if (message.type === "error" && message.requestId?.startsWith("performer-qshift-")) {
      console.error("BEYOND native Q-Shift write:", message.error);
      return;
    }
    if (message.type === "midi" && Array.isArray(message.midi)) {
      applyMidiFeedback(message.midi);
    } else if (message.type === "feedback" && Array.isArray(message.items)) {
      for (const { key, value } of message.items) {
        const fxCell = /^\/beyond-studio\/query\/performer-fx-([0-3])-([0-9]{1,2})-\d+$/.exec(key);
        if (fxCell) {
          if (typeof value === "string") {
            window.dispatchEvent(new CustomEvent("beyond-native-fx-name", {
              detail: {
                line: Number(fxCell[1]), cell: Number(fxCell[2]),
                name: value,
              },
            }));
          }
          continue;
        }
        if (typeof value !== "number" || !Number.isFinite(value)) continue;
        let controls: FeedbackItem[] = [];
        if (key.startsWith("/beyond-studio/query/performer-laser-")) {
          const active = value > 0.5;
          controls = [{
            id: "MASTER-4", sourceId: "MASTER-ENABLE",
            active, value: active ? 127 : 0,
            color: feedbackColor("MASTER-ENABLE", active),
          }];
        } else if (key.startsWith("/beyond-studio/query/performer-bright-")) {
          controls = [{
            id: "BRIGHT", sourceId: "BRIGHT",
            value: Math.max(0, Math.min(127, Math.round(value * 127 / 100))),
          }];
        } else if (key.startsWith("/beyond-studio/query/performer-pause-")) {
          const active = value > 0.5;
          if (nativeCuePaused !== active) {
            nativeCuePaused = active;
            window.dispatchEvent(new CustomEvent("beyond-native-cue-pause", { detail: active }));
          }
          controls = [{
            id: "MASTER-3", sourceId: "MASTER-PAUSE",
            active, value: active ? 127 : 0,
            color: feedbackColor("MASTER-PAUSE", active),
          }];
        } else if (key.startsWith("/beyond-studio/query/performer-gridmode-")) {
          window.dispatchEvent(new CustomEvent("beyond-native-grid-mode", {
            detail: { mode: Math.round(value) },
          }));
        } else if (key.startsWith("/beyond-studio/query/performer-page-")) {
          if (Number.isInteger(value) && value >= 0) {
            window.dispatchEvent(new CustomEvent("beyond-native-page-index", {
              detail: { pageIndex: value },
            }));
          }
        } else if (key.startsWith("/beyond-studio/query/performer-secondarypage-")) {
          if (Number.isInteger(value) && value >= 0) {
            window.dispatchEvent(new CustomEvent("beyond-native-secondary-page-index", {
              detail: { pageIndex: value },
            }));
          }
        } else if (key.startsWith("/beyond-studio/query/performer-secondarymode-")) {
          window.dispatchEvent(new CustomEvent("beyond-native-secondary-grid-mode", {
            detail: { mode: Math.round(value) },
          }));
        } else if (key.startsWith("/beyond-studio/query/performer-cuespeed-")) {
          if (nativeCueSpeed !== value && value >= 0) {
            nativeCueSpeed = value;
            window.dispatchEvent(new CustomEvent("beyond-native-cue-speed", { detail: value }));
          }
          continue;
        } else if (key.startsWith("/beyond-studio/query/performer-bpm-")) {
          nativeBpm = value;
          window.dispatchEvent(new CustomEvent("beyond-native-bpm", {
            detail: { bpm: value },
          }));
        } else if (key.startsWith("/beyond-studio/query/performer-fxsel")) {
          const match = /^\/beyond-studio\/query\/performer-fxsel([0-3])-\d+$/.exec(key);
          if (match) window.dispatchEvent(new CustomEvent("beyond-native-fx-active", {
            detail: { line: Number(match[1]), cell: Math.round(value) },
          }));
        } else if (key.startsWith("/beyond-studio/query/performer-layer-")) {
          if (value >= 1 && value <= 4 && Number.isInteger(value)) {
            activeControlLayer = value as Layer;
            window.dispatchEvent(new CustomEvent("beyond-native-layer", {
              detail: { layer: value },
            }));
          }
        } else {
          const nativeQShift = /^\/b\/QShift\/([0-7])\/Action$/i.exec(key);
          if (nativeQShift && Number.isFinite(value)) {
            const id = "QF-" + (Number(nativeQShift[1]) + 1);
            controls = [{
              id, sourceId: id, nativeValue: value,
              value: Math.round(Math.max(0, Math.min(100, value)) * 127 / 100),
            }];
          }
          // The native numbers are displayed as-is; MIDI ranges for these
          // Performer Console controls are not automatically interchangeable.
          const native: Record<string, string> = {
            speed: "LIVE-E1", hue: "LIVE-E6", saturation: "LIVE-E7",
            anim: "ANIM", zoom: "SIZE", points: "POINTS", scan: "LIVE-E8",
            clockshift: "LIVE-E3", beambrush: "BRUSH", color: "COLOR",
            fxaction0: "FX-1", fxaction1: "FX-2",
            fxaction2: "FX-3", fxaction3: "FX-4",
          };
          const name = key.split("/performer-")[1]?.split("-")[0];
          const geometry: Record<string, number> = {
            sizex: 1, sizey: 2, posx: 3, posy: 4,
          };
          const channel = /^channel([1-8])$/.exec(name || "");
          if (name && geometry[name] && activeControlLayer === 1) {
            const id = "AUX-E" + geometry[name];
            const scaled = name.startsWith("size")
              ? value * 127 / 100 : (value + 100) * 127 / 200;
            controls = [{
              id, sourceId: id, nativeValue: value,
              value: Math.max(0, Math.min(127, Math.round(scaled))),
            }];
          } else if (channel) {
            const index = Number(channel[1]);
            const id = index <= 4 ? "CH-" + index
              : activeControlLayer === 3 ? "AUX-E" + (index - 4) : null;
            if (id) {
              controls = [{
                id, sourceId: id, nativeValue: value,
                value: Math.max(0, Math.min(127, Math.round(value * 127))),
              }];
            }
          } else if (name && /^qf[0-7]$/.test(name) && Number.isFinite(value)) {
            const id = "QF-" + (Number(name.slice(2)) + 1);
            controls = [{
              id, sourceId: id, nativeValue: value,
              value: Math.round(Math.max(0, Math.min(100, value)) * 127 / 100),
            }];
          } else if (name && native[name] && Number.isFinite(value)) {
            const scaled = name === "anim" ? value * 127 / 400
              : name === "scan" ? (value - 10) * 127 / 190
              : name === "zoom" || name === "points" || name === "beambrush"
                || name.startsWith("fxaction") ? value * 127 / 100
              : name === "color" ? value * 127 / 255
              : undefined;
            controls = [{
              id: native[name], sourceId: native[name], nativeValue: value,
              ...(scaled === undefined ? {} : { value: Math.max(0, Math.min(127, Math.round(scaled))) }),
            }];
          }
        }
        if (controls.length) {
          cacheFeedback(controls);
          dispatchFeedback(controls);
        }
      }
    } else if (message.type === "error" && message.requestId?.startsWith("performer-midi-")) {
      console.error("BEYOND native MIDI:", message.error);
    }
  } catch {
    // The bridge may also emit diagnostic strings.
  }
}

function installWindowListeners() {
  if (listenersInstalled || typeof window === "undefined") return;
  listenersInstalled = true;
  loadFeedbackCache();

  window.addEventListener("message", (event: MessageEvent) => {
    const message = event.data as
      | {
          source?: string;
          type?: string;
          connected?: boolean;
          data?: string;
        }
      | undefined;

    if (!message || message.source !== "beyond-wing-parent") return;

    if (message.type === "bridge-status") {
      dispatchTransportState(
        message.connected ? "connected" : "disconnected",
      );
      return;
    }

    if (
      message.type === "bridge-message" &&
      typeof message.data === "string"
    ) {
      handleBridgeMessage(message.data);
    }
  });
}

function connectDirect() {
  const url = directBridgeUrl();

  if (!url) {
    dispatchTransportState("disconnected");
    return;
  }

  if (
    socket &&
    (socket.readyState === WebSocket.OPEN ||
      socket.readyState === WebSocket.CONNECTING)
  ) {
    return;
  }

  dispatchTransportState("connecting");

  try {
    socket = new WebSocket(url);

    socket.onopen = () => {
      dispatchTransportState("connected");
      if (isNativeBridge()) {
        connectTelemetry();
        if (laserEnabledTimer) clearInterval(laserEnabledTimer);
        laserEnabledTimer = setInterval(queryNativeLiveState, 1500);
      }
    };

    socket.onmessage = (event) => {
      handleBridgeMessage(String(event.data));
    };

    socket.onerror = () => {
      updateEngineState(false);
      dispatchTransportState("disconnected");
    };

    socket.onclose = () => {
      for (const done of commandPending.values()) done(false);
      commandPending.clear();
      updateEngineState(false);
      cuePageSocket?.close();
      cuePageSocket = null;
      cueRequest = null;
      frameRequest = null;
      if (laserEnabledTimer) clearInterval(laserEnabledTimer);
      laserEnabledTimer = null;
      if (telemetryReconnect) clearTimeout(telemetryReconnect);
      telemetryReconnect = null;
      telemetrySocket?.close();
      telemetrySocket = null;
      if (telemetryTimer) clearTimeout(telemetryTimer);
      telemetryTimer = null;
      telemetryQueue.length = 0;
      socket = null;
      dispatchTransportState("disconnected");
      scheduleReconnect();
    };
  } catch {
    socket = null;
    dispatchTransportState("disconnected");
    scheduleReconnect();
  }
}

export function ensureBridgeTransport() {
  if (typeof window === "undefined") return;

  installWindowListeners();

  if (isRelayMode()) {
    dispatchTransportState("connecting");

    window.parent.postMessage(
      {
        source: "beyond-wing",
        type: "hello",
      },
      "*",
    );

    return;
  }

  connectDirect();
}

function uiIdToControlId(id: string, layer: Layer): string | null {
  const master: Record<string, string> = {
    "MASTER-1": "MASTER-PHYSICS",
    "MASTER-2": "MASTER-BLACKOUT",
    "MASTER-3": "MASTER-PAUSE",
    "MASTER-4": "MASTER-ENABLE",
  };

  if (master[id]) return master[id];

  const bpm: Record<string, string> = {
    "BPM-1": "BPM-HALF",
    "BPM-2": "BPM-DOUBLE",
    "BPM-3": "BPM-RESYNC",
    "BPM-4": "BPM-TAP",
  };

  if (bpm[id]) return bpm[id];

  const tools: Record<string, string> = {
    "TOOL-1": "GRID-TOGGLE",
    "TOOL-2": "GRID-RESTART",
    "TOOL-3": "GRID-FLASH",
    "TOOL-4": "GRID-PAGE-UP",
    "TOOL-5": "GRID-ONE-CUE",
    "TOOL-6": "GRID-MULTI-CUE",
    "TOOL-7": "GRID-GROUPS",
    "TOOL-8": "GRID-PAGE-DOWN",
  };

  if (tools[id]) return tools[id];

  const auxEncoder = id.match(/^AUX-E([1-4])$/);
  if (auxEncoder) {
    const index = Number(auxEncoder[1]);

    if (layer === 2 || layer === 3) {
      return `AUX-L${layer}-${index}`;
    }

    return null;
  }

  if (/^LAYER-[1-4]$/.test(id)) return id;

  const grid1 = id.match(/^G1-(\d+)$/);
  if (grid1) {
    const cell = Number(grid1[1]);

    if (
      (layer === 1 || layer === 4) &&
      cell >= 1 &&
      cell <= 48
    ) {
      return `L${layer}-GRID1-${cell}`;
    }

    return null;
  }

  const grid2 = id.match(/^G2-(\d+)$/);
  if (grid2) {
    const index = Number(grid2[1]);

    if (index >= 1 && index <= 64) {
      const fxLayer =
        (Math.floor((index - 1) / 16) + 1) as Layer;
      const cell = ((index - 1) % 16) + 1;

      return `FX-L${fxLayer}-${cell}`;
    }
  }

  if (getControl(id)) return id;
  return null;
}

function toMidi(binding: MidiBinding, value: number): number[] {
  const clamped = Math.max(0, Math.min(127, Math.round(value)));
  const status =
    (binding.type === "note" ? 0x90 : 0xb0) +
    (binding.channel - 1);

  return [status, binding.number & 0x7f, clamped];
}

function sendMidi(midi: number[]): boolean {
  if (typeof window === "undefined") return false;

  if (isRelayMode()) {
    window.parent.postMessage(
      {
        source: "beyond-wing",
        type: "midi",
        midi,
      },
      "*",
    );

    return true;
  }

  if (!socket || socket.readyState !== WebSocket.OPEN) {
    ensureBridgeTransport();
    return false;
  }

  if (isNativeBridge()) {
    // Performer Console notes/CC now use the already running native SDK MIDI-in
    // endpoint instead of requiring a second Windows MIDI bridge.
    socket.send(JSON.stringify({
      protocol: "beyond-studio/v1", type: "sdkMidiIn",
      requestId: "performer-midi-" + ++nativeRequestNumber,
      command: midi[0], data1: midi[1], data2: midi[2], deviceIndex: 0,
    }));
  } else {
    socket.send(JSON.stringify({ type: "midi", midi }));
  }
  return true;
}

export function sendControlEvent(
  type: ControlEventType,
  uiId: string,
  value: number,
  layer: Layer,
): boolean {
  if (type === "controlUp" || type === "controlCancel") flushNativeContinuousObjects();
  // These commands have a known BEYOND native path. Do not route them through
  // an unrelated MIDI map or claim success from a momentary button echo.
  if (isNativeBridge()) {
    // Native Object Tree controls were read/write verified with BEYOND 5.5.
    // LAYER selection uses MIDI surface layer property, not the inactive SDK MIDI mapping.
    const bpmButton = /^BPM-([124])$/.exec(uiId);
    if (bpmButton) {
      if (type !== "controlDown") return type === "controlUp" || type === "controlCancel";
      const action = Number(bpmButton[1]);
      if (action === 1 && nativeBpm !== null) {
        return sendNativeObject("Master.BPM", nativeBpm / 2);
      }
      if (action === 2 && nativeBpm !== null) {
        return sendNativeObject("Master.BPM", nativeBpm * 2);
      }
      if (action === 4) {
        const now = performance.now();
        if (bpmTapTimes.length && now - bpmTapTimes[bpmTapTimes.length - 1] > 3000) {
          bpmTapTimes = [];
        }
        bpmTapTimes.push(now);
        bpmTapTimes = bpmTapTimes.slice(-4);
        if (bpmTapTimes.length >= 2) {
          const span = now - bpmTapTimes[0];
          const bpm = 60000 * (bpmTapTimes.length - 1) / span;
          return sendNativeObject("Master.BPM", bpm);
        }
        return true;
      }
    }
    const layerButton = /^LAYER-([1-4])$/.exec(uiId);
    if (layerButton) {
      if (type === "controlDown") return sendNativeObject("Midi1.Layer", Number(layerButton[1]));
      return type === "controlUp" || type === "controlCancel";
    }
    const auxGeometry = layer === 1 ? /^AUX-E([1-4])$/.exec(uiId) : null;
    if (auxGeometry) {
      if (type === "controlDown" || type === "controlUp" || type === "controlCancel") return true;
      if (type !== "controlChange") return false;
      const properties = ["Master.SizeX", "Master.SizeY", "Master.PositionX", "Master.PositionY"];
      const index = Number(auxGeometry[1]) - 1;
      const normalized = Math.max(0, Math.min(127, value)) / 127;
      return sendNativeContinuousObject(properties[index], index < 2 ? normalized * 100
        : (normalized * 2 - 1) * 100);
    }
    const channel = /^CH-([1-4])$/.exec(uiId);
    const auxChannel = layer === 3 ? /^AUX-E([1-4])$/.exec(uiId) : null;
    if (channel || auxChannel) {
      if (type === "controlDown" || type === "controlUp" || type === "controlCancel") return true;
      if (type !== "controlChange") return false;
      const index = channel ? Number(channel[1]) : Number(auxChannel![1]) + 4;
      return sendNativeContinuousObject("Channels." + index + ".Value",
        Math.max(0, Math.min(127, value)) / 127);
    }
    const masterFaders: Record<string, [string, number]> = {
      ANIM: ["Master.AnimationSpeed", 400],
      SIZE: ["Master.Zoom", 100],
      BRUSH: ["Master.BeamBrush", 100],
      POINTS: ["Master.VisiblePoints", 100],
      BRIGHT: ["Master.Brightness", 100],
      COLOR: ["Master.ColorSlider", 255],
      "FX-1": ["Master.Fx1Action", 100],
      "FX-2": ["Master.Fx2Action", 100],
      "FX-3": ["Master.Fx3Action", 100],
      "FX-4": ["Master.Fx4Action", 100],
    };
    const nativeMaster = masterFaders[uiId];
    if (nativeMaster) {
      if (type === "controlDown" || type === "controlUp" || type === "controlCancel") return true;
      if (type !== "controlChange") return false;
      return sendNativeContinuousObject(nativeMaster[0], Math.max(0, Math.min(127, value)) * nativeMaster[1] / 127);
    }
    const qShift = /^QF-([1-8])$/.exec(uiId);
    if (qShift) {
      if (type === "controlDown" || type === "controlUp" || type === "controlCancel") return true;
      if (type !== "controlChange") return false;
      // BEYOND 5.5 tested: /b/QShift/0/Action accepts 0..100 and native
      // queryObject QShift.0.Action reads the applied value (after OSC is enabled).
      return sendNativeContinuousObject("QShift." + (Number(qShift[1]) - 1) + ".Action",
        Math.max(0, Math.min(127, value)) * 100 / 127);
    }
    const clickMode = /^TOOL-([123])$/.exec(uiId);
    if (clickMode) {
      if (type !== "controlDown") return type === "controlUp" || type === "controlCancel";
      return sendNativeCommand("setGridClickMode", ["toggle", "restart", "flash"][Number(clickMode[1]) - 1]);
    }
    if (uiId === "BPM-3") {
      if (type !== "controlDown") return type === "controlUp" || type === "controlCancel";
      return sendNativeCommand("resyncBeat", true);
    }
    if (uiId === "MASTER-2" || uiId === "MASTER-3" || uiId === "MASTER-4"
        || uiId === "TOOL-5" || uiId === "TOOL-6") {
      if (type !== "controlDown") return type === "controlUp" || type === "controlCancel";
      if (uiId === "MASTER-2") return sendNativeCommand("setBlackout", true);
      if (uiId === "MASTER-3") {
        return sendNativeCommand("setPause", getControlFeedback("MASTER-3")?.active !== true);
      }
      if (uiId === "MASTER-4") {
        return sendNativeCommand("setOutputEnabled", getControlFeedback("MASTER-4")?.active !== true);
      }
      if (uiId === "TOOL-5") return sendNativeCommand("setCueMode", "one");
      if (uiId === "TOOL-6") return sendNativeCommand("setCueMode", "multi");
    }
    if (uiId === "LIVE-E8") {
      if (type === "controlDown" || type === "controlUp" || type === "controlCancel") return true;
      if (type !== "controlChange") return false;
      return sendNativeCommand("setLiveControl", {
        key: "scanRate", value: 10 + Math.max(0, Math.min(127, value)) * 190 / 127,
      });
    }
  }
  const controlId = uiIdToControlId(uiId, layer);
  if (!controlId) return false;

  const control = getControl(controlId);
  if (!control?.midi) return false;

  let midiValue = value;

  if (control.midi.type === "note") {
    if (type === "controlDown") {
      midiValue = 127;
    } else if (
      type === "controlUp" ||
      type === "controlCancel"
    ) {
      midiValue = 0;
    } else {
      return false;
    }
  } else {
    if (
      type === "controlUp" ||
      type === "controlCancel"
    ) {
      return true;
    }

    // Soft takeover: a touch never transmits the cached/default UI value.
    // Only actual movement (controlChange) is allowed to write into BEYOND.
    if (type === "controlDown") {
      return true;
    }

    if (type !== "controlChange") {
      return false;
    }
  }

  if (
    control.midi.type === "note" &&
    midiValue === 0 &&
    isLatchedGridControl(controlId)
  ) {
    recentOutboundGridNoteOff.set(midiKey(control.midi), Date.now());
  }

  return sendMidi(toMidi(control.midi, midiValue));
}

export function configureBridge(hostPort: string) {
  if (typeof window === "undefined") return;

  window.localStorage.setItem(
    "beyondBridge",
    normalizeBridgeAddress(hostPort),
  );

  if (socket) {
    try {
      socket.close();
    } catch {
      // Nothing else to do.
    }
  }

  socket = null;
  ensureBridgeTransport();
}

export function getTransportSnapshot() {
  return {
    active: state === "connected" ? "wifi" : null,
    wifi: state,
    usb: "disabled",
    mode: isRelayMode() ? "local-relay" : "direct",
  };
}
