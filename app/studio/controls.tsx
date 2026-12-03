"use client";
// Touch-first controls, carried over from the Performer Console:
// per-pointer capture, multi-touch safe, relative drag (soft takeover):
// a touch never jumps the value; dragging starts from the backend's current value
// and the display follows backend feedback whenever nobody is touching.
import React, { useRef, useState, type PointerEvent, type ReactNode } from "react";
import type { Capability } from "./model";

const clamp = (n: number, a: number, b: number) => Math.max(a, Math.min(b, n));

type Drag = { start: number; startValue: number };

function useRelativeDrag(value: number, min: number, max: number, onChange: (v: number) => void, axis: "x" | "y", px: number) {
  const drags = useRef(new Map<number, Drag>());
  const [local, setLocal] = useState<number | null>(null);
  const down = (e: PointerEvent<HTMLElement>) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drags.current.set(e.pointerId, { start: axis === "y" ? e.clientY : e.clientX, startValue: value });
    setLocal(value);
  };
  const move = (e: PointerEvent<HTMLElement>) => {
    const d = drags.current.get(e.pointerId);
    if (!d) return;
    const delta = axis === "y" ? d.start - e.clientY : e.clientX - d.start;
    const fine = e.shiftKey ? 0.2 : 1;
    const v = clamp(d.startValue + (delta / px) * (max - min) * fine, min, max);
    setLocal(v);
    onChange(v);
  };
  const up = (e: PointerEvent<HTMLElement>) => {
    drags.current.delete(e.pointerId);
    if (drags.current.size === 0) setLocal(null);
  };
  return { shown: local ?? value, touching: local !== null, handlers: { onPointerDown: down, onPointerMove: move, onPointerUp: up, onPointerCancel: up, onContextMenu: (e: React.MouseEvent) => e.preventDefault() } };
}

export function CapBadge({ cap }: { cap?: Capability }) {
  if (!cap || cap === "supported") return null;
  const t = { readOnly: "READ ONLY", writeOnly: "NO FEEDBACK", unsupported: "NOT CONNECTED" }[cap];
  return <span className={`cap cap-${cap}`} title="Backend capability">{t}</span>;
}

export function Fader({ label, value, min = 0, max = 1, onChange, color, fmt, hue, reset, baseHue = 210 }: {
  label: string; value: number; min?: number; max?: number; onChange: (v: number) => void; color?: string; fmt?: (v: number) => string; hue?: boolean; reset?: number; baseHue?: number;
}) {
  const { shown, touching, handlers } = useRelativeDrag(value, min, max, onChange, "y", 220);
  const pct = ((shown - min) / (max - min)) * 100;
  // A-console fill: a base colour that washes toward white the higher it is pushed.
  const k = pct / 100;
  const fillColor = color ?? `hsl(${baseHue}, ${Math.round(72 - k * 58)}%, ${Math.round(48 + k * 48)}%)`;
  // Hue fader: the whole track is the colour spectrum and the cap is the colour it sits on.
  const hueDeg = (shown - min) / (max - min) * 360;
  const capColor = hue ? `hsl(${hueDeg},100%,50%)` : undefined;
  // Double-tap (touch) or double-click (mouse) springs back to the default position.
  const toDefault = () => onChange(reset ?? min);
  const lastTap = useRef(0);
  const onTapCheck = (e: React.PointerEvent) => {
    if (e.pointerType === "mouse") return;
    const now = performance.now();
    if (now - lastTap.current < 320) { lastTap.current = 0; toDefault(); } else lastTap.current = now;
  };
  return (
    <div className={`sfader ${touching ? "touching" : ""} ${hue ? "hue" : ""}`}>
      {hue
        ? <div className="sfader-swatch" style={{ background: capColor }} />
        : <div className="sfader-val">{fmt ? fmt(shown) : Math.round(pct) + "%"}</div>}
      <div className="sfader-track" {...handlers}
        onPointerDown={(e) => { onTapCheck(e); handlers.onPointerDown(e); }}
        onDoubleClick={toDefault}>
        {!hue && <div className="sfader-fill" style={{ height: `${pct}%`, background: fillColor }} />}
        <div className="sfader-cap" style={hue
          ? { bottom: `calc(${pct}% - ${pct * 0.26}px)`, color: capColor }
          : { bottom: `calc(${pct}% - ${pct * 0.26}px)`, background: color }} />
      </div>
      <div className="sfader-label">{label}</div>
    </div>
  );
}

export function Encoder({ label, value, min = 0, max = 1, onChange, fmt, cap, reset, modified }: {
  label: string; value: number; min?: number; max?: number; onChange: (v: number) => void;
  fmt?: (v: number) => string; cap?: Capability; reset?: number; modified?: boolean;
}) {
  const { shown, touching, handlers } = useRelativeDrag(value, min, max, onChange, "x", 260);
  const pct = (shown - min) / (max - min);
  const ro = cap === "readOnly";
  const step = (dir: number) => onChange(clamp(value + dir * (max - min) / 100, min, max));
  return (
    <div className={`encoder ${touching ? "touching" : ""} ${ro ? "ro" : ""} ${modified ? "modified" : ""}`}>
      <button className="enc-step" onClick={() => step(-1)} disabled={ro}>‹</button>
      <div className="enc-body" {...(ro ? {} : handlers)}
        onWheel={(e) => !ro && step(e.deltaY < 0 ? 1 : -1)}
        onDoubleClick={() => !ro && reset !== undefined && onChange(reset)}>
        <div className="enc-head"><span>{label}</span><CapBadge cap={cap} /></div>
        <div className="enc-val">{fmt ? fmt(shown) : shown.toFixed(2)}</div>
        <div className="enc-bar">
          <i style={min < 0
            ? { left: `${Math.min(pct, 0.5) * 100}%`, width: `${Math.abs(pct - 0.5) * 100}%` }
            : { left: 0, width: `${pct * 100}%` }} />
        </div>
      </div>
      <button className="enc-step" onClick={() => step(1)} disabled={ro}>›</button>
    </div>
  );
}

export function XYPad({ x, y, onChange, label }: { x: number; y: number; onChange: (x: number, y: number) => void; label?: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const at = (e: PointerEvent<HTMLDivElement>) => {
    const r = ref.current!.getBoundingClientRect();
    onChange(clamp(((e.clientX - r.left) / r.width) * 2 - 1, -1, 1), clamp(1 - ((e.clientY - r.top) / r.height) * 2, -1, 1));
  };
  return (
    <div className="xypad" ref={ref}
      onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); at(e); }}
      onPointerMove={(e) => e.currentTarget.hasPointerCapture(e.pointerId) && at(e)}>
      <i style={{ left: `${(x + 1) * 50}%`, top: `${(1 - y) * 50}%` }} />
      {label && <span>{label}</span>}
    </div>
  );
}

export function Btn({ children, on, onClick, kind, wide, title, disabled, onDown, onUp }: {
  children: ReactNode; on?: boolean; onClick?: () => void; kind?: "danger" | "warn" | "go" | "store" | "ghost";
  wide?: boolean; title?: string; disabled?: boolean; onDown?: () => void; onUp?: () => void;
}) {
  return (
    <button type="button" title={title} disabled={disabled}
      className={`btn ${on ? "on" : ""} ${kind ?? ""} ${wide ? "wide" : ""}`}
      onClick={onClick}
      onPointerDown={onDown ? (e) => { e.currentTarget.setPointerCapture(e.pointerId); onDown(); } : undefined}
      onPointerUp={onUp} onPointerCancel={onUp}
      onContextMenu={(e) => e.preventDefault()}>
      {children}
    </button>
  );
}

export function Tabs<T extends string>({ items, value, onChange, big }: {
  items: readonly (T | [T, string])[]; value: T; onChange: (v: T) => void; big?: boolean;
}) {
  return (
    <div className={`tabs ${big ? "big" : ""}`}>
      {items.map((it) => {
        const [k, l] = Array.isArray(it) ? it : [it, it];
        return <button key={k} className={k === value ? "on" : ""} onClick={() => onChange(k)}>{l}</button>;
      })}
    </div>
  );
}

// Long-press helper for touch (replaces right-click).
export function useLongPress(onLong: () => void, ms = 500) {
  const t = useRef<ReturnType<typeof setTimeout> | null>(null);
  const fired = useRef(false);
  return {
    start: () => { fired.current = false; t.current = setTimeout(() => { fired.current = true; onLong(); }, ms); },
    cancel: () => { if (t.current) clearTimeout(t.current); },
    fired: () => fired.current,
  };
}

// Red toast for the last failed engine command; hides after 8 s or on tap.
export function ErrorToast({ error }: { error?: { text: string; at: number } }) {
  const [hidden, setHidden] = useState<number>(0);
  const [, tick] = useState(0);
  React.useEffect(() => {
    if (!error) return;
    const t = setTimeout(() => tick((n) => n + 1), 8200);
    return () => clearTimeout(t);
  }, [error]);
  if (!error || hidden === error.at || Date.now() - error.at > 8000) return null;
  return <div className="error-toast" onPointerDown={() => setHidden(error.at)}>⚠ {error.text}</div>;
}
