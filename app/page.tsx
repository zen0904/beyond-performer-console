"use client";

import React, { PointerEvent, useCallback, useEffect, useRef, useState } from "react";
import {
  ensureBridgeTransport,
  getControlFeedback,
  queryNativeCuePage,
  queryNativeCueFrame,
  queryNativeFxNames,
  replayFeedback,
  setActiveControlLayer,
  sendControlEvent,
  sendNativeCommand,
  sendNativeObject,
  type FeedbackItem,
  type NativeCuePage,
} from "./bridge-transport";

type EventSink = (type: string, id: string, value: number, pointerId: number) => void;
type Layer = 1 | 2 | 3 | 4;
type ButtonMode = "momentary" | "toggle" | "trigger";
type TransportName = "usb" | "wifi" | null;

const FX_SWATCH: Record<string, string> = {
  red: "#f23439", orange: "#ff932f", yellow: "#ffe744", lime: "#aafa36",
  green: "#36f36c", teal: "#28d9a1", cyan: "#22edff", aqua: "#46cbf3",
  blue: "#3471ff", purple: "#a05dff", violet: "#a75ffd", magenta: "#fa50d3",
  pink: "#ff6ba7", white: "#f6f9fb", amber: "#ffb641", black: "#10151a",
};
const fxSwatchColor = (name?: string | null) =>
  name ? FX_SWATCH[name.replace(/^R>/i, "").trim().toLowerCase()] : undefined;

const clamp = (n: number, min: number, max: number) => Math.max(min, Math.min(max, n));

type FeedbackDetail = FeedbackItem | { controls?: FeedbackItem[] };

function feedbackForId(detail: FeedbackDetail | undefined, id: string): FeedbackItem | undefined {
  if (!detail) return undefined;

  if ("id" in detail) {
    return detail.id === id ? detail : undefined;
  }

  return detail.controls?.find((item) => item.id === id);
}

function Pad({
  id,
  label,
  mode = "momentary",
  active = false,
  onPress,
  onEvent,
  cue,
  cuePlaying = false,
  nativeFxActive,
  nativeFxName,
}: {
  id: string;
  label?: string;
  mode?: ButtonMode;
  active?: boolean;
  onPress?: () => void;
  onEvent: EventSink;
  cue?: { slot: number; name: string; src?: string };
  cuePlaying?: boolean;
  nativeFxActive?: boolean;
  nativeFxName?: string | null;
}) {
  const [held, setHeld] = useState<Set<number>>(new Set());
  const [latched, setLatched] = useState(false);
  const [feedback, setFeedback] = useState<FeedbackItem | null>(null);

  useEffect(() => {
    const apply = (item: FeedbackItem | undefined) => {
      if (!item) return;
      setFeedback(item);
    };

    apply(getControlFeedback(id));

    const handler = (event: Event) => {
      apply(feedbackForId((event as CustomEvent<FeedbackDetail>).detail, id));
    };

    window.addEventListener("beyond-feedback", handler as EventListener);
    return () => window.removeEventListener("beyond-feedback", handler as EventListener);
  }, [id]);

  const isPressed = held.size > 0;
  const feedbackKnown = feedback !== null;
  // The native BEYOND player list overrides transient MIDI key feedback.
  const feedbackState = cue ? (cuePlaying ? "playing" : "empty")
    : nativeFxActive !== undefined ? (nativeFxActive ? "playing" : "empty") : feedback?.state;
  const feedbackActive = cue ? cuePlaying : nativeFxActive !== undefined
    ? nativeFxActive : feedback?.active === true || feedbackState === "playing";
  const feedbackVisible = cue ? cuePlaying : nativeFxActive !== undefined
    ? nativeFxActive : feedbackActive || feedbackState === "used" || feedbackState === "focused";
  const localActive = cue ? cuePlaying || isPressed
    : nativeFxActive !== undefined ? nativeFxActive || isPressed
    : active || isPressed || (!feedbackKnown && latched);

  const fallbackFeedbackColor =
    id === "MASTER-2" || id === "MASTER-4"
      ? "#ff2448"
      : id === "MASTER-3"
        ? "#ffb020"
        : feedbackState === "focused"
          ? "#d9e2ff"
          : feedbackState === "used"
            ? "#718096"
            : "#f2f2ea";

  const beyondColor = feedback?.color || fallbackFeedbackColor;
  const className = [
    "pad",
    localActive ? "is-active" : "",
    feedbackVisible ? "has-beyond-feedback" : "",
    feedbackActive ? "beyond-active" : "",
    feedbackState ? `feedback-${feedbackState}` : "",
    cue ? "native-cue" : "",
    cuePlaying ? "native-cue-playing" : "",
    nativeFxName !== undefined ? "native-fx" : "",
    nativeFxName ? "native-fx-populated" : "",
    nativeFxActive ? "native-fx-playing" : "",
  ]
    .filter(Boolean)
    .join(" ");

  const feedbackStyle = feedbackVisible
    ? ({
        "--beyond-color": beyondColor,
        "--feedback-color": beyondColor,
      } as React.CSSProperties)
    : undefined;

  const fxSwatch = fxSwatchColor(nativeFxName);
  const shownLabel =
    id === "MASTER-2"
      ? "Blackout"
      : id === "MASTER-3"
        ? feedbackActive
          ? "PAUSED"
          : "Pause"
        : label;

  const down = (e: PointerEvent<HTMLButtonElement>) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    setHeld((prev) => {
      const next = new Set(prev);
      next.add(e.pointerId);
      return next;
    });
    if (mode === "toggle" && !onPress && !feedbackKnown && id !== "MASTER-3" && id !== "MASTER-4" && id !== "TOOL-1") {
      setLatched((v) => !v);
    }
    onPress?.();
    onEvent("controlDown", id, 127, e.pointerId);
  };

  const up = (e: PointerEvent<HTMLButtonElement>, cancelled = false) => {
    setHeld((prev) => {
      const next = new Set(prev);
      next.delete(e.pointerId);
      return next;
    });
    onEvent(cancelled ? "controlCancel" : "controlUp", id, 0, e.pointerId);
  };

  return (
    <button
      type="button"
      data-control-id={id}
      data-feedback-state={feedbackState}
      className={className}
      style={feedbackStyle}
      onPointerDown={down}
      onPointerUp={(e) => up(e)}
      onPointerCancel={(e) => up(e, true)}
      onContextMenu={(e) => e.preventDefault()}
    >
      {cue ? <>
        {cue.src ? <img className="native-cue-image" src={cue.src} alt={cue.name || ("Cue " + cue.slot)} draggable={false} /> : null}
        <span className="native-cue-name">{cue.name || (cue.src ? "Cue " + cue.slot : "")}</span>
      </> : shownLabel ? <>
        {fxSwatch && <i className="native-fx-color-swatch"
          style={{ backgroundColor: fxSwatch }} aria-hidden="true"/>}
        <span>{shownLabel}</span>
      </> : null}
    </button>
  );
}

function AbsoluteKnob({
  id,
  label,
  initial = 0,
  defaultValue = 0,
  onEvent,
}: {
  id: string;
  label: string;
  initial?: number;
  defaultValue?: number;
  onEvent: EventSink;
}) {
  const [value, setValue] = useState(initial);
  const valueRef = useRef(initial);
  const active = useRef<Map<number, { startY: number; startValue: number }>>(new Map());
  const lastTap = useRef(0);

  const applyFeedback = useCallback((item: FeedbackItem | undefined) => {
    if (!item || typeof item.value !== "number" || active.current.size > 0) return;
    const next = clamp(Math.round((item.value / 127) * 100), 0, 100);
    valueRef.current = next;
    setValue(next);
  }, []);

  useEffect(() => {
    applyFeedback(getControlFeedback(id));

    const handler = (event: Event) => {
      applyFeedback(feedbackForId((event as CustomEvent<FeedbackDetail>).detail, id));
    };

    window.addEventListener("beyond-feedback", handler as EventListener);
    return () => window.removeEventListener("beyond-feedback", handler as EventListener);
  }, [id, applyFeedback]);

  const update = (nextValue: number, pointerId: number, type = "controlChange") => {
    const next = clamp(Math.round(nextValue), 0, 100);
    valueRef.current = next;
    setValue(next);
    onEvent(type, id, Math.round(next * 1.27), pointerId);
  };

  const down = (e: PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const now = performance.now();
    if (now - lastTap.current < 320) {
      lastTap.current = 0;
      update(defaultValue, e.pointerId);
      return;
    }
    lastTap.current = now;

    // BEYOND is authoritative: sync from the latest feedback before takeover.
    const latest = getControlFeedback(id);
    if (latest && typeof latest.value === "number") {
      const synced = clamp(Math.round((latest.value / 127) * 100), 0, 100);
      valueRef.current = synced;
      setValue(synced);
    }

    e.currentTarget.setPointerCapture(e.pointerId);
    active.current.set(e.pointerId, { startY: e.clientY, startValue: valueRef.current });
    onEvent("controlDown", id, Math.round(valueRef.current * 1.27), e.pointerId);
  };

  const move = (e: PointerEvent<HTMLDivElement>) => {
    const drag = active.current.get(e.pointerId);
    if (!drag) return;
    update(drag.startValue + ((drag.startY - e.clientY) / 240) * 100, e.pointerId);
  };

  const end = (e: PointerEvent<HTMLDivElement>, cancelled = false) => {
    if (!active.current.has(e.pointerId)) return;
    active.current.delete(e.pointerId);
    onEvent(cancelled ? "controlCancel" : "controlUp", id, Math.round(valueRef.current * 1.27), e.pointerId);
    if (active.current.size === 0) applyFeedback(getControlFeedback(id));
  };

  const angle = -135 + (value / 100) * 270;

  return (
    <div className="abs-unit" data-control-id={id}>
      <div
        className="abs-touch"
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={(e) => end(e)}
        onPointerCancel={(e) => end(e, true)}
        onContextMenu={(e) => e.preventDefault()}
      >
        <div className="abs-scale" />
        <div className="abs-cap" style={{ transform: `rotate(${angle}deg)` }}>
          <i />
        </div>
      </div>
      <span>{label}</span>
    </div>
  );
}

function EndlessEncoder({
  id,
  label,
  initial = 64,
  defaultValue = 64,
  onEvent,
}: {
  id: string;
  label: string;
  initial?: number;
  defaultValue?: number;
  onEvent: EventSink;
}) {
  const LED_COUNT = 19;
  const [value, setValue] = useState(initial);
  const [nativeValue, setNativeValue] = useState<number | null>(null);
  const [touching, setTouching] = useState(false);
  const valueRef = useRef(initial);
  const active = useRef<Map<number, { startY: number; startValue: number }>>(new Map());
  const lastTap = useRef(0);

  const applyFeedback = useCallback((item: FeedbackItem | undefined) => {
    if (!item) return;
    if (typeof item.nativeValue === "number") setNativeValue(item.nativeValue);
    if (typeof item.value !== "number" || active.current.size > 0) return;
    const next = clamp(Math.round(item.value), 0, 127);
    valueRef.current = next;
    setValue(next);
  }, []);

  useEffect(() => {
    applyFeedback(getControlFeedback(id));

    const handler = (event: Event) => {
      applyFeedback(feedbackForId((event as CustomEvent<FeedbackDetail>).detail, id));
    };

    window.addEventListener("beyond-feedback", handler as EventListener);
    return () => window.removeEventListener("beyond-feedback", handler as EventListener);
  }, [id, applyFeedback]);

  const update = (nextValue: number, pointerId: number, type = "controlChange") => {
    const next = clamp(Math.round(nextValue), 0, 127);
    valueRef.current = next;
    setValue(next);
    onEvent(type, id, next, pointerId);
  };

  const down = (e: PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const now = performance.now();
    if (now - lastTap.current < 320) {
      lastTap.current = 0;
      update(defaultValue, e.pointerId);
      return;
    }
    lastTap.current = now;

    // BEYOND is authoritative: start the drag from BEYOND's latest CC value.
    const latest = getControlFeedback(id);
    if (latest && typeof latest.value === "number") {
      const synced = clamp(Math.round(latest.value), 0, 127);
      valueRef.current = synced;
      setValue(synced);
    }

    e.currentTarget.setPointerCapture(e.pointerId);
    active.current.set(e.pointerId, { startY: e.clientY, startValue: valueRef.current });
    setTouching(true);
    onEvent("controlDown", id, valueRef.current, e.pointerId);
  };

  const move = (e: PointerEvent<HTMLDivElement>) => {
    const drag = active.current.get(e.pointerId);
    if (!drag) return;
    update(drag.startValue + ((drag.startY - e.clientY) / 280) * 127, e.pointerId);
  };

  const end = (e: PointerEvent<HTMLDivElement>, cancelled = false) => {
    if (!active.current.has(e.pointerId)) return;
    active.current.delete(e.pointerId);
    if (active.current.size === 0) {
      setTouching(false);
      applyFeedback(getControlFeedback(id));
    }
    onEvent(cancelled ? "controlCancel" : "controlUp", id, valueRef.current, e.pointerId);
  };

  const activeLed = Math.round((value / 127) * (LED_COUNT - 1));

  return (
    <div className={`enc-unit ${touching ? "touching" : ""}`} data-control-id={id}>
      <div
        className="enc-touch"
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={(e) => end(e)}
        onPointerCancel={(e) => end(e, true)}
        onContextMenu={(e) => e.preventDefault()}
      >
        <div className="enc-ring" aria-hidden="true">
          {Array.from({ length: LED_COUNT }, (_, i) => {
            const angle = -135 + (270 / (LED_COUNT - 1)) * i;
            return (
              <i
                key={i}
                className={i <= activeLed ? "on" : ""}
                style={{ "--a": `${angle}deg` } as React.CSSProperties}
              />
            );
          })}
        </div>
        <div className="enc-cap" />
      </div>
      <span>{label}{nativeValue === null ? "" : " " + nativeValue.toFixed(
        Number.isInteger(nativeValue) ? 0 : 2
      )}</span>
    </div>
  );
}

function VerticalFader({
  id,
  label,
  initial = 0,
  variant = "normal",
  onEvent,
}: {
  id: string;
  label: string;
  initial?: number;
  variant?: "normal" | "color" | "led";
  onEvent: EventSink;
}) {
  const [value, setValue] = useState(initial);
  const [nativeValue, setNativeValue] = useState<number | null>(null);
  const valueRef = useRef(initial);
  const active = useRef<Map<number, { grabOffset: number }>>(new Map());

  const applyFeedback = useCallback((item: FeedbackItem | undefined) => {
    if (!item) return;
    if (typeof item.nativeValue === "number") setNativeValue(item.nativeValue);
    if (typeof item.value !== "number" || active.current.size > 0) return;
    const next = clamp(Math.round(item.value), 0, 127);
    valueRef.current = next;
    setValue(next);
  }, []);

  useEffect(() => {
    applyFeedback(getControlFeedback(id));

    const handler = (event: Event) => {
      applyFeedback(feedbackForId((event as CustomEvent<FeedbackDetail>).detail, id));
    };

    window.addEventListener("beyond-feedback", handler as EventListener);
    return () => window.removeEventListener("beyond-feedback", handler as EventListener);
  }, [id, applyFeedback]);

  const fromY = (el: HTMLDivElement, y: number, grabOffset: number) => {
    const rect = el.getBoundingClientRect();
    const top = rect.top + 8;
    const bottom = rect.bottom - 8;
    const usable = Math.max(1, bottom - top);
    const pointer = clamp(y - grabOffset, top, bottom);
    return Math.round(((bottom - pointer) / usable) * 127);
  };

  const down = (e: PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const el = e.currentTarget;

    // BEYOND is authoritative: touching alone must not jump or transmit a value.
    const latest = getControlFeedback(id);
    if (latest && typeof latest.value === "number") {
      const synced = clamp(Math.round(latest.value), 0, 127);
      valueRef.current = synced;
      setValue(synced);
    }

    el.setPointerCapture(e.pointerId);
    const rect = el.getBoundingClientRect();
    const top = rect.top + 8;
    const bottom = rect.bottom - 8;
    const handleY = bottom - (valueRef.current / 127) * (bottom - top);
    const grabOffset = Math.abs(e.clientY - handleY) < 28 ? e.clientY - handleY : 0;

    active.current.set(e.pointerId, { grabOffset });
    onEvent("controlDown", id, valueRef.current, e.pointerId);
  };

  const move = (e: PointerEvent<HTMLDivElement>) => {
    const drag = active.current.get(e.pointerId);
    if (!drag) return;
    const next = fromY(e.currentTarget, e.clientY, drag.grabOffset);
    valueRef.current = next;
    setValue(next);
    onEvent("controlChange", id, next, e.pointerId);
  };

  const end = (e: PointerEvent<HTMLDivElement>, cancelled = false) => {
    if (!active.current.has(e.pointerId)) return;
    active.current.delete(e.pointerId);
    onEvent(cancelled ? "controlCancel" : "controlUp", id, valueRef.current, e.pointerId);
    if (active.current.size === 0) applyFeedback(getControlFeedback(id));
  };

  const pct = (value / 127) * 100;

  return (
    <div className={`fader-unit ${variant}`} data-control-id={id}>
      <div
        className="fader-touch"
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={(e) => end(e)}
        onPointerCancel={(e) => end(e, true)}
        onContextMenu={(e) => e.preventDefault()}
      >
        <div className="rail" />
        <div className="fader-level" aria-hidden="true">
          <div className="fader-level-fill" style={{ height: `${pct}%` }} />
          {Array.from({ length: 11 }, (_, i) => <i key={i} style={{ bottom: `${i * 10}%` }} />)}
        </div>
        {variant === "led" ? <div className="mini-meter"><i/><i/><i/><i/><i/></div> : null}
        {variant === "color" ? <div className="rainbow" /> : null}
        <div className="fader-cap" style={{ top: `${100 - pct}%` }}><i /></div>
      </div>
      <span>{label}{nativeValue === null ? "" : " " + nativeValue.toFixed(
        Number.isInteger(nativeValue) ? 0 : 2
      )}</span>
    </div>
  );
}

const LAYER_NAMES: Record<Layer, string> = {
  1: "Content",
  2: "Colors",
  3: "Zones",
  4: "Content 2",
};

/*
  TEXT/LABEL MAP ONLY.
  These strings mirror the functional legends documented for the Performer Console.
  They do not change control IDs, layout, sizing, positions, MIDI behavior, or feedback.
*/
const AUX_ENCODER_LEGEND: Record<Layer, string> = {
  1: "Geometric Live Effects",
  2: "Channels 5-8",
  3: "Channels 5-8",
  4: "DMX Channel Outs 1-4",
};

const GRID1_LEGEND: Record<Layer, string> = {
  1: "Main Workspace",
  2: "White+ Color / Cue-Sft Beat / Ef-Sft Beat Presets",
  3: "Zone Flips / Selection Directionality / Groups",
  4: "2nd Workspace",
};

const GRID2_LEGEND: Record<Layer, string> = {
  1: "QuickFX / Color Picker / Zone Selection / Keys",
  2: "Color Channels 1-4 / Individual Color Selections",
  3: "Individual Zone Selections",
  4: "Keys 1 / 8×8 Grid",
};

const AUX_BUTTON_LEGEND: Record<Layer, string> = {
  1: "Grid UI Options",
  2: "Color Palette Presets",
  3: "Zone User Presets",
  4: "2nd Workspace Functions",
};

export default function Home() {
  const [layer, setLayer] = useState<Layer>(1);
  const [cuePage, setCuePage] = useState(1);
  const [nativeCue, setNativeCue] = useState<NativeCuePage | null>(null);
  const [playingCues, setPlayingCues] = useState<{ page: number; slot: number }[]>([]);
  const [animatedFrames, setAnimatedFrames] = useState<Record<number, string>>({});
  const [previewSlot, setPreviewSlot] = useState<number | null>(null);
  const [previewTimeMs, setPreviewTimeMs] = useState(0);
  const [previewFrame, setPreviewFrame] = useState<{slot: number; timeMs: number; src: string} | null>(null);
  const playbackStarted = useRef<Map<string, number>>(new Map());
  const activePlayers = useRef<{ page: number; slot: number }[]>([]);
  const activePointers = useRef<Map<number, string>>(new Map());
  const nativePagePointers = useRef<Set<number>>(new Set());
  const nativeCuePointers = useRef<Set<number>>(new Set());
  const [activeCount, setActiveCount] = useState(0);
  const [engineOnline, setEngineOnline] = useState(false);
  const [gridMode, setGridMode] = useState<number | null>(null);
  const [nativeBpm, setNativeBpm] = useState<number | null>(null);
  const [fxNames, setFxNames] = useState<Record<number, string>>({});
  const [fxSelected, setFxSelected] = useState<Record<number, number>>({});
  const [transport, setTransport] = useState<{
    active: TransportName;
    usb: string;
    wifi: string;
  }>({ active: null, usb: "disabled", wifi: "disabled" });

  useEffect(() => {
    ensureBridgeTransport();

    const transportHandler = (event: Event) => {
      const detail = (event as CustomEvent).detail;
      setTransport({
        active: detail?.active ?? null,
        usb: detail?.usb?.state ?? "disabled",
        wifi: detail?.wifi?.state ?? "disabled",
      });
    };

    const engineHandler = (event: Event) => {
      setEngineOnline((event as CustomEvent<{online:boolean}>).detail.online);
    };
    const modeHandler = (event: Event) => {
      setGridMode((event as CustomEvent<{mode:number}>).detail.mode);
    };
    const bpmHandler = (event: Event) => {
      setNativeBpm((event as CustomEvent<{bpm:number}>).detail.bpm);
    };
    const fxHandler = (event: Event) => {
      const { line, cell } = (event as CustomEvent<{line:number;cell:number}>).detail;
      setFxSelected((prev) => prev[line] === cell ? prev : { ...prev, [line]: cell });
    };
    const layerHandler = (event: Event) => {
      setLayer((event as CustomEvent<{layer:Layer}>).detail.layer);
    };
    const pageHandler = (event: Event) => {
      // Grid.PageIndex is the actual 0-based BEYOND Grid1 page selection.
      // Unlike localStorage, it also follows changes made in BEYOND and on other controllers.
      const index = (event as CustomEvent<{pageIndex:number}>).detail.pageIndex;
      const page = index + 1;
      window.localStorage.setItem("beyondActivePage", String(page));
      setCuePage((current) => current === page ? current : page);
    };
    window.addEventListener("beyond-native-grid-mode", modeHandler as EventListener);
    window.addEventListener("beyond-native-fx-active", fxHandler as EventListener);
    window.addEventListener("beyond-native-bpm", bpmHandler as EventListener);
    window.addEventListener("beyond-native-layer", layerHandler as EventListener);
    window.addEventListener("beyond-native-page-index", pageHandler as EventListener);
    window.addEventListener("beyond-transport-state", transportHandler as EventListener);
    window.addEventListener("beyond-engine-state", engineHandler as EventListener);
    window.setTimeout(replayFeedback, 0);

    return () => {
      window.removeEventListener("beyond-transport-state", transportHandler as EventListener);
      window.removeEventListener("beyond-engine-state", engineHandler as EventListener);
      window.removeEventListener("beyond-native-grid-mode", modeHandler as EventListener);
      window.removeEventListener("beyond-native-fx-active", fxHandler as EventListener);
      window.removeEventListener("beyond-native-bpm", bpmHandler as EventListener);
      window.removeEventListener("beyond-native-layer", layerHandler as EventListener);
      window.removeEventListener("beyond-native-page-index", pageHandler as EventListener);
    };
  }, []);

  useEffect(() => {
    const readFx = () => { queryNativeFxNames(); };
    const onName = (event: Event) => {
      const { line, cell, name } = (event as CustomEvent<{
        line: number; cell: number; name: string
      }>).detail;
      if (line < 0 || line > 3 || cell < 0 || cell > 15) return;
      setFxNames((prev) => ({ ...prev, [line * 16 + cell]: name }));
    };
    window.addEventListener("beyond-native-fx-name", onName);
    window.addEventListener("beyond-transport-state", readFx);
    readFx();
    const timer = window.setInterval(readFx, 60000);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("beyond-native-fx-name", onName);
      window.removeEventListener("beyond-transport-state", readFx);
    };
  }, []);

  useEffect(() => {
    const saved = Number(window.localStorage.getItem("beyondActivePage") || "1");
    if (Number.isInteger(saved) && saved >= 1) setCuePage(saved);
  }, []);

  useEffect(() => {
    setNativeCue(null);
    setAnimatedFrames({});
    setPreviewSlot(null);
    setPreviewFrame(null);
    const onNativePage = (event: Event) => {
      const result = (event as CustomEvent<NativeCuePage>).detail;
      if (result.page !== cuePage) return;
      setNativeCue(result);
      activePlayers.current = result.activePlayers;
      setPlayingCues(result.activePlayers);
    };
    const onPlayers = (event: Event) => {
      const next = (event as CustomEvent<{ page: number; slot: number }[]>).detail;
      activePlayers.current = next;
      setPlayingCues(next);
    };
    const onFrame = (event: Event) => {
      const { page, slot, pngBase64 } = (event as CustomEvent<{
        page: number; slot: number; pngBase64: string
      }>).detail;
      if (page === cuePage) {
        setAnimatedFrames((prev) => ({ ...prev, [slot]: "data:image/png;base64," + pngBase64 }));
      }
    };
    const tick = () => { queryNativeCuePage(cuePage); };
    window.addEventListener("beyond-native-cue-page", onNativePage);
    window.addEventListener("beyond-native-cue-players", onPlayers);
    window.addEventListener("beyond-native-cue-frame", onFrame);
    window.addEventListener("beyond-transport-state", tick);
    tick();
    const timer = window.setInterval(tick, 1800);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("beyond-native-cue-page", onNativePage);
      window.removeEventListener("beyond-native-cue-players", onPlayers);
      window.removeEventListener("beyond-native-cue-frame", onFrame);
      window.removeEventListener("beyond-transport-state", tick);
    };
  }, [cuePage]);

  useEffect(() => {
    // A playing Cue's images are rendered by BEYOND at requested times.
    // There is no native player playhead timestamp, so animation phase is approximate.
    let roundRobin = 0;
    const timer = window.setInterval(() => {
      if (previewSlot !== null) return;
      const running = activePlayers.current.filter((item) => item.page === cuePage);
      const keys = new Set(running.map((item) => item.page + ":" + item.slot));
      for (const key of playbackStarted.current.keys()) {
        if (!keys.has(key)) playbackStarted.current.delete(key);
      }
      for (const item of running) {
        const key = item.page + ":" + item.slot;
        if (!playbackStarted.current.has(key)) playbackStarted.current.set(key, Date.now());
      }
      if (!running.length) {
        setAnimatedFrames((prev) => Object.keys(prev).length ? {} : prev);
        return;
      }
      const item = running[roundRobin++ % running.length];
      const started = playbackStarted.current.get(item.page + ":" + item.slot) ?? Date.now();
      queryNativeCueFrame(item.page, item.slot, (Date.now() - started) % 60000);
    }, 900);
    return () => window.clearInterval(timer);
  }, [cuePage, previewSlot]);

  // Inspector reuses the Rust 256px cuethumb(time) renderer. It never triggers playback.
  useEffect(() => {
    if (previewSlot === null) return;
    const receive = (event: Event) => {
      const frame = (event as CustomEvent<{
        page: number; slot: number; timeMs?: number; pngBase64: string
      }>).detail;
      if (frame.page === cuePage && frame.slot === previewSlot && frame.timeMs === previewTimeMs) {
        setPreviewFrame({ slot: frame.slot, timeMs: previewTimeMs,
          src: "data:image/png;base64," + frame.pngBase64 });
      }
    };
    window.addEventListener("beyond-native-cue-frame", receive);
    // A previous playing-cue thumbnail may still be in flight when inspector opens.
    const timer = window.setInterval(() => {
      if (queryNativeCueFrame(cuePage, previewSlot, previewTimeMs)) {
        window.clearInterval(timer);
      }
    }, 220);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("beyond-native-cue-frame", receive);
    };
  }, [cuePage, previewSlot, previewTimeMs]);

  const onEvent = useCallback<EventSink>((type, id, value, pointerId) => {
    if (type === "controlDown") activePointers.current.set(pointerId, id);
    if (type === "controlUp" || type === "controlCancel") activePointers.current.delete(pointerId);
    setActiveCount(activePointers.current.size);
    const fxButton = /^G2-([0-9]+)$/.exec(id);
    if (fxButton && layer === 1) {
      // BEYOND FX names and current Master.Fx1-4 selections are authoritative.
      const index = Number(fxButton[1]) - 1;
      const line = Math.floor(index / 16);
      const cell = index % 16;
      if (type === "controlDown" && fxNames[index]) {
        sendNativeObject("Master.Fx" + (line + 1),
          fxSelected[line] === cell ? -1 : cell);
      }
      return;
    }
    const cueButton = /^G1-(\d+)$/.exec(id);
    if (cueButton && layer === 1 && nativeCue?.page === cuePage
        && [1, 2, 3, 4].includes(gridMode ?? -1)) {
      const slot = Number(cueButton[1]);
      if (nativeCue.cues.find((item) => item.slot === slot)?.empty !== false) return;
      if (type === "controlDown") {
        const action = gridMode === 4 ? "restart"
          : gridMode === 1 || gridMode === 2 ? "flashOn" : "toggle";
        if (sendNativeCommand("playCue", { page: cuePage, slot, action })) {
          nativeCuePointers.current.add(pointerId);
          return;
        }
      }
      if ((type === "controlUp" || type === "controlCancel")
          && nativeCuePointers.current.delete(pointerId)) {
        if (gridMode === 1 || gridMode === 2) {
          sendNativeCommand("playCue", { page: cuePage, slot, action: "flashOff" });
        }
        return;
      }
    }
    if (id === "TOOL-4" || id === "TOOL-8") {
      // BEYOND handles PageUp/Down by category. Never calculate a local page
      // number and pretend BEYOND accepted it: its Grid.PageIndex is definitive.
      if (type === "controlDown") {
        if (sendNativeCommand("navigatePage", id === "TOOL-8" ? "next" : "prev")) {
          nativePagePointers.current.add(pointerId);
          return;
        }
      }
      if (nativePagePointers.current.delete(pointerId)) return;
    }
    sendControlEvent(type, id, value, layer);
  }, [layer, cuePage, gridMode, nativeCue, fxNames, fxSelected]);

  const cueImages = new Map((nativeCue?.thumbnails ?? []).map(
    (item) => [item.slot, "data:image/png;base64," + item.pngBase64],
  ));
  const cueNames = new Map((nativeCue?.cues ?? []).map((item) => [item.slot, item]));
  const playingSlots = new Set(playingCues.filter((item) => item.page === cuePage).map((item) => item.slot));
  const previewSlots = nativeCue?.cues.filter((cue) => !cue.empty).map((cue) => cue.slot) ?? [];
  const selectedPreviewCue = nativeCue?.cues.find((cue) => cue.slot === previewSlot);
  const openPreview = () => {
    const first = playingCues.find((item) => item.page === cuePage)?.slot
      ?? previewSlots[0];
    if (first === undefined) return;
    setPreviewSlot(first);
    setPreviewTimeMs(0);
    setPreviewFrame(null);
  };
  const selectPreviewSlot = (slot: number) => {
    setPreviewSlot(slot);
    setPreviewTimeMs(0);
    setPreviewFrame(null);
  };

  return (
    <main className="surface">
      <a className="mode-switch-top" href="./studio.html?layout=touch">Studio 模式 ⇄</a>

      <section className="top-row">
        <div className="aux-encoders">
          <div className="caption">
            AUX Encoders: <b style={{ fontSize: "1.12em" }}>{AUX_ENCODER_LEGEND[layer]}</b>
          </div>
          {[1,2,3,4].map((n) => (
            <EndlessEncoder key={String(layer) + "-" + n} id={"AUX-E" + n}
              label={layer === 3 ? "Channel " + (n + 4) : "AUX " + n}
              onEvent={onEvent}/>
          ))}
        </div>

        <div className="master">
          <div className="caption">Master Functions</div>
          {["Physics","Blackout","Pause","Enable / Disable"].map((label, i) => (
            <Pad key={label} id={`MASTER-${i+1}`} label={label} mode={i === 2 || i === 3 ? "toggle" : "momentary"} onEvent={onEvent}/>
          ))}
        </div>
      </section>

      <section className="grid-row">
        <div className="grid-block">
          <div className="caption">
            Grid 2: <b style={{ fontSize: "1.12em" }}>{GRID2_LEGEND[layer]}</b>
          </div>
          <div className="grid grid2">
            {Array.from({ length: 64 }, (_, i) => (
              <Pad key={i} id={`G2-${i+1}`}
                label={layer === 1 ? fxNames[i] || `${Math.floor(i / 16) + 1}·${i % 16 + 1}`
                  : String(i + 1)}
                nativeFxName={layer === 1 ? fxNames[i] ?? null : undefined}
                nativeFxActive={layer === 1 ? fxSelected[Math.floor(i / 16)] === i % 16 : undefined}
                onEvent={onEvent}/>
            ))}
          </div>
        </div>

        <div className="grid-block">
          <div className="caption">
            Grid 1: <b style={{ fontSize: "1.12em" }}>{GRID1_LEGEND[layer]}</b>
            {layer === 1 && <span className="native-cue-page-label">
              P{cuePage} {nativeCue?.pages[cuePage - 1] ?? ""} · BEYOND
            </span>}
          </div>
          {layer === 1 && <button
            className="cue-inspect-open" type="button"
            disabled={!nativeCue || previewSlots.length === 0}
            onClick={openPreview} title="在不播放的情況下放大檢查原廠 Cue 動畫">
            放大預覽
          </button>}
          <div className="grid grid1">
            {Array.from({ length: 48 }, (_, i) => (
              <Pad key={i} id={"G1-" + (i+1)} onEvent={onEvent}
                cue={nativeCue && layer === 1 ? {
                  slot: i + 1,
                  name: cueNames.get(i + 1)?.name ?? "",
                  src: playingSlots.has(i + 1)
                    ? animatedFrames[i + 1] ?? cueImages.get(i + 1)
                    : cueImages.get(i + 1),
                } : undefined}
                cuePlaying={layer === 1 && playingSlots.has(i + 1)}
              />
            ))}
          </div>
        </div>
      </section>

      <section className="controls-row row-knobs-layers">
        <div className="fx-channels">
          <div className="subgroup"><span>FX Action</span>
            <div className="four-knobs">
              {[1,2,3,4].map((n) => <EndlessEncoder key={n} id={`FX-${n}`} label={`${n}`} initial={0} defaultValue={0} onEvent={onEvent}/>)}
            </div>
          </div>
          <div className="subgroup"><span>Channels</span>
            <div className="four-knobs">
              {[1,2,3,4].map((n) => <EndlessEncoder key={n} id={`CH-${n}`} label={`${n}`} initial={0} defaultValue={0} onEvent={onEvent}/>)}
            </div>
          </div>
        </div>

        <div className="layers">
          {[1,2,3,4].map((n) => (
            <div className="named-key" key={n}>
              <span>Layer {n}</span>
              <Pad id={`LAYER-${n}`} active={layer === n} onPress={() => { setLayer(n as Layer); setActiveControlLayer(n as Layer); }} onEvent={onEvent}/>
              <small>{LAYER_NAMES[n as Layer]}</small>
            </div>
          ))}
        </div>

        <div className="bpm">
          {["Half","Double","Resync","Tap"].map((label, i) => (
            <div className="named-key" key={label}>
              <span>{label}</span>
              <Pad id={`BPM-${i+1}`} onEvent={onEvent}/>
              <small>{i === 3 && nativeBpm !== null ? Math.round(nativeBpm) + " BPM" : "BPM"}</small>
            </div>
          ))}
        </div>
      </section>

      <section className="controls-row row-buttons">
        <div className="cc-buttons">
          {["CC1","CC2","CC3","CC4"].map((label, i) => (
            <div className="named-key cc" key={label}>
              <Pad id={`CC-${i+1}`} onEvent={onEvent}/>
              <span>{label}</span>
            </div>
          ))}
        </div>

        <div className="aux-buttons">
          <div className="caption">
            AUX Button Panel: <b style={{ fontSize: "1.12em" }}>{AUX_BUTTON_LEGEND[layer]}</b>
          </div>
          {Array.from({ length: 16 }, (_, i) => (
            <Pad key={i} id={`AUX-B${i+1}`} label={`${i+1}`} onEvent={onEvent}/>
          ))}
        </div>

        <div className="content-tools">
          {["Toggle","Restart","Flash","Page Up","One Cue","Multi Cue","Groups","Page Down"].map((label, i) => (
            <div className="tool-key" key={label}>
              <span>{label}</span>
              <Pad id={`TOOL-${i+1}`} mode={i === 0 ? "toggle" : "momentary"}
                active={i === 0 ? gridMode === 3
                  : i === 1 ? gridMode === 4
                  : i === 2 ? gridMode === 1 || gridMode === 2
                  : i === 4 ? nativeCue?.cueMode === "single"
                  : i === 5 ? nativeCue?.cueMode === "multi" : false}
                onEvent={onEvent}/>
            </div>
          ))}
        </div>
      </section>

      <section className="controls-row row-encoder-banks">
        <div className="qshift-knobs">
          <div className="caption">Q-Shift</div>
          {[1,2,3,4,5,6,7,8].map((n) => (
            <EndlessEncoder key={n} id={`Q-${n}`} label={`${n}`} initial={0} defaultValue={0} onEvent={onEvent}/>
          ))}
        </div>

        <div className="live-encoders">
          <div className="caption">LIVE CONTROL EFFECTS</div>
          {["Cue Speed","RotoZ Move","Cue-Sft Clock","Ef-Sft Clock","Brush Shift","Hue Shift","Saturation","Scanrate"].map((label, i) => (
            <EndlessEncoder key={label} id={`LIVE-E${i+1}`} label={label} defaultValue={i === 2 || i === 3 ? 0 : 64} initial={i === 2 || i === 3 ? 0 : 64} onEvent={onEvent}/>
          ))}
        </div>
      </section>

      <section className="fader-row">
        <div className="qshift-faders">
          {[1,2,3,4,5,6,7,8].map((n) => (
            <VerticalFader key={n} id={`QF-${n}`} label={`${n}`} initial={0} onEvent={onEvent}/>
          ))}
        </div>

        <div className="live-faders">
          <VerticalFader id="ANIM" label="Anim Speed" initial={38} variant="led" onEvent={onEvent}/>
          <VerticalFader id="SIZE" label="Size XY" initial={62} onEvent={onEvent}/>
          <VerticalFader id="CUESFT" label="Cue-Sft Beat" initial={0} onEvent={onEvent}/>
          <VerticalFader id="EFSFT" label="Ef-Sft Beat" initial={0} onEvent={onEvent}/>
          <VerticalFader id="BRUSH" label="Brush Value" initial={62} onEvent={onEvent}/>
          <VerticalFader id="COLOR" label="Color" initial={62} variant="color" onEvent={onEvent}/>
          <VerticalFader id="POINTS" label="Visible Points" initial={95} onEvent={onEvent}/>
          <VerticalFader id="BRIGHT" label="Brightness" initial={127} onEvent={onEvent}/>
        </div>
      </section>

      {previewSlot !== null && layer === 1 && <div
        className="live-preview-backdrop"
        onPointerDown={(event) => { if (event.target === event.currentTarget) setPreviewSlot(null); }}>
        <section className="live-preview-dialog" role="dialog" aria-label="BEYOND Cue 原生預覽">
          <header className="live-preview-header">
            <strong>BEYOND 原生 Cue 預覽</strong>
            <button type="button" onClick={() => setPreviewSlot(null)}>關閉 ×</button>
          </header>
          <div className="live-preview-content">
            <div className="live-preview-picture">
              {(previewFrame?.slot === previewSlot && previewFrame.timeMs === previewTimeMs
                ? previewFrame.src : cueImages.get(previewSlot)) &&
                <img
                  src={previewFrame?.slot === previewSlot && previewFrame.timeMs === previewTimeMs
                    ? previewFrame.src : cueImages.get(previewSlot)}
                  alt={selectedPreviewCue?.name ?? "Cue"}
                  draggable={false}/>}
            </div>
            <div className="live-preview-fields">
              <div className="live-preview-status">
                P{cuePage} · Cue {previewSlot}
                {playingSlots.has(previewSlot) && <b> 播放中</b>}
              </div>
              <strong>{selectedPreviewCue?.name || "未命名 Cue"}</strong>
              {selectedPreviewCue?.comment && <p className="live-preview-comment">
                {selectedPreviewCue.comment}
              </p>}
              <label>選擇 Cue
                <select value={previewSlot}
                  onChange={(event) => selectPreviewSlot(Number(event.target.value))}>
                  {nativeCue?.cues.filter((cue) => !cue.empty).map((cue) =>
                    <option key={cue.slot} value={cue.slot}>
                      {cue.slot} · {cue.name || "未命名"}
                    </option>)}
                </select>
              </label>
              <div className="live-preview-nav">
                <button type="button" disabled={previewSlots.indexOf(previewSlot) <= 0}
                  onClick={() => selectPreviewSlot(previewSlots[previewSlots.indexOf(previewSlot) - 1])}>
                  上一格
                </button>
                <button type="button" disabled={previewSlots.indexOf(previewSlot) >= previewSlots.length - 1}
                  onClick={() => selectPreviewSlot(previewSlots[previewSlots.indexOf(previewSlot) + 1])}>
                  下一格
                </button>
              </div>
              <label>動畫影格 · {(previewTimeMs / 1000).toFixed(2)} 秒
                <input type="range" min="0" max="20000" step="250" value={previewTimeMs}
                  onChange={(event) => {
                    setPreviewTimeMs(Number(event.target.value));
                    setPreviewFrame(null);
                  }}/>
              </label>
              <small>從 BEYOND 取得 256px 原生影格；預覽不會觸發 Cue。</small>
            </div>
          </div>
        </section>
      </div>}
      <div className="status">
        LAYER {layer} · {LAYER_NAMES[layer]} · {activeCount} TOUCH ·
        BEYOND {engineOnline ? "ONLINE" : "OFFLINE"} · TRANSPORT {transport.active ? transport.active.toUpperCase() : "OFF"} ·
        USB {transport.usb.toUpperCase()} · WIFI {transport.wifi.toUpperCase()}
      </div>
    </main>
  );
}
