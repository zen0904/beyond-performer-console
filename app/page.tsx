"use client";

import React, { PointerEvent, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  ensureBridgeTransport,
  getControlFeedback,
  queryNativeCuePage,
  queryNativeCueFrame,
  startNativeCueAnimation,
  queryNativeFxNames,
  replayFeedback,
  setActiveControlLayer,
  sendControlEvent,
  sendNativeCommand,
  sendNativeObject,
  type FeedbackItem,
  type NativeCuePage,
  type NativeCueAnimationBatch,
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

// Frame updates are scoped to each visible Cue image. The parent Live console
// does not re-render 112+ pads on every animation tick. A known last frame
// stays visible during Flash press/release, even if BEYOND stops the player.
function NativeCueArtwork({
  page, slot, src, name,
}: {
  page: number; slot: number; src: string; name: string;
}) {
  const ref = useRef<HTMLImageElement>(null);
  const identity = useRef("");
  const lastStaticSrc = useRef("");
  const received = useRef(false);
  // React's src reconciliation used to overwrite an actively animated image
  // with the page's first static thumbnail every time metadata was polled.
  // Retain the previous bitmap until the NEXT page's thumbnail is decoded.
  useLayoutEffect(() => {
    const key = page + ":" + slot;
    const sameCue = identity.current === key;
    const srcChanged = lastStaticSrc.current !== src;
    lastStaticSrc.current = src;
    if (sameCue && (!srcChanged || received.current)) return;
    identity.current = key;
    if (!sameCue) received.current = false;
    const element = ref.current;
    if (!element) return;
    // WebKit can expose onload before the PNG has been decoded; switching
    // src at that point briefly paints a blank pad. Decode first, then swap
    // the existing DOM image without ever unmounting the pad.
    const preload = new Image();
    preload.src = src;
    let cancelled = false;
    const swap = () => {
      if (!cancelled && identity.current === key
          && !received.current && element.isConnected) element.src = src;
    };
    if (typeof preload.decode === "function") {
      void preload.decode().then(swap, swap);
    } else if (preload.complete) {
      swap();
    } else {
      preload.onload = swap;
    }
    return () => { cancelled = true; preload.onload = null; };
  }, [page, slot, src]);
  useEffect(() => {
    const handler = (event: Event) => {
      const batch = (event as CustomEvent<NativeCueAnimationBatch>).detail;
      if (batch.page !== page) return;
      const base64 = batch.frames.get(slot);
      if (!base64 || !ref.current) return;
      const next = "data:image/png;base64," + base64;
      if (ref.current.src !== next) ref.current.src = next;
      received.current = true;
    };
    window.addEventListener("beyond-native-cue-animation", handler);
    return () => window.removeEventListener("beyond-native-cue-animation", handler);
  }, [page, slot]);

  return <img className="native-cue-image" ref={ref} alt=""
    aria-label={name} draggable={false}/>;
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
  cue?: { page: number; slot: number; name: string; src?: string };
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

  const fxSwatch = fxSwatchColor(nativeFxName);
  const stateColor = fxSwatch
    ?? (nativeFxName !== undefined ? "#af9dee" : feedback?.color)
    ?? (id === "MASTER-2" ? "#f65c68"
      : id === "MASTER-3" ? "#ffbd57"
      : id === "MASTER-4" ? "#65df87" : "#73e5a0");
  const feedbackStyle = {
    "--state-color": stateColor,
    ...(fxSwatch ? { "--fx-color": fxSwatch } : {}),
    ...(feedbackVisible ? {
      "--beyond-color": stateColor,
      "--feedback-color": stateColor,
    } : {}),
  } as React.CSSProperties;
  const shownLabel =
    id === "MASTER-2"
      ? feedbackKnown && feedbackActive ? "BLACKOUT ON" : "Blackout"
      : id === "MASTER-3"
        ? feedbackKnown && feedbackActive ? "PAUSED" : "Pause"
        : id === "MASTER-4" && feedbackKnown
          ? feedbackActive ? "OUTPUT ON" : "OUTPUT OFF"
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
      data-native-status={feedbackKnown ? feedbackActive ? "on" : "off" : "unknown"}
      className={className}
      style={feedbackStyle}
      onPointerDown={down}
      onPointerUp={(e) => up(e)}
      onPointerCancel={(e) => up(e, true)}
      onContextMenu={(e) => e.preventDefault()}
    >
      {cue ? <>
        {cue.src ? <NativeCueArtwork
          page={cue.page} slot={cue.slot} src={cue.src}
          name={cue.name || ("Cue " + cue.slot)}/> : null}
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
    // Keep the just-sent live value on screen. Cached feedback may predate
    // the drag; the next NEW native readback will reconcile it.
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
      // Do not snap back to cached pre-drag feedback.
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
    // The latest thumb position stays displayed until fresh BEYOND readback.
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
  const [secondaryPage, setSecondaryPage] = useState(1);
  const [secondaryGridMode, setSecondaryGridMode] = useState<number | null>(null);
  const shownPage = layer === 4 ? secondaryPage : cuePage;
  const [nativeCue, setNativeCue] = useState<NativeCuePage | null>(null);
  const cuePageRef = useRef(1);
  const secondaryPageRef = useRef(1);
  const secondaryPageTransition = useRef<{ target: number; started: number } | null>(null);
  const pageTransition = useRef<{ target: number; started: number } | null>(null);
  const [fixedKeys, setFixedKeys] = useState<NativeCuePage | null>(null);
  const [playingCues, setPlayingCues] = useState<{ page: number; slot: number }[]>([]);
  const cueCache = useRef<Map<number, NativeCuePage>>(new Map());
  const [previewSlot, setPreviewSlot] = useState<number | null>(null);
  const [previewTimeMs, setPreviewTimeMs] = useState(0);
  const [previewFrame, setPreviewFrame] = useState<{slot: number; timeMs: number; src: string} | null>(null);

  const activePlayers = useRef<{ page: number; slot: number }[]>([]);
  const activePointers = useRef<Map<number, string>>(new Map());
  const nativePagePointers = useRef<Set<number>>(new Set());
  const nativeCuePointers = useRef<Map<number, {
    page: number; slot: number; flash: boolean;
  }>>(new Map());
  const [activeCount, setActiveCount] = useState(0);
  const [engineOnline, setEngineOnline] = useState(false);
  const [gridMode, setGridMode] = useState<number | null>(null);
  const shownMode = layer === 4 ? secondaryGridMode : gridMode;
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
    const secondaryPageHandler = (event: Event) => {
      const index = (event as CustomEvent<{pageIndex:number}>).detail.pageIndex;
      const actual = index + 1;
      const pending = secondaryPageTransition.current;
      if (pending && pending.target !== actual
          && performance.now() - pending.started < 4500) return;
      secondaryPageTransition.current = null;
      secondaryPageRef.current = actual;
      setSecondaryPage((current) => current === actual ? current : actual);
    };
    const secondaryModeHandler = (event: Event) => {
      setSecondaryGridMode((event as CustomEvent<{mode:number}>).detail.mode);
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
      const pending = pageTransition.current;
      // Native readback may still report the OLD page after Page Up/Down
      // was accepted. Keep the new page visible until BEYOND catches up.
      if (pending && pending.target !== page
          && performance.now() - pending.started < 4500) return;
      pageTransition.current = null;
      cuePageRef.current = page;
      window.localStorage.setItem("beyondActivePage", String(page));
      setCuePage((current) => current === page ? current : page);
    };
    window.addEventListener("beyond-native-grid-mode", modeHandler as EventListener);
    window.addEventListener("beyond-native-fx-active", fxHandler as EventListener);
    window.addEventListener("beyond-native-bpm", bpmHandler as EventListener);
    window.addEventListener("beyond-native-layer", layerHandler as EventListener);
    window.addEventListener("beyond-native-page-index", pageHandler as EventListener);
    window.addEventListener("beyond-native-secondary-page-index", secondaryPageHandler as EventListener);
    window.addEventListener("beyond-native-secondary-grid-mode", secondaryModeHandler as EventListener);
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
      window.removeEventListener("beyond-native-secondary-page-index", secondaryPageHandler as EventListener);
      window.removeEventListener("beyond-native-secondary-grid-mode", secondaryModeHandler as EventListener);
    };
  }, []);

  useEffect(() => {
    const readFx = () => { queryNativeFxNames(); };
    const names = new Map<number, string>();
    let flushTimer: number | null = null;
    const flush = () => {
      flushTimer = null;
      if (!names.size) return;
      const updates = [...names];
      names.clear();
      setFxNames((prev) => {
        if (updates.every(([i, name]) => prev[i] === name)) return prev;
        const next = { ...prev };
        for (const [i, name] of updates) next[i] = name;
        return next;
      });
    };
    const onName = (event: Event) => {
      const { line, cell, name } = (event as CustomEvent<{
        line: number; cell: number; name: string
      }>).detail;
      if (line < 0 || line > 3 || cell < 0 || cell > 15) return;
      names.set(line * 16 + cell, name);
      if (flushTimer === null) flushTimer = window.setTimeout(flush, 90);
    };
    window.addEventListener("beyond-native-fx-name", onName);
    window.addEventListener("beyond-telemetry-ready", readFx);
    readFx();
    const timer = window.setInterval(readFx, 60000);
    return () => {
      window.clearInterval(timer);
      if (flushTimer !== null) window.clearTimeout(flushTimer);
      window.removeEventListener("beyond-native-fx-name", onName);
      window.removeEventListener("beyond-telemetry-ready", readFx);
    };
  }, []);

  useEffect(() => {
    const saved = Number(window.localStorage.getItem("beyondActivePage") || "1");
    if (Number.isInteger(saved) && saved >= 1) {
      cuePageRef.current = saved;
      setCuePage(saved);
    }
  }, []);

  useEffect(() => {
    // Keep the already decoded grid visible until the new page arrives, but
    // never claim an old page bitmap belongs to the new page.
    setNativeCue((current) => cueCache.current.get(shownPage) ?? current);
    setPreviewSlot(null);
    setPreviewFrame(null);
    const onNativePage = (event: Event) => {
      const result = (event as CustomEvent<NativeCuePage>).detail;
      cueCache.current.set(result.page, result);
      if (result.page !== shownPage) return;
      setNativeCue((current) => {
        if (current?.page !== result.page) return result;
        const sameImages = current.thumbnails.length === result.thumbnails.length
          && current.thumbnails.every((entry, i) =>
            entry.slot === result.thumbnails[i]?.slot
            && entry.pngBase64 === result.thumbnails[i]?.pngBase64);
        const sameNames = current.cues.length === result.cues.length
          && current.cues.every((cue, i) => cue.slot === result.cues[i]?.slot
            && cue.name === result.cues[i]?.name && cue.empty === result.cues[i]?.empty);
        return sameImages && sameNames ? current : result;
      });
      // Native cue metadata runs on the same BEYOND page reader as thumbnail
      // updates. Never queue unattended adjacent-page fetches in front of a
      // performer-triggered Page Up/Down.
      // Missing auxiliary cueplayers data must not masquerade as "nothing
      // playing" and flash the active Cue/preview black during page refresh.
      // The native cueplayers push stream owns live player state.
      if (result.activePlayers) {
        activePlayers.current = result.activePlayers;
        const players = result.activePlayers;
        setPlayingCues((current) =>
          current.length === players.length
            && current.every((item, i) =>
              item.page === players[i]?.page && item.slot === players[i]?.slot)
            ? current : players);
      }
    };
    const onPlayers = (event: Event) => {
      const next = (event as CustomEvent<{ page: number; slot: number }[]>).detail;
      activePlayers.current = next;
      setPlayingCues((current) =>
        current.length === next.length
          && current.every((item, i) =>
            item.page === next[i]?.page && item.slot === next[i]?.slot)
          ? current : next);
    };
    const tick = () => { if (layer === 1 || layer === 4) queryNativeCuePage(shownPage); };
    window.addEventListener("beyond-native-cue-page", onNativePage);
    window.addEventListener("beyond-native-cue-players", onPlayers);
    window.addEventListener("beyond-transport-state", tick);
    window.addEventListener("beyond-telemetry-ready", tick);
    // Cache hits switch immediately. Don't request 64 thumbnails again before
    // the newly opened native animation stream has even drawn its first frame.
    if (!cueCache.current.has(shownPage)) tick();
    const timer = window.setInterval(tick, 12000);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("beyond-native-cue-page", onNativePage);
      window.removeEventListener("beyond-native-cue-players", onPlayers);
      window.removeEventListener("beyond-transport-state", tick);
      window.removeEventListener("beyond-telemetry-ready", tick);
    };
  }, [shownPage, layer]);

  // Performer Layer 4's left 8x8 Grid2 is the independent, fixed first
  // workspace page, even while its right Grid1 shows the selected secondary page.
  useEffect(() => {
    if (layer !== 4 || shownPage === 1) return;
    const onPage = (event: Event) => {
      const result = (event as CustomEvent<NativeCuePage>).detail;
      if (result.page === 1) setFixedKeys(result);
    };
    const read = () => {
      if (nativeCue?.page === shownPage && !fixedKeys) queryNativeCuePage(1);
    };
    window.addEventListener("beyond-native-cue-page", onPage);
    read();
    const timer = window.setInterval(read, 6500);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("beyond-native-cue-page", onPage);
    };
  }, [layer, shownPage, nativeCue?.page, fixedKeys]);

  // Inspector reuses the Rust 256px cuethumb(time) renderer. It never triggers playback.
  useEffect(() => {
    if (previewSlot === null) return;
    const receive = (event: Event) => {
      const frame = (event as CustomEvent<{
        page: number; slot: number; timeMs?: number; pngBase64: string
      }>).detail;
      if (frame.page === shownPage && frame.slot === previewSlot && frame.timeMs === previewTimeMs) {
        setPreviewFrame({ slot: frame.slot, timeMs: previewTimeMs,
          src: "data:image/png;base64," + frame.pngBase64 });
      }
    };
    window.addEventListener("beyond-native-cue-frame", receive);
    // A previous playing-cue thumbnail may still be in flight when inspector opens.
    const timer = window.setInterval(() => {
      if (queryNativeCueFrame(shownPage, previewSlot, previewTimeMs)) {
        window.clearInterval(timer);
      }
    }, 220);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("beyond-native-cue-frame", receive);
    };
  }, [shownPage, previewSlot, previewTimeMs]);

  const keyPage = layer === 4 ? shownPage === 1 ? nativeCue : fixedKeys : null;
  const keyImages = new Map((keyPage?.thumbnails ?? []).map(
    (item) => [item.slot, "data:image/png;base64," + item.pngBase64],
  ));
  const keyNames = new Map((keyPage?.cues ?? []).map((item) => [item.slot, item]));

  useEffect(() => () => {
    for (const pressed of nativeCuePointers.current.values()) {
      if (pressed.flash) sendNativeCommand("playCue", {
        page: pressed.page, slot: pressed.slot, action: "flashOff",
      });
    }
    nativeCuePointers.current.clear();
  }, [shownPage, layer]);

  const onEvent = useCallback<EventSink>((type, id, value, pointerId) => {
    // One lightweight signal for native animation priority. This does not
    // re-render any React component or delay the actual control message.
    window.dispatchEvent(new Event("beyond-live-input"));
    if (type === "controlDown") activePointers.current.set(pointerId, id);
    if (type === "controlUp" || type === "controlCancel") {
      activePointers.current.delete(pointerId);
      const pressedCue = nativeCuePointers.current.get(pointerId);
      if (pressedCue) {
        nativeCuePointers.current.delete(pointerId);
        // Release exactly the Cue/page originally pressed, even if BEYOND
        // switched Grid pages/modes during a held Flash touch.
        if (pressedCue.flash) {
          sendNativeCommand("playCue", {
            page: pressedCue.page, slot: pressedCue.slot, action: "flashOff",
          });
        }
        setActiveCount(activePointers.current.size);
        return;
      }
    }
    if (type !== "controlChange") setActiveCount(activePointers.current.size);
    // Tool buttons switch BEYOND immediately, whereas its native getter is
    // polled every 1.5s. The next Cue press must already use the new click
    // action (especially Flash), then the getter reconciles actual state.
    if (type === "controlDown" && layer === 1) {
      if (id === "TOOL-1") setGridMode(3);
      if (id === "TOOL-2") setGridMode(4);
      if (id === "TOOL-3") setGridMode(1);
    }
    const fxButton = /^G2-([0-9]+)$/.exec(id);
    if (fxButton && layer === 1) {
      // A slow Object Tree name read must never disable a physical QuickFX key.
      const index = Number(fxButton[1]) - 1;
      const line = Math.floor(index / 16);
      const cell = index % 16;
      if (type === "controlDown") {
        sendNativeObject("Master.Fx" + (line + 1),
          fxSelected[line] === cell ? -1 : cell);
      }
      return;
    }
    if (fxButton && layer === 4 && keyPage?.page === 1) {
      const slot = Number(fxButton[1]);
      if (keyPage.cues.find((item) => item.slot === slot)?.empty !== false) return;
      if (type === "controlDown") {
        const action = secondaryGridMode === 4 ? "restart"
          : secondaryGridMode === 1 || secondaryGridMode === 2 ? "flashOn" : "toggle";
        if (sendNativeCommand("playCue", { page: 1, slot, action })) {
          nativeCuePointers.current.set(pointerId, {
            page: 1, slot, flash: action === "flashOn",
          });
          return;
        }
      }
      return;
    }
    const cueButton = /^G1-(\d+)$/.exec(id);
    if (cueButton && (layer === 1 || layer === 4)) {
      const slot = Number(cueButton[1]);
      // The native Cue is addressable by page/slot even if metadata is still
      // loading. Never let a slow thumbnail query disable the performer key.
      if (nativeCue?.page === shownPage
          && nativeCue.cues.find((item) => item.slot === slot)?.empty === true) return;
      if (type === "controlDown") {
        const action = shownMode === 4 ? "restart"
          : shownMode === 1 || shownMode === 2 ? "flashOn" : "toggle";
        if (sendNativeCommand("playCue", { page: shownPage, slot, action })) {
          nativeCuePointers.current.set(pointerId, {
            page: shownPage, slot, flash: action === "flashOn",
          });
          return;
        }
      }
      return;
    }
    if (id === "TOOL-4" || id === "TOOL-8") {
      if (type === "controlDown") {
        const direction = id === "TOOL-8" ? "next" : "prev";
        if (layer === 1) {
          const previous = cuePageRef.current;
          const total = nativeCue?.pageCount || 0;
          const target = total > 0
            ? ((previous - 1 + (direction === "next" ? 1 : -1) + total) % total) + 1
            : Math.max(1, previous + (direction === "next" ? 1 : -1));
          if (sendNativeCommand("navigatePage", direction, (accepted) => {
            if (!accepted && pageTransition.current?.target === target) {
              pageTransition.current = null;
              cuePageRef.current = previous;
              setCuePage(previous);
            }
          })) {
            pageTransition.current = { target, started: performance.now() };
            cuePageRef.current = target;
            setCuePage(target);
            nativePagePointers.current.add(pointerId);
            return;
          }
        } else if (layer === 4) {
          // The second workspace uses BEYOND Grid2.PageIndex, not Grid1.
          // Update its UI on press, not at the next 1500ms telemetry tick.
          const previous = secondaryPageRef.current;
          const total = nativeCue?.pageCount || 0;
          const target = total > 0
            ? ((previous - 1 + (direction === "next" ? 1 : -1) + total) % total) + 1
            : Math.max(1, previous + (direction === "next" ? 1 : -1));
          if (sendNativeCommand("setSecondaryPage", target, (accepted) => {
            if (!accepted && secondaryPageTransition.current?.target === target) {
              secondaryPageTransition.current = null;
              secondaryPageRef.current = previous;
              setSecondaryPage(previous);
            }
          })) {
            secondaryPageTransition.current = { target, started: performance.now() };
            secondaryPageRef.current = target;
            setSecondaryPage(target);
            nativePagePointers.current.add(pointerId);
            return;
          }
        }
      }
      if (nativePagePointers.current.delete(pointerId)) return;
    }
    sendControlEvent(type, id, value, layer);
  }, [layer, cuePage, shownPage, shownMode, nativeCue, keyPage, fxNames, fxSelected, secondaryGridMode]);

  const cueImages = new Map((nativeCue?.thumbnails ?? []).map(
    (item) => [item.slot, "data:image/png;base64," + item.pngBase64],
  ));
  const cueNames = new Map((nativeCue?.cues ?? []).map((item) => [item.slot, item]));
  const playingSlots = new Set(playingCues.filter((item) => item.page === shownPage).map((item) => item.slot));
  const previewSlots = nativeCue?.cues.filter((cue) => !cue.empty).map((cue) => cue.slot) ?? [];
  const selectedPreviewCue = nativeCue?.cues.find((cue) => cue.slot === previewSlot);
  // This is a BEYOND-rendered Cue preview, not a simulated composite projector feed.
  const activePageCues = playingCues.filter((item) => item.page === shownPage);
  // No active native TlxPlayer means black/empty output. Never substitute
  // the first Cue of a page merely because that slot contains artwork.
  const topPreviewSlot = activePageCues[0]?.slot;
  const topPreviewCue = nativeCue?.cues.find((cue) => cue.slot === topPreviewSlot);
  const topPreviewSrc = topPreviewSlot !== undefined && nativeCue?.page === shownPage
    ? cueImages.get(topPreviewSlot) : undefined;

  // One page-wide MoboLaser batch drives EVERY populated thumbnail.
  // Animation uses a separate Bridge WS, so Flash button traffic never waits.
  // Header preview and the physical Cue pads use the same native 64px
  // render to preserve identical stroke thickness and brightness.
  // The enlarged Cue inspector still retrieves 256px separately.
  const headerPreviewRef = useRef<number | null>(null);
  headerPreviewRef.current = topPreviewSlot ?? null;
  const shownSlots = nativeCue?.page === shownPage
    ? nativeCue.cues.filter((cue) => !cue.empty && cue.slot <= 48)
        .map((cue) => cue.slot).join(",")
    : "";
  useEffect(() => {
    if ((layer !== 1 && layer !== 4) || !shownSlots) return;
    return startNativeCueAnimation(shownPage, shownSlots.split(",").map(Number),
      () => headerPreviewRef.current);
  }, [layer, shownPage, shownSlots]);

  // Layer 4 exposes a second simultaneous 8x8 workspace (fixed first page).
  const fixedSlots = layer === 4 && shownPage !== 1 && keyPage?.page === 1
    ? keyPage.cues.filter((cue) => !cue.empty && cue.slot <= 64)
        .map((cue) => cue.slot).join(",")
    : "";
  useEffect(() => {
    if (!fixedSlots) return;
    return startNativeCueAnimation(1, fixedSlots.split(",").map(Number),
      () => null);
  }, [fixedSlots]);

  const openPreview = () => {
    const first = playingCues.find((item) => item.page === shownPage)?.slot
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
      <section className="top-row">
        <div className="console-brand" aria-label="BEYOND Performer Console">
          <div className="console-brand-mark">
            <strong>BEYOND</strong>
            <a className="studio-compact-key" href="./studio.html?layout=touch"
              title="切換至 Studio 編輯模式">STUDIO</a>
          </div>
          <button type="button" className="live-cue-monitor"
            title="點一下放大檢視 BEYOND Cue 原生影格"
            disabled={(layer !== 1 && layer !== 4) || !topPreviewSrc || !activePageCues.length}
            onClick={openPreview}>
            {topPreviewSrc
              ? <NativeCueArtwork
                  page={shownPage} slot={topPreviewSlot!} src={topPreviewSrc}
                  name={topPreviewCue?.name ?? "Cue 預覽"}/>
              : <span className="live-cue-monitor-empty">CUE PREVIEW</span>}
            <span className="live-cue-monitor-caption">
              {activePageCues.length
                ? "播放中 · " + (topPreviewCue?.name || "Cue " + topPreviewSlot)
                : "沒有播放中的 Cue"}
            </span>
          </button>
        </div>
        <div className="aux-encoders">
          <div className="caption" title={AUX_ENCODER_LEGEND[layer]}>AUX ENCODERS</div>
          {[1,2,3,4].map((n) => (
            <EndlessEncoder key={String(layer) + "-" + n} id={"AUX-E" + n}
              label={layer === 1 ? ["Size X", "Size Y", "Position X", "Position Y"][n-1]
                : layer === 3 ? "Channel " + (n + 4) : "AUX " + n}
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
                cue={keyPage ? {
                  page: keyPage.page,
                  slot: i + 1,
                  name: keyNames.get(i + 1)?.name ?? "",
                  src: keyImages.get(i + 1),
                } : undefined}
                cuePlaying={layer === 4 && playingCues.some((player) =>
                  player.page === 1 && player.slot === i + 1)}
                nativeFxName={layer === 1 ? fxNames[i] ?? null : undefined}
                nativeFxActive={layer === 1 ? fxSelected[Math.floor(i / 16)] === i % 16 : undefined}
                onEvent={onEvent}/>
            ))}
          </div>
        </div>

        <div className="console-right-grid">
        <div className="grid-block right-cue-block">
          <div className="caption">
            Grid 1: <b style={{ fontSize: "1.12em" }}>{GRID1_LEGEND[layer]}</b>
            {(layer === 1 || layer === 4) && <span className="native-cue-page-label">
              P{shownPage} {nativeCue?.pages[shownPage - 1] ?? ""} · BEYOND
            </span>}
          </div>
          <div className="grid grid1">
            {Array.from({ length: 48 }, (_, i) => (
              <Pad key={i} id={"G1-" + (i+1)} onEvent={onEvent}
                cue={nativeCue && (layer === 1 || layer === 4) ? {
                  page: nativeCue.page,
                  slot: i + 1,
                  name: cueNames.get(i + 1)?.name ?? "",
                  src: cueImages.get(i + 1),
                } : undefined}
                cuePlaying={(layer === 1 || layer === 4) && playingSlots.has(i + 1)}
              />
            ))}
          </div>
        </div>
          <div className="console-layer-bpm">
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
          </div>
        </div>
      </section>

      <section className="console-control-band">
        <div className="console-left-controls">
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

        <div className="cc-buttons">
          {["CC1","CC2","CC3","CC4"].map((label, i) => (
            <div className="named-key cc" key={label}>
              <Pad id={`CC-${i+1}`} onEvent={onEvent}/>
              <span>{label}</span>
            </div>
          ))}
        </div>

        </div>
        <div className="console-right-controls">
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
                active={i === 0 ? shownMode === 3
                  : i === 1 ? shownMode === 4
                  : i === 2 ? shownMode === 1 || shownMode === 2
                  : i === 4 ? nativeCue?.cueMode === "single"
                  : i === 5 ? nativeCue?.cueMode === "multi" : false}
                onEvent={onEvent}/>
            </div>
          ))}
        </div>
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

      {previewSlot !== null && (layer === 1 || layer === 4) && <div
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
                P{shownPage} · Cue {previewSlot}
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
