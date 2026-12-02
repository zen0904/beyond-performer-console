"use client";
import React, { useEffect, useRef, useState, type PointerEvent } from "react";
import type { Backend, Command, Feature } from "./backend";
import {
  cueKey, gridMesh, hasLiveOffset, attrFamily, NATIVE_UGC_FIELDS,
  type Cue, type FxCategory, type Laser, type FxNode, type UserLook, type Master, type PoolKind, type ShapeKind, type ShapeObj,
  type NativeCueVectorFrame, type NativeUgcField, type StudioState, type Vec2, type ZoneGeometry,
} from "./model";
import { Btn, CapBadge, Encoder, Fader, Tabs, XYPad } from "./controls";

type P = { s: StudioState; send: (c: Command) => void; be: Backend };
const pct = (v: number) => `${Math.round(v * 100)}%`;
const deg = (v: number) => `${Math.round(v)}°`;
const cap1 = (t: string) => (t === "fx" ? "FX" : t.charAt(0).toUpperCase() + t.slice(1));
const cap = (be: Backend, f: Feature) => be.capabilities[f];

/* ───────────── Selection ───────────── */
export function SelectionBar({ s, send, vertical }: P & { vertical?: boolean }) {
  const sel = s.selection;
  const all = s.lasers.map((l) => l.id);
  const [naming, setNaming] = useState(false);
  return (
    <div className={`selbar ${vertical ? "vertical" : ""}`}>
      <div className="sel-lasers">
        {s.lasers.map((l) => (
          <button key={l.id} className={`laser-btn ${sel.includes(l.id) ? "on" : ""} ${hasLiveOffset(l) ? "moved" : ""} ${s.touched[l.id]?.length ? "prog" : ""}`} title={hasLiveOffset(l) ? "Live offset active" : undefined}
            onClick={() => send({ t: "selectLasers", ids: sel.includes(l.id) ? sel.filter((x) => x !== l.id) : [...sel, l.id] })}>
            <b>{l.id}</b><small>{l.name}</small>
            <i style={{ background: `rgb(${l.color.r * 255},${l.color.g * 255},${l.color.b * 255})` }} />
          </button>
        ))}
      </div>
      <div className="sel-groups">
        {s.groups.map((g) => (
          <button key={g.id} className={`group-btn ${g.members.length && g.members.every((m) => sel.includes(m)) && g.members.length === sel.length ? "on" : ""} ${g.builtin ? "" : "custom"}`}
            onClick={() => send({ t: "selectLasers", ids: g.members })}>{g.name}</button>
        ))}
        <button className="group-btn store" disabled={!sel.length} onClick={() => setNaming(true)}>+ Save Group</button>
      </div>
      <div className="sel-ops">
        <Btn onClick={() => send({ t: "selectLasers", ids: all })}>All</Btn>
        <Btn onClick={() => send({ t: "selectLasers", ids: all.filter((i) => !sel.includes(i)) })}>Invert</Btn>
        <Btn kind="warn" onClick={() => send({ t: "selectLasers", ids: [] })}>Clear</Btn>
      </div>
      <Btn kind="store" disabled={!s.lasers.some(hasLiveOffset)}
        onClick={() => send({ t: "resetLive", ids: sel.length ? sel : all })}>
        Reset live {sel.length ? `(${sel.length})` : "(all)"}{s.lasers.some(hasLiveOffset) ? ` · ${s.lasers.filter(hasLiveOffset).length} moved` : ""}
      </Btn>
      {naming && <NameDialog title="Save group" initial={`Group ${s.groups.length - 4}`} onDone={(n) => { setNaming(false); if (n) send({ t: "saveGroup", name: n, members: sel }); }} />}
    </div>
  );
}

export function NameDialog({ title, initial, onDone }: { title: string; initial: string; onDone: (v: string | null) => void }) {
  const [v, setV] = useState(initial);
  return (
    <div className="modal-bg" onPointerDown={(e) => e.target === e.currentTarget && onDone(null)}>
      <div className="modal">
        <h3>{title}</h3>
        <input autoFocus value={v} onChange={(e) => setV(e.target.value)} onKeyDown={(e) => e.key === "Enter" && onDone(v)} />
        <div className="row"><Btn onClick={() => onDone(null)}>Cancel</Btn><Btn kind="go" onClick={() => onDone(v)}>OK</Btn></div>
      </div>
    </div>
  );
}

/* ───────────── Phase fan: stagger a value across the selected lasers ───────────── */
type FanShape = "ramp" | "center" | "alt" | "zero";
function PhaseFan({ s, send }: { s: StudioState; send: (c: Command) => void }) {
  const [attr, setAttr] = useState<"phase" | "offset">("phase");
  const [span, setSpan] = useState(1); // fraction of the full range spread over the group
  const [shape, setShape] = useState<FanShape>("ramp");
  const [rev, setRev] = useState(false);
  const [order, setOrder] = useState<"stage" | "select">("stage");
  const sel = s.lasers.filter((l) => s.selection.includes(l.id));
  const list = order === "stage" ? [...sel].sort((a, b) => a.stage.x - b.stage.x) : s.selection.map((id) => sel.find((l) => l.id === id)!).filter(Boolean);
  const ordered = rev ? [...list].reverse() : list;
  const max = attr === "phase" ? 360 : 1;
  const value = (i: number, n: number) => {
    if (n < 2 || shape === "zero") return 0;
    const t = i / (n - 1);
    const f = shape === "ramp" ? t : shape === "center" ? Math.abs(t - 0.5) * 2 : i % 2;
    return f * span * max * (shape === "alt" ? 0.5 : 1);
  };
  const apply = () => ordered.forEach((l, i) => send({ t: "setAttr", ids: [l.id], attr, value: value(i, ordered.length) }));
  return (
    <div className="phasefan">
      <div className="seg">
        <Btn on={attr === "phase"} onClick={() => setAttr("phase")}>Phase</Btn>
        <Btn on={attr === "offset"} onClick={() => setAttr("offset")}>Offset</Btn>
      </div>
      <div className="seg">
        {([["ramp", "Fan →"], ["center", "From centre"], ["alt", "Alternate"], ["zero", "Zero"]] as [FanShape, string][]).map(([k, l]) =>
          <Btn key={k} on={shape === k} onClick={() => setShape(k)}>{l}</Btn>)}
      </div>
      <div className="seg">
        <Btn on={order === "stage"} onClick={() => setOrder("stage")}>Left → right</Btn>
        <Btn on={order === "select"} onClick={() => setOrder("select")}>Select order</Btn>
        <Btn on={rev} onClick={() => setRev(!rev)}>Reverse</Btn>
      </div>
      <Encoder label={`Fan ${attr === "phase" ? "span" : "amount"}`} value={span} min={0} max={1} fmt={(v) => attr === "phase" ? deg(v * 360) : pct(v)} onChange={setSpan} reset={1} />
      <Btn kind="store" disabled={ordered.length < 2 && shape !== "zero"} onClick={apply}>
        Apply to {ordered.length} laser{ordered.length === 1 ? "" : "s"}
      </Btn>
      <span className="muted">{ordered.length ? ordered.map((l, i) => `${l.id}:${attr === "phase" ? Math.round(value(i, ordered.length)) + "°" : Math.round(value(i, ordered.length) * 100) + "%"}`).join("  ") : "Select lasers first"}</span>
    </div>
  );
}

/* ───────────── Attribute encoder bar ───────────── */
const ATTR_PAGES = ["Position", "Geometry", "Shape", "Color", "FX", "Animation", "Output"] as const;
type AttrPage = (typeof ATTR_PAGES)[number];

export function AttributeBar({ s, send, be }: P) {
  const [page, setPage] = useState<AttrPage>("Position");
  const [bank, setBank] = useState(0);
  const sel = s.lasers.filter((l) => s.selection.includes(l.id));
  const first = sel[0];
  const set = (attr: string, v: number) => sel.length && send({ t: "setAttr", ids: s.selection, attr, value: v });
  const fx = (k: string) => first?.fx[k] ?? 0;
  type E = [string, string, number, number, number, ((v: number) => string)?, Feature?];
  const defs: Record<AttrPage, E[]> = {
    Position: [["X", "x", first?.pos.x ?? 0, -1, 1], ["Y", "y", first?.pos.y ?? 0, -1, 1], ["Size X", "sizeX", first?.size.x ?? 0, 0, 1, pct], ["Size Y", "sizeY", first?.size.y ?? 0, 0, 1, pct], ["Rotation", "rotation", first?.rotation ?? 0, -180, 180, deg], ["Zoom", "zoom", first?.zoom ?? 0, 0, 1, pct]],
    Geometry: [["Size X", "sizeX", first?.size.x ?? 0, 0, 1, pct], ["Size Y", "sizeY", first?.size.y ?? 0, 0, 1, pct], ["Rotation", "rotation", first?.rotation ?? 0, -180, 180, deg], ["Zoom", "zoom", first?.zoom ?? 0, 0, 1, pct]],
    Shape: [["Clone", "clone", fx("clone"), 1, 16, (v) => `×${Math.round(v)}`], ["Repeat", "repeat", fx("repeat"), 1, 16, (v) => `${Math.round(v)}`], ["Wave", "wave", fx("wave"), 0, 1, pct], ["Rotation", "rotation", first?.rotation ?? 0, -180, 180, deg]],
    Color: [["Red", "r", first?.color.r ?? 0, 0, 1, pct], ["Green", "g", first?.color.g ?? 0, 0, 1, pct], ["Blue", "b", first?.color.b ?? 0, 0, 1, pct], ["Alpha", "a", first?.color.a ?? 0, 0, 1, pct], ["Hue", "hue", fx("hue"), 0, 360, deg], ["Saturation", "sat", fx("sat"), 0, 1, pct], ["Brightness", "bri", fx("bri") || 1, 0, 1, pct]],
    FX: [["Speed", "speed", fx("speed"), 0, 1, pct], ["Amount", "amount", fx("amount"), 0, 1, pct], ["Phase", "phase", fx("phase"), 0, 360, deg], ["Offset", "offset", fx("offset"), 0, 1, pct], ["Direction", "direction", fx("direction"), -1, 1, (v) => (v >= 0 ? "→ FWD" : "← REV")], ["Repeat", "repeat", fx("repeat"), 1, 16, (v) => `${Math.round(v)}`], ["Clone", "clone", fx("clone"), 1, 16, (v) => `×${Math.round(v)}`], ["Wave", "wave", fx("wave"), 0, 1, pct], ["Rotation", "rotSpeed", fx("rotSpeed"), -1, 1, pct]],
    Animation: [["Speed", "speed", fx("speed"), 0, 1, pct], ["Phase", "phase", fx("phase"), 0, 360, deg], ["Frame", "frame", fx("frame"), 0, 1, pct], ["Loop", "loop", fx("loop"), 0, 1, (v) => (v > 0.5 ? "ON" : "OFF")]],
    Output: [["Brightness", "bri", fx("bri") || 1, 0, 1, pct], ["Scan rate", "scan", fx("scan") || 30, 5, 60, (v) => `${Math.round(v)}k`, "projector"], ["Blank shift", "blankShift", fx("blankShift"), -10, 10, (v) => v.toFixed(1)]],
  };
  const all = defs[page];
  const per = 6;
  const banks = Math.ceil(all.length / per);
  const shown = all.slice(bank * per, bank * per + per);
  return (
    <div className="attrbar">
      <div className="attr-head">
        <Tabs items={ATTR_PAGES} value={page} onChange={(p) => { setPage(p); setBank(0); }} />
        {banks > 1 && <div className="seg">{Array.from({ length: banks }, (_, i) => <Btn key={i} on={bank === i} onClick={() => setBank(i)}>Bank {i + 1}</Btn>)}</div>}
        <span className="attr-sel">{sel.length ? `${sel.length} laser${sel.length > 1 ? "s" : ""}${sel.length > 1 ? " · relative" : ""} → Zone live control` : "No selection"}</span>
      </div>
      {(page === "FX" || page === "Animation") && sel.length > 1 && <PhaseFan s={s} send={send} />}
      <div className="encoders">
        {shown.map(([label, attr, v, min, max, fmt, f]) => (
          <Encoder key={attr + label} label={label} value={v} min={min} max={max} fmt={fmt} cap={f ? cap(be, f) : undefined}
            modified={s.selection.some((id) => (s.touched[id] ?? []).some((t) => t === attrFamily(attr) || (t === "fx" && first && attr in first.fx)))}
            reset={min < 0 ? 0 : undefined} onChange={(nv) => set(attr, nv)} />
        ))}
      </div>
    </div>
  );
}

/* ───────────── Preset pools ───────────── */
const POOLS: PoolKind[] = ["position", "color", "shape", "fx", "zone", "output"];
type PoolMode = "apply" | "store" | "update" | "delete" | "rename" | "move" | "copy";

export function PresetPool({ s, send, columns = 6, slots = 24, fixedKind }: P & { columns?: number; slots?: number; fixedKind?: PoolKind }) {
  const [chosenKind, setKind] = useState<PoolKind>("position");
  const kind = fixedKind ?? chosenKind;
  const [mode, setMode] = useState<PoolMode>("apply");
  const [pick, setPick] = useState<number | null>(null);
  const [multi, setMulti] = useState<number[]>([]);
  const [rename, setRename] = useState<number | null>(null);
  const items = s.presets.filter((p) => p.kind === kind);
  const tap = (id: number) => {
    const p = items.find((x) => x.id === id);
    if (mode === "apply") {
      if (!p) return;
      if (multi.length) { setMulti(multi.includes(id) ? multi.filter((x) => x !== id) : [...multi, id]); return; }
      send({ t: "applyPreset", kind, id, ids: s.selection });
    } else if (mode === "store" || mode === "update") {
      if (!s.selection.length) return;
      send({ t: "storePreset", kind, id, ids: s.selection, name: p?.name });
      setMode("apply");
    } else if (mode === "delete") { if (p) send({ t: "presetOp", kind, op: "delete", id }); setMode("apply"); }
    else if (mode === "rename") { if (p) setRename(id); setMode("apply"); }
    else if (mode === "move" || mode === "copy") {
      if (pick === null) { if (p) setPick(id); return; }
      send({ t: "movePreset", kind, from: pick, to: id, copy: mode === "copy" }); setPick(null); setMode("apply");
    }
  };
  return (
    <div className="pool">
      {!fixedKind && <div className="pool-head">
        <Tabs items={POOLS.map((k) => [k, cap1(k)] as [PoolKind, string])} value={kind} onChange={(k) => { setKind(k); setPick(null); }} />
      </div>}
      <div className="pool-modes">
        {(["store", "update", "delete", "rename", "move", "copy"] as PoolMode[]).map((m) => (
          <Btn key={m} on={mode === m} kind={m === "store" || m === "update" ? "store" : m === "delete" ? "danger" : undefined}
            onClick={() => { setMode(mode === m ? "apply" : m); setPick(null); }}>{cap1(m)}</Btn>
        ))}
        <Btn on={multi.length > 0} onClick={() => setMulti(multi.length ? [] : [-1])}>Multi</Btn>
        <Btn onClick={() => send({ t: "presetOp", kind, op: "release", id: 0 })}>Release</Btn>
      </div>
      {mode !== "apply" && <div className="mode-banner">{cap1(mode)} — {pick !== null ? "tap destination" : "tap a preset slot"}</div>}
      {fixedKind === "position" && items.length === 0 &&
        <div className="muted">No Studio Position presets yet. Aim / Fan on the stage, then Store a slot.</div>}
      <div className="pool-grid" style={{ gridTemplateColumns: `repeat(${columns}, 1fr)` }}>
        {Array.from({ length: Math.max(slots, ...items.map((i) => i.id)) }, (_, i) => i + 1).map((id) => {
          const p = items.find((x) => x.id === id);
          const active = s.activePresets[kind] === id;
          const col = kind === "color" && p ? Object.values(p.values)[0]?.color : undefined;
          return (
            <SwipeCell key={id} onTap={() => tap(id)}
              className={`pslot ${p ? "used" : "empty"} ${active ? "active" : ""} ${p?.modified ? "modified" : ""} ${pick === id || multi.includes(id) ? "picked" : ""}`}
              actions={p ? [
                { label: "Apply", kind: "go", run: () => send({ t: "applyPreset", kind, id, ids: s.selection }) },
                { label: "Update", kind: "store", run: () => send({ t: "storePreset", kind, id, ids: s.selection, name: p.name }) },
                { label: "Rename", run: () => setRename(id) },
                { label: "Copy →", run: () => { setMode("copy"); setPick(id); } },
                { label: "Delete", kind: "danger", run: () => send({ t: "presetOp", kind, op: "delete", id }) },
                { label: "Release", run: () => send({ t: "presetOp", kind, op: "release", id: 0 }) },
              ] : [
                { label: "Store here", kind: "store", run: () => send({ t: "storePreset", kind, id, ids: s.selection }) },
              ]}>
              <span className="pnum">{id}</span>
              {col && <i className="pswatch" style={{ background: `rgb(${col.r * 255},${col.g * 255},${col.b * 255})` }} />}
              <span className="pname">{p?.name ?? ""}</span>
            </SwipeCell>
          );
        })}
      </div>
      {rename !== null && <NameDialog title="Rename preset" initial={items.find((x) => x.id === rename)?.name ?? ""}
        onDone={(n) => { if (n) send({ t: "presetOp", kind, op: "rename", id: rename, name: n }); setRename(null); }} />}
    </div>
  );
}

/* ───────────── MA3-style press-and-slide menu ───────────── */
export type SwipeAction = { label: string; kind?: "danger" | "store" | "go"; run: () => void };
// MA3-style 9-cell directional menu. Hold, then slide toward one of 8 directions
// (centre = cancel) and release. On desktop, right-click opens the same grid; click a cell.
// Actions fill clockwise from top: T, TR, R, BR, B, BL, L, TL.
const CELL_POS = ["t", "tr", "r", "br", "b", "bl", "l", "tl"];
export function SwipeCell({ className, style, actions, onTap, hold = 180, children }: {
  className?: string; style?: React.CSSProperties; actions: SwipeAction[]; onTap?: () => void; hold?: number; children: React.ReactNode;
}) {
  const [menu, setMenu] = useState<{ x: number; y: number; click: boolean } | null>(null);
  const [hi, setHi] = useState(-1);
  const start = useRef<{ x: number; y: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const opened = useRef(false);
  const DEAD = 26;
  const sectorAt = (dx: number, dy: number): number => {
    if (Math.hypot(dx, dy) < DEAD) return -1;
    let a = Math.atan2(dx, -dy); if (a < 0) a += Math.PI * 2;
    const sec = Math.round(a / (Math.PI / 4)) % 8;
    return sec < actions.length ? sec : -1;
  };
  const open = (x: number, y: number, click = false) => { opened.current = true; setMenu({ x, y, click }); setHi(-1); };
  const down = (e: React.PointerEvent) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    start.current = { x: e.clientX, y: e.clientY }; opened.current = false;
    timer.current = setTimeout(() => start.current && open(start.current.x, start.current.y), hold);
  };
  const move = (e: React.PointerEvent) => {
    if (!start.current || (menu && menu.click)) return;
    const dx = e.clientX - start.current.x, dy = e.clientY - start.current.y;
    if (!opened.current && Math.hypot(dx, dy) > 16) { if (timer.current) clearTimeout(timer.current); open(start.current.x, start.current.y); }
    if (opened.current) setHi(sectorAt(dx, dy));
  };
  const end = (cancelled = false) => {
    if (timer.current) clearTimeout(timer.current);
    if (menu && menu.click) { start.current = null; return; }
    const wasOpen = opened.current, h = hi;
    start.current = null; opened.current = false; setMenu(null); setHi(-1);
    if (cancelled) return;
    if (wasOpen) { if (h >= 0) actions[h].run(); } else onTap?.();
  };
  const close = () => { setMenu(null); setHi(-1); opened.current = false; };
  return (
    <>
      <button type="button" className={className} style={style}
        onPointerDown={down} onPointerMove={move} onPointerUp={() => end()} onPointerCancel={() => end(true)}
        onContextMenu={(e) => { e.preventDefault(); if (timer.current) clearTimeout(timer.current); open(e.clientX, e.clientY, true); }}>{children}</button>
      {menu && (<>
        {menu.click && <div className="swipe-backdrop" onPointerDown={close} onContextMenu={(e) => { e.preventDefault(); close(); }} />}
        <div className={`swipe9 ${menu.click ? "click" : ""}`} style={{ left: menu.x, top: menu.y }}>
          {actions.map((a, i) => (
            <div key={a.label} className={`sw9 pos-${CELL_POS[i]} ${a.kind ?? ""} ${i === hi ? "on" : ""}`}
              onPointerDown={menu.click ? (e) => { e.stopPropagation(); a.run(); close(); } : undefined}>{a.label}</div>
          ))}
          <div className={`sw9 center ${hi === -1 ? "on" : ""}`}>✕</div>
        </div>
      </>)}
    </>
  );
}

/* ───────────── Cue grid ───────────── */
function Thumb({ kind, color }: { kind: ShapeKind; color: string }) {
  return <svg viewBox="-1.2 -1.2 2.4 2.4" className="thumb"><ShapePath o={{ id: 0, kind, x: 0, y: 0, sx: 0.8, sy: 0.8, rot: 0, color }} /></svg>;
}

type CueMode = "go" | "store" | "update" | "nativeFrame" | "nativeAnimation" | "rename" | "delete" | "move" | "copy" | "edit";
export function CueGrid({ s, send, be, cols = 10, rows = 4 }: P & { cols?: number; rows?: number }) {
  const [mode, setMode] = useState<CueMode>("go");
  const [pick, setPick] = useState<number | null>(null);
  const [rename, setRename] = useState<number | null>(null);
  const [trig, setTrig] = useState<"toggle" | "flash" | "restart">("toggle");
  const [editing, setEditing] = useState<number | null>(null);
  const page = s.workspace.page;
  const pageCues = s.cues.filter((c) => c.page === page);
  const cues = be.name === "Windows / BEYOND native" ? pageCues : pageCues.slice(0, cols * rows);
  const down = (c: Cue) => {
    if (mode === "go") {
      if (trig === "flash") send({ t: "playCue", page, slot: c.slot, how: "flashOn" });
      else send({ t: "playCue", page, slot: c.slot, how: trig === "restart" ? "restart" : "toggle" });
      return;
    }
    if (mode === "nativeFrame" && c.nativeThumbnail && s.shapes.length) {
      send({ t: "updateNativeCueFrame", page, slot: c.slot,
        frame: 1, timeMs: s.fxFramePreview?.timeMs ?? 0 });
    }
    if (mode === "nativeAnimation" && c.nativeThumbnail && s.shapes.length) {
      send({ t: "updateNativeCueAnimation", page, slot: c.slot,
        timeMs: s.fxFramePreview?.timeMs ?? 0, fps: s.timecode.fps });
    }
    if (mode === "store") send({ t: "cueOp", op: "store", page, slot: c.slot });
    if (mode === "update" && c.name) send({ t: "cueOp", op: "update", page, slot: c.slot });
    if (mode === "delete") send({ t: "cueOp", op: "delete", page, slot: c.slot });
    if (mode === "rename" && c.name) setRename(c.slot);
    if (mode === "edit" && c.name) { send({ t: "focusCue", page, slot: c.slot }); setEditing(c.slot); }
    if (mode === "move" || mode === "copy") {
      if (pick === null) { if (c.name) setPick(c.slot); return; }
      send({ t: "cueOp", op: mode, page, slot: pick, to: c.slot }); setPick(null);
    }
    if (mode !== "move" && mode !== "copy") setMode("go");
    else if (pick !== null) setMode("go");
  };
  const up = (c: Cue) => { if (mode === "go" && trig === "flash") send({ t: "playCue", page, slot: c.slot, how: "flashOff" }); };
  return (
    <div className="cuegrid-wrap">
      <div className="cue-head">
        <div className="seg pages">
          {s.workspace.pages.map((n, i) => <Btn key={n} on={page === i + 1} onClick={() => send({ t: "setPage", page: i + 1 })}>{i + 1} · {n}</Btn>)}
        </div>
        <div className="seg">
          <Btn on={trig === "toggle"} onClick={() => setTrig("toggle")}>Toggle</Btn>
          <Btn on={trig === "flash"} onClick={() => setTrig("flash")}>Flash</Btn>
          <Btn on={trig === "restart"} onClick={() => setTrig("restart")}>Restart</Btn>
        </div>
        <div className="seg">
          <Btn on={s.cueMode === "single"} onClick={() => send({ t: "setCueMode", mode: "single" })}>One Cue</Btn>
          <Btn on={s.cueMode === "multi"} onClick={() => send({ t: "setCueMode", mode: "multi" })}>Multi Cue</Btn>
        </div>
        <div className="seg">
          {(["store", "update", "edit", "rename", "move", "copy", "delete",
            ...(be.name === "Windows / BEYOND native" ? [
              "nativeFrame",
              ...(s.nativeCueAnimationWriter ? ["nativeAnimation"] : []),
            ] : [])] as CueMode[]).map((m) => (
            <Btn key={m} on={mode === m}
              disabled={(m === "nativeFrame" || m === "nativeAnimation") && !s.shapes.length}
              kind={m === "store" || m === "nativeFrame" || m === "nativeAnimation" ? "store" : m === "delete" ? "danger" : undefined}
              onClick={() => { setMode(mode === m ? "go" : m); setPick(null); }}>
              {be.name === "Windows / BEYOND native"
                ? m === "nativeFrame" ? "原生 Frame Update"
                  : m === "nativeAnimation" ? "原生動畫 Update"
                  : m === "rename" ? "Native Rename"
                  : ["store", "update", "delete", "move", "copy"].includes(m) ? "Studio " + cap1(m)
                  : cap1(m)
                : cap1(m)}
            </Btn>
          ))}
        </div>
        <Btn kind="danger" onClick={() => send({ t: "stopAll" })}>Stop All</Btn>
      </div>
      {be.name === "Windows / BEYOND native" &&
        ["store", "update", "delete", "move", "copy"].includes(mode) &&
        <div className="mode-banner">Studio Programmer only — this action does not modify the native BEYOND Cue. Native Rename writes the real Cue caption.</div>}
      {mode !== "go" && <div className="mode-banner">{mode === "nativeFrame"
        ? "請點選已存在的原生 Frame Cue，將 Studio 畫面寫入 Frame 1（動態效果為當下時間快照）。"
        : mode === "nativeAnimation"
        ? "點選既有動畫 Cue，將 Studio Point／Line／Color／FX 依 Timecode FPS 取樣寫入全部原生 Frames。"
        : cap1(mode) + " — " + (pick !== null ? "tap destination" : "tap a cue")}</div>}
      {s.nativeCuePointError && <div className="mode-banner">{s.nativeCuePointError}</div>}
      <div className="cuegrid" style={{ gridTemplateColumns: `repeat(${cols}, 1fr)` }}>
        {cues.map((c) => {
          const focused = s.focusedCue === cueKey(c);
          return (
            <SwipeCell key={c.slot} className={`cue ${c.name || c.nativeThumbnail ? "used" : "empty"} ${c.running ? "running" : ""} ${focused ? "focused" : ""} ${pick === c.slot ? "picked" : ""}`}
              style={{ "--cue": c.color || "#444" } as React.CSSProperties}
              onTap={() => { down(c); up(c); }}
              actions={c.name || c.nativeThumbnail ? [
                { label: c.running ? "Stop" : "Play", kind: "go", run: () => send({ t: c.running ? "stopCue" : "playCue", page, slot: c.slot, how: "restart" } as Command) },
                { label: "Edit", run: () => { send({ t: "focusCue", page, slot: c.slot }); setEditing(c.slot); } },
                { label: "Update", kind: "store", run: () => send({ t: "cueOp", op: "update", page, slot: c.slot }) },
                { label: "Rename", run: () => setRename(c.slot) },
                { label: "Copy →", run: () => { setMode("copy"); setPick(c.slot); } },
                { label: "Delete", kind: "danger", run: () => send({ t: "cueOp", op: "delete", page, slot: c.slot }) },
              ] : [
                { label: "Store here", kind: "store", run: () => send({ t: "cueOp", op: "store", page, slot: c.slot }) },
              ]}>
              <span className="cnum">{c.slot}</span>
              {c.nativeThumbnail ? <img className="thumb native-cue-thumb" src={c.nativeThumbnail}
                alt={c.name || "BEYOND Cue " + c.slot} /> :
                c.name && (c.nativeCueType !== undefined
                  ? <span className="muted" title="Native BEYOND CueType; image not loaded">Type {c.nativeCueType}</span>
                  : <Thumb kind={c.shape} color={c.color} />)}
              <span className="cname">{c.name}</span>
            </SwipeCell>
          );
        })}
      </div>
      {editing !== null && (() => { const ec = s.cues.find((q) => q.page === page && q.slot === editing); return ec ? <CueEditor s={s} send={send} cue={ec} onClose={() => setEditing(null)} /> : null; })()}
      {rename !== null && <NameDialog title="Rename cue" initial={cues.find((c) => c.slot === rename)?.name ?? ""}
        onDone={(n) => { if (n) send({ t: "cueOp", op: "rename", page, slot: rename, name: n }); setRename(null); }} />}
    </div>
  );
}

const CUE_SWATCH = ["#ff3b3b", "#ffb020", "#f4e04d", "#3ddc6a", "#2fd2e0", "#3b7bff", "#a35bff", "#ff4fd8", "#ffffff"];

function NativeFrameVectors({ frame, selected, onSelect, preview, onDrag, onDrop, onCancel }: {
  frame: NativeCueVectorFrame;
  selected: number;
  onSelect: (index: number) => void;
  preview?: { x: number; y: number };
  onDrag: (index: number, x: number, y: number) => void;
  onDrop: (index: number, x: number, y: number) => void;
  onCancel: () => void;
}) {
  const dragging = useRef<{ index: number; startX: number; startY: number; moved: boolean } | null>(null);
  const locate = (event: React.PointerEvent<SVGSVGElement>) => {
    const svg = event.currentTarget;
    const pointer = svg.createSVGPoint();
    pointer.x = event.clientX;
    pointer.y = event.clientY;
    const local = pointer.matrixTransform(svg.getScreenCTM()!.inverse());
    const toNative = (v: number) => Math.max(-8000, Math.min(7999.75, v));
    return {
      x: Math.round(toNative(local.x) * 4.096) / 4.096,
      y: Math.round(toNative(-local.y) * 4.096) / 4.096,
    };
  };
  const down = (event: React.PointerEvent<SVGSVGElement>) => {
    if (!frame.points.length) return;
    const { x, y } = locate(event);
    let nearest = 0;
    let distance = Infinity;
    frame.points.forEach((point, index) => {
      const dx = point.x - x;
      const dy = point.y - y;
      const d = dx * dx + dy * dy;
      if (d < distance) { distance = d; nearest = index; }
    });
    onSelect(nearest + 1);
    dragging.current = { index: nearest + 1, startX: event.clientX, startY: event.clientY, moved: false };
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const move = (event: React.PointerEvent<SVGSVGElement>) => {
    const drag = dragging.current;
    if (!drag) return;
    if (!drag.moved && Math.hypot(event.clientX - drag.startX, event.clientY - drag.startY) < 4) return;
    drag.moved = true;
    const { x, y } = locate(event);
    onDrag(drag.index, x, y);
  };
  const up = (event: React.PointerEvent<SVGSVGElement>) => {
    const drag = dragging.current;
    dragging.current = null;
    if (!drag) return;
    if (drag.moved) {
      const { x, y } = locate(event);
      onDrop(drag.index, x, y);
    }
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
  };
  const cancel = () => { dragging.current = null; onCancel(); };
  const selectedPoint = frame.points[selected - 1];
  const marker = selectedPoint ? (preview ?? selectedPoint) : undefined;
  return <svg className="native-vector-canvas" viewBox="-8192 -8192 16384 16384"
    aria-label="Native BEYOND Frame vectors, drag to move selected point"
    onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={cancel}>
    <line x1={-8192} y1={0} x2={8192} y2={0} stroke="#303030" strokeWidth={15} />
    <line x1={0} y1={-8192} x2={0} y2={8192} stroke="#303030" strokeWidth={15} />
    {frame.points.map((point, index) => {
      if (!index || point.blanked) return null;
      const previous = frame.points[index - 1];
      const from = preview && index === selected ? preview : previous;
      const to = preview && index + 1 === selected ? preview : point;
      return <line key={index} x1={from.x} y1={-from.y} x2={to.x} y2={-to.y}
        stroke={"rgb(" + point.r + "," + point.g + "," + point.b + ")"} strokeWidth={27} strokeLinecap="round" />;
    })}
    {marker && <circle cx={marker.x} cy={-marker.y} r={100} fill="none"
      stroke="#70d5ff" strokeWidth={33} />}
  </svg>;
}

function NativeCuePointEditor({ s, send, cue, timeMs }: {
  s: StudioState; send: (c: Command) => void; cue: Cue; timeMs: number;
}) {
  const [frameIndex, setFrameIndex] = useState(1);
  const [nativeFps, setNativeFps] = useState(30);
  const [nativeBpm, setNativeBpm] = useState(120);
  const [pointIndex, setPointIndex] = useState(1);
  const [draft, setDraft] = useState({ x: "", y: "", z: "", r: "", g: "", b: "", blanked: false });
  const vectors = s.nativeCueVectors?.page === cue.page
    && s.nativeCueVectors.slot === cue.slot ? s.nativeCueVectors : undefined;
  const frame = vectors?.frames.find((f) => f.index === frameIndex);
  const point = frame?.points[pointIndex - 1];
  const [draggingPoint, setDraggingPoint] = useState<number | null>(null);
  const insertedSelection = useRef<number | null>(null);
  const changePoint = (index: number, x: number, y: number) => {
    send({ t: "setNativeCuePoint", page: cue.page, slot: cue.slot, frame: frameIndex, point: index, x, y });
    setDraggingPoint(null);
  };
  useEffect(() => {
    if (!frame) return;
    if (insertedSelection.current !== null && frame.pointCount >= insertedSelection.current) {
      setPointIndex(insertedSelection.current);
      insertedSelection.current = null;
    } else if (pointIndex > frame.pointCount) {
      setPointIndex(Math.max(1, frame.pointCount));
    }
  }, [frame?.pointCount, pointIndex]);
  useEffect(() => {
    send({ t: "loadNativeCuePoints", page: cue.page, slot: cue.slot });
  }, [cue.page, cue.slot]);
  useEffect(() => {
    if (!point) return;
    setDraft({
      x: String(point.x), y: String(point.y), z: String(point.z),
      r: String(point.r), g: String(point.g), b: String(point.b), blanked: point.blanked,
    });
  }, [point]);
  const numeric = (key: "x" | "y" | "z" | "r" | "g" | "b") => (
    <label key={key}>{key.toUpperCase()}
      <input type="number" value={draft[key]} step={key === "x" || key === "y" || key === "z" ? "any" : "1"}
        min={key === "r" || key === "g" || key === "b" ? 0 : undefined}
        max={key === "r" || key === "g" || key === "b" ? 255 : undefined}
        onChange={(e) => setDraft((d) => ({ ...d, [key]: e.target.value }))} />
    </label>
  );
  return <div className="panel">
    <div className="tool-title">BEYOND native Frame · editable points</div>
    {!vectors ? <span className="muted">Reading original Cue points…</span> : <>
      <div className="ce-grid">
        <label>Frame
          <select value={frameIndex} onChange={(e) => { setFrameIndex(Number(e.target.value)); setPointIndex(1); }}>
            {vectors.frames.map((f) => <option key={f.index} value={f.index}>Frame {f.index} · {f.pointCount} points</option>)}
          </select>
        </label>
        <label>Point
          <input type="number" min={1} max={frame?.pointCount ?? 1}
            value={pointIndex}
            onChange={(e) => setPointIndex(Math.max(1, Math.min(frame?.pointCount ?? 1, Number(e.target.value) || 1)))} />
        </label>
      </div>
      {frame && <div className="row">
        <Btn kind="store" disabled={!s.shapes.length}
          onClick={() => send({ t: "updateNativeCueFrame", page: cue.page,
            slot: cue.slot, frame: frameIndex, timeMs, bpm: nativeBpm })}>
          將 Studio Point／Line／FX 寫入原生 Frame {frameIndex}
        </Btn>
        <span className="muted">覆寫此 Frame 的掃描點；動態 FX 為目前時間快照，原 Cue 其他 Frame 不變。Workspace 存檔請用 Save BEYOND Workspace。</span>
      </div>}
      {frame && vectors.frames.length > 1 && s.nativeCueAnimationWriter && <div className="row">
        <Btn kind="store" disabled={!s.shapes.length}
          onClick={() => send({ t: "updateNativeCueAnimation", page: cue.page,
            slot: cue.slot, timeMs, fps: nativeFps, bpm: nativeBpm })}>
          將 Studio 動態效果寫入全部 {vectors.frames.length} 個原生 Frames
        </Btn>
        <label>取樣 FPS <input type="number" min={1} step="any" value={nativeFps}
          onChange={e => setNativeFps(Number(e.target.value))} /></label>
        <label>FX BPM <input type="number" min={1} step="any" value={nativeBpm}
          onChange={e => setNativeBpm(Number(e.target.value))} /></label>
        <span className="muted">從上方 Time 預覽位置開始，以 FPS／BPM 逐格取樣 Point／Line／Color／FX，覆寫此 Cue 所有既有 Frames；不建立空白 Cue。原廠 Cue 播放速度沿用原設定。</span>
      </div>}
      {frame && <NativeFrameVectors frame={frame} selected={pointIndex} onSelect={setPointIndex}
        preview={draggingPoint === pointIndex ? { x: Number(draft.x), y: Number(draft.y) } : undefined}
        onDrag={(index, x, y) => {
          setDraggingPoint(index);
          setDraft((d) => ({ ...d, x: String(x), y: String(y) }));
        }}
        onDrop={changePoint}
        onCancel={() => {
          setDraggingPoint(null);
          if (point) setDraft((d) => ({ ...d, x: String(point.x), y: String(point.y) }));
        }} />}
      {point && <div className="ce-grid native-point-fields">
        {(["x", "y", "z", "r", "g", "b"] as const).map(numeric)}
        <label>Blanked
          <input type="checkbox" checked={draft.blanked}
            onChange={(e) => setDraft((d) => ({ ...d, blanked: e.target.checked }))} />
        </label>
        <Btn kind="go" onClick={() => send({
          t: "setNativeCuePoint", page: cue.page, slot: cue.slot,
          frame: frameIndex, point: pointIndex,
          x: Number(draft.x), y: Number(draft.y), z: Number(draft.z),
          r: Number(draft.r), g: Number(draft.g), b: Number(draft.b),
          blanked: draft.blanked,
        })}>Write point into BEYOND Cue</Btn>
        <Btn onClick={() => {
          insertedSelection.current = pointIndex + 1;
          send({ t: "insertNativeCuePoint", page: cue.page, slot: cue.slot, frame: frameIndex, point: pointIndex });
        }}>Insert point after</Btn>
        <Btn onClick={() => {
          send({ t: "deleteNativeCuePoint", page: cue.page, slot: cue.slot, frame: frameIndex, point: pointIndex });
          setPointIndex(Math.max(1, Math.min(frame.pointCount - 1, pointIndex)));
        }}>Delete point</Btn>
      </div>}
      <span className="muted">{vectors.frames.length} native Frames · {vectors.frames.reduce((total, f) => total + f.pointCount, 0)} native points</span>
    </>}
    {s.nativeCuePointError && <p className="muted">{s.nativeCuePointError}</p>}
  </div>;
}

function CueEditor({ s, send, cue, onClose }: { s: StudioState; send: (c: Command) => void; cue: Cue; onClose: () => void }) {
  const set = (patch: Partial<Cue>) => send({ t: "setCue", page: cue.page, slot: cue.slot, patch });
  const rows = Object.entries(cue.content);
  const [frameTimeMs, setFrameTimeMs] = useState(0);
  const hasNativeFrame = Boolean(cue.nativeThumbnail);
  useEffect(() => {
    if (!hasNativeFrame) return;
    const timeout = setTimeout(() => send({
      t: "previewNativeCueFrame", page: cue.page, slot: cue.slot, timeMs: frameTimeMs,
    }), 100);
    return () => clearTimeout(timeout);
  }, [cue.page, cue.slot, frameTimeMs, hasNativeFrame]);
  const preview = s.nativeFramePreview?.page === cue.page
    && s.nativeFramePreview?.slot === cue.slot
    && s.nativeFramePreview?.timeMs === frameTimeMs
    ? s.nativeFramePreview.dataUrl : cue.nativeThumbnail;
  const fmtV = (v: Partial<Laser>) => [
    v.pos && `Pos ${v.pos.x.toFixed(2)}, ${v.pos.y.toFixed(2)}`,
    v.size && `Size ${Math.round(v.size.x * 100)}×${Math.round(v.size.y * 100)}%`,
    v.rotation !== undefined && `Rot ${Math.round(v.rotation)}°`,
    v.color && `RGB ${Math.round(v.color.r * 255)},${Math.round(v.color.g * 255)},${Math.round(v.color.b * 255)}`,
    v.zoom !== undefined && `Zoom ${Math.round(v.zoom * 100)}%`,
    v.fx && `FX ${Object.keys(v.fx).join(", ")}`,
  ].filter(Boolean).join(" · ");
  return (
    <div className="modal-bg" onPointerDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal cue-editor">
        <h3>Edit cue {cue.page}.{cue.slot}</h3>
        {cue.nativeCueType !== undefined && <span className="muted">BEYOND CueType: {cue.nativeCueType}</span>}
        {hasNativeFrame && <div className="panel">
          <div className="tool-title">BEYOND Native Frame · time preview</div>
          <img src={preview} alt="BEYOND rendered Cue frame"
            style={{ display: "block", width: 256, height: 256, maxWidth: "100%",
              objectFit: "contain", background: "#000", margin: "0 auto 10px" }} />
          <input type="range" min={0} max={Math.max(10000, frameTimeMs)}
            step={50} value={frameTimeMs}
            onChange={(e) => setFrameTimeMs(Number(e.target.value))} />
          <label>Time (ms) <input type="number" min={0} value={frameTimeMs}
            onChange={(e) => setFrameTimeMs(Math.max(0, Math.trunc(Number(e.target.value))))} /></label>
          <span className="muted">Original BEYOND-rendered PNG, not editable vector points</span>
        </div>}
        {hasNativeFrame && <NativeCuePointEditor s={s} send={send} cue={cue} timeMs={frameTimeMs} />}
        <div className="ce-grid">
          <label>Name<input value={cue.name} onChange={(e) => set({ name: e.target.value })} /></label>
          <div><span className="re-label">Colour</span><div className="seg">{CUE_SWATCH.map((c) => <button key={c} className={`swatch ${cue.color === c ? "on" : ""}`} style={{ background: c }} onClick={() => set({ color: c })} />)}</div></div>
          <div className="seg">{(["toggle", "flash", "restart"] as const).map((m) => <Btn key={m} on={cue.mode === m} onClick={() => set({ mode: m })}>{m[0].toUpperCase() + m.slice(1)}</Btn>)}</div>
        </div>
        <div className="encoders">
          {cue.nativeBrightness !== undefined &&
            <Encoder label="Cue brightness" value={cue.nativeBrightness} min={0} max={100}
              fmt={(v) => String(Math.round(v)) + "%"}
              onChange={(v) => set({ nativeBrightness: v })} />}
          {cue.nativeAnimationSpeed !== undefined &&
            <Encoder label="Animation speed" value={cue.nativeAnimationSpeed} min={0} max={400}
              fmt={(v) => String(Math.round(v)) + "%"}
              onChange={(v) => set({ nativeAnimationSpeed: v })} />}
          <Encoder label="Fade in" value={cue.fadeIn} min={0} max={10} fmt={(v) => `${v.toFixed(1)} s`} onChange={(v) => set({ fadeIn: v })} />
          <Encoder label="Fade out" value={cue.fadeOut} min={0} max={10} fmt={(v) => `${v.toFixed(1)} s`} onChange={(v) => set({ fadeOut: v })} />
          <Encoder label="Delay" value={cue.delay} min={0} max={10} fmt={(v) => `${v.toFixed(1)} s`} onChange={(v) => set({ delay: v })} />
        </div>
        <div className="tool-title">Content ({rows.length} lasers)</div>
        <div className="ce-content">
          {rows.length ? rows.map(([id, v]) => (
            <div key={id} className="ce-row"><b>Laser {id}</b><span>{fmtV(v)}</span>
              <Btn kind="danger" onClick={() => { const n = { ...cue.content }; delete n[Number(id)]; set({ content: n }); }}>Remove</Btn></div>
          )) : <p className="muted">Empty. Touch values in the programmer, then Update.</p>}
        </div>
        <div className="row">
          <span className="muted">{Object.keys(s.touched).length ? `Programmer: ${Object.keys(s.touched).length} lasers with values` : "Programmer empty"}</span>
          <Btn kind="store" disabled={!Object.keys(s.touched).length} onClick={() => send({ t: "cueOp", op: "update", page: cue.page, slot: cue.slot })}>Update from programmer</Btn>
          <Btn kind="go" onClick={() => send({ t: "playCue", page: cue.page, slot: cue.slot, how: "restart" })}>Play</Btn>
          <Btn onClick={onClose}>Close</Btn>
        </div>
      </div>
    </div>
  );
}

/* ───────────── QuickFX ───────────── */
export function QuickFxPool({ s, send, be }: P) {
  const layers = [...new Set(s.quickfx.map((q) => q.layer))];
  const [layer, setLayer] = useState(1);
  const sendRef = useRef(send);
  sendRef.current = send;
  useEffect(() => {
    if (be.name === "Windows / BEYOND native") sendRef.current({ t: "queryNativeFxNames", layer });
  }, [be.name, layer]);
  const [focus, setFocus] = useState<number | null>(null);
  return (
    <div className="qfx">
      <div className="cue-head">
        <Tabs items={layers.map((l) => [String(l), `Layer ${l}`] as [string, string])} value={String(layer)} onChange={(v) => setLayer(Number(v))} />
        <CapBadge cap={cap(be, "quickfx")} />
      </div>
      <div className="qfx-grid">
        {s.quickfx.filter((q) => q.layer === layer).map((q) => (
          <button key={q.slot} className={`cue ${q.used ? "used" : "empty"} ${q.playing ? "running" : ""} ${focus === q.slot ? "focused" : ""}`}
            style={{ "--cue": "#d38a2c" } as React.CSSProperties}
            onClick={() => { setFocus(q.slot); send({ t: "quickFx", layer, slot: q.slot, on: !q.playing }); }}>
            <span className="cnum">{q.slot}</span><span className="cname">{q.name}</span>
          </button>
        ))}
      </div>
    </div>
  );
}

/* ───────────── Shape / Frame editor ───────────── */
export function ShapePath({ o, sel }: { o: ShapeObj; sel?: boolean }) {
  const pts: string[] = [];
  const P = (x: number, y: number) => pts.push(`${x.toFixed(3)},${(-y).toFixed(3)}`);
  const n = 64;
  switch (o.kind) {
    case "line": P(-1, 0); P(1, 0); break;
    case "point": break;
    case "circle": for (let i = 0; i <= n; i++) P(Math.cos((i / n) * 2 * Math.PI), Math.sin((i / n) * 2 * Math.PI)); break;
    case "arc": for (let i = 0; i <= n; i++) P(Math.cos((i / n) * 1.4 * Math.PI), Math.sin((i / n) * 1.4 * Math.PI)); break;
    case "rect": P(-1, -1); P(1, -1); P(1, 1); P(-1, 1); P(-1, -1); break;
    case "polygon": for (let i = 0; i <= 6; i++) P(Math.cos((i / 6) * 2 * Math.PI), Math.sin((i / 6) * 2 * Math.PI)); break;
    case "star": for (let i = 0; i <= 10; i++) { const r = i % 2 ? 0.42 : 1, a = (i / 10) * 2 * Math.PI + Math.PI / 2; P(r * Math.cos(a), r * Math.sin(a)); } break;
    case "wave": for (let i = 0; i <= n; i++) P(-1 + (2 * i) / n, 0.5 * Math.sin((i / n) * 4 * Math.PI)); break;
    case "spiral": for (let i = 0; i <= n * 2; i++) { const t = i / (n * 2); P(t * Math.cos(t * 6 * Math.PI), t * Math.sin(t * 6 * Math.PI)); } break;
    case "path": P(-1, -0.6); P(-0.3, 0.8); P(0.2, -0.2); P(1, 0.6); break;
    case "text": break;
  }
  const tr = `translate(${o.x} ${-o.y}) rotate(${-o.rot}) scale(${o.sx} ${o.sy})`;
  return (
    <g transform={tr} className={sel ? "shape sel" : "shape"}>
      {o.kind === "point" && <circle r={0.06 / Math.max(o.sx, 0.01)} fill={o.color} />}
      {o.kind === "text" && <text y="0.2" fontSize="0.55" textAnchor="middle" fill={o.color} style={{ fontWeight: 800 }}>LASER</text>}
      {pts.length > 1 && <polyline points={pts.join(" ")} fill="none" stroke={o.color} strokeWidth={2} vectorEffect="non-scaling-stroke" strokeLinejoin="round" />}
      {sel && <rect x="-1.1" y="-1.1" width="2.2" height="2.2" className="bbox" vectorEffect="non-scaling-stroke" />}
    </g>
  );
}

const SHAPE_KINDS: ShapeKind[] = ["line", "point", "circle", "arc", "rect", "polygon", "star", "wave", "spiral", "text", "path"];
const SWATCH = ["#ff3b3b", "#3ddc6a", "#3b7bff", "#f4e04d", "#2fd2e0", "#ff4fd8", "#ffffff"];

export function ShapeEditor({ s, send, be }: P) {
  const [sel, setSel] = useState<number[]>([]);
  const svg = useRef<SVGSVGElement>(null);
  const drag = useRef<Map<number, { start: Vec2; base: ShapeObj[] }>>(new Map());
  const shapes = s.shapes;
  const push = (sh: ShapeObj[]) => send({ t: "setShapes", shapes: sh });
  const nid = () => Math.max(0, ...shapes.map((x) => x.id)) + 1;
  const norm = (e: { clientX: number; clientY: number }): Vec2 => {
    // Map through the SVG's own CTM so preserveAspectRatio letterboxing is respected (viewBox coords, y flipped like ShapePath).
    const el = svg.current!;
    const m = el.getScreenCTM();
    if (!m) {
      const r = el.getBoundingClientRect();
      return { x: ((e.clientX - r.left) / r.width) * 2.4 - 1.2, y: 1.2 - ((e.clientY - r.top) / r.height) * 2.4 };
    }
    const pt = new DOMPoint(e.clientX, e.clientY).matrixTransform(m.inverse());
    return { x: pt.x, y: -pt.y };
  };
  const selected = shapes.filter((x) => sel.includes(x.id));
  const one = selected[0];
  const mod = (f: (o: ShapeObj) => ShapeObj) => push(shapes.map((o) => (sel.includes(o.id) ? f(o) : o)));
  const ptrs = useRef(new Map<number, Vec2>());
  const pinch = useRef<{ d0: number; a0: number; base: ShapeObj[] } | null>(null);
  const emptyTap = useRef<{ id: number; start: Vec2 } | null>(null);

  const down = (e: PointerEvent<SVGSVGElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = norm(e);
    ptrs.current.set(e.pointerId, p);
    emptyTap.current = null;
    if (ptrs.current.size === 2 && sel.length) {
      const [a, b] = [...ptrs.current.values()];
      pinch.current = { d0: Math.hypot(a.x - b.x, a.y - b.y), a0: Math.atan2(b.y - a.y, b.x - a.x), base: selected };
      drag.current.clear();
      return;
    }
    const hit = (e.target as Element).closest("[data-shape]")?.getAttribute("data-shape");
    if (hit) {
      const id = Number(hit);
      const ns = e.shiftKey ? [...new Set([...sel, id])] : sel.includes(id) ? sel : [id];
      setSel(ns);
      drag.current.set(e.pointerId, { start: p, base: shapes.filter((x) => ns.includes(x.id)) });
    } else if (ptrs.current.size === 1) emptyTap.current = { id: e.pointerId, start: p }; // A second finger can still join before clearing the selection
    else emptyTap.current = null;
  };
  const move = (e: PointerEvent<SVGSVGElement>) => {
    if (!ptrs.current.has(e.pointerId)) return;
    const p = norm(e);
    const tap = emptyTap.current;
    if (tap?.id === e.pointerId && Math.hypot(p.x - tap.start.x, p.y - tap.start.y) > 0.03) emptyTap.current = null;
    ptrs.current.set(e.pointerId, p);
    if (pinch.current && ptrs.current.size === 2) {
      const [a, b] = [...ptrs.current.values()];
      const k = Math.hypot(a.x - b.x, a.y - b.y) / (pinch.current.d0 || 1);
      const da = ((Math.atan2(b.y - a.y, b.x - a.x) - pinch.current.a0) * 180) / Math.PI;
      const base = pinch.current.base;
      push(shapes.map((o) => { const b0 = base.find((x) => x.id === o.id); return b0 ? { ...o, sx: b0.sx * k, sy: b0.sy * k, rot: b0.rot + da } : o; }));
      return;
    }
    const d = drag.current.get(e.pointerId);
    if (!d) return;
    const dx = p.x - d.start.x, dy = p.y - d.start.y;
    push(shapes.map((o) => { const b0 = d.base.find((x) => x.id === o.id); return b0 ? { ...o, x: b0.x + dx, y: b0.y + dy } : o; }));
  };
  const up = (e: PointerEvent<SVGSVGElement>) => {
    if (e.type === "pointerup" && emptyTap.current?.id === e.pointerId) setSel([]);
    if (emptyTap.current?.id === e.pointerId) emptyTap.current = null;
    ptrs.current.delete(e.pointerId); drag.current.delete(e.pointerId);
    if (ptrs.current.size < 2) pinch.current = null;
    if (ptrs.current.size === 0) { drag.current.clear(); emptyTap.current = null; }
  };

  const add = (kind: ShapeKind) => { const id = nid(); push([...shapes, { id, kind, x: 0, y: 0, sx: 0.4, sy: 0.4, rot: 0, color: "#2fd2e0" }]); setSel([id]); };
  const dup = () => { let id = nid(); const c = selected.map((o) => ({ ...o, id: id++, x: o.x + 0.1, y: o.y - 0.1 })); push([...shapes, ...c]); setSel(c.map((o) => o.id)); };
  const grp = () => { const g = Date.now() % 100000; mod((o) => ({ ...o, group: g })); };
  const ungrp = () => mod((o) => ({ ...o, group: undefined }));
  const f = s.frame;
  return (
    <div className="editor">
      <div className="tool-col">
        <div className="tool-title">Add</div>
        {SHAPE_KINDS.map((k) => <Btn key={k} onClick={() => add(k)}>{k}</Btn>)}
      </div>
      <div className="editor-main">
        <div className="stage-tools">
          <div className="seg">
            <Btn onClick={dup} disabled={!sel.length}>Duplicate</Btn>
            <Btn onClick={grp} disabled={sel.length < 2}>Group</Btn>
            <Btn onClick={ungrp} disabled={!sel.length}>Ungroup</Btn>
            <Btn onClick={() => setSel(shapes.map((x) => x.id))}>Select All</Btn>
            <Btn kind="danger" onClick={() => { push(shapes.filter((x) => !sel.includes(x.id))); setSel([]); }} disabled={!sel.length}>Delete</Btn>
          </div>
          <div className="seg">{SWATCH.map((c) => <button key={c} className="swatch" style={{ background: c }} onClick={() => mod((o) => ({ ...o, color: c }))} />)}</div>
          <CapBadge cap={cap(be, "shapeEditor")} />
        </div>
        <svg ref={svg} className="frame-canvas" viewBox="-1.2 -1.2 2.4 2.4" onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} onLostPointerCapture={up}>
          <rect x="-1" y="-1" width="2" height="2" className="frame-bounds" />
          <line x1="-1" x2="1" y1="0" y2="0" className="grid" /><line y1="-1" y2="1" x1="0" x2="0" className="grid" />
          {shapes.map((o) => <g key={o.id} data-shape={o.id}><ShapePath o={o} sel={sel.includes(o.id)} /></g>)}
        </svg>
      </div>
      <div className="prop-col">
        <div className="tool-title">Object {one ? `#${one.id} ${one.kind}` : "—"}</div>
        {one ? <>
          <Encoder label="X" value={one.x} min={-1} max={1} reset={0} onChange={(v) => mod((o) => ({ ...o, x: v }))} />
          <Encoder label="Y" value={one.y} min={-1} max={1} reset={0} onChange={(v) => mod((o) => ({ ...o, y: v }))} />
          <Encoder label="Scale X" value={one.sx} min={0.02} max={1.5} onChange={(v) => mod((o) => ({ ...o, sx: v }))} />
          <Encoder label="Scale Y" value={one.sy} min={0.02} max={1.5} onChange={(v) => mod((o) => ({ ...o, sy: v }))} />
          <Encoder label="Rotate" value={one.rot} min={-180} max={180} reset={0} fmt={deg} onChange={(v) => mod((o) => ({ ...o, rot: v }))} />
        </> : <p className="muted">Tap an object. Two fingers on the canvas scale and rotate the selection.</p>}
        <div className="tool-title">Frame output</div>
        <Encoder label="Blank points" value={f.blankPoints} min={0} max={40} fmt={(v) => `${Math.round(v)}`} onChange={(v) => send({ t: "setFrame", key: "blankPoints", value: Math.round(v) })} />
        <Encoder label="Corner points" value={f.cornerPoints} min={0} max={20} fmt={(v) => `${Math.round(v)}`} onChange={(v) => send({ t: "setFrame", key: "cornerPoints", value: Math.round(v) })} />
        <Encoder label="Visible points" value={f.visiblePoints} min={50} max={2000} fmt={(v) => `${Math.round(v)}`} onChange={(v) => send({ t: "setFrame", key: "visiblePoints", value: Math.round(v) })} />
        <Encoder label="Density" value={f.density} min={0} max={1} fmt={pct} onChange={(v) => send({ t: "setFrame", key: "density", value: v })} />
        <Encoder label="Scan speed" value={f.scanRate} min={5000} max={60000} fmt={(v) => `${Math.round(v / 1000)}k pps`} onChange={(v) => send({ t: "setFrame", key: "scanRate", value: Math.round(v) })} />
      </div>
    </div>
  );
}

/* ───────────── Effects editor (stack) ───────────── */
type FxFamily = "Point" | "Line" | "Color" | "Shape" | "Motion";
const FX_FAMILIES: FxFamily[] = ["Point", "Line", "Color", "Shape", "Motion"];
const FX_LIB: [string, FxCategory, FxFamily][] = [
  ["Point Chase", "animation", "Point"], ["Point Pulse", "animation", "Point"],
  ["Line Trace", "animation", "Line"], ["Line Dash", "animation", "Line"],
  ["Wave", "animation", "Line"], ["Strobe", "animation", "Line"],
  ["Color Gradient", "color", "Color"], ["Color Chase", "color", "Color"],
  ["Rainbow", "color", "Color"], ["Color Cycle", "color", "Color"], ["Fade", "color", "Color"],
  ["Rotate", "geometry", "Shape"], ["Scale", "geometry", "Shape"], ["Skew", "geometry", "Shape"],
  ["Clone", "clone", "Shape"], ["Mirror Clone", "clone", "Shape"],
  ["Bounce", "animation", "Motion"], ["Move X", "position", "Motion"],
  ["Move Y", "position", "Motion"], ["Circle Path", "position", "Motion"],
];

function FxFrameCanvas({ points }: { points: { x: number; y: number; color: number }[] }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const context = canvas.current?.getContext("2d");
    if (!context) return;
    const width = context.canvas.width, height = context.canvas.height;
    context.fillStyle = "#050608";
    context.fillRect(0, 0, width, height);
    context.strokeStyle = "#202630";
    context.lineWidth = 1;
    context.beginPath();
    context.moveTo(width / 2, 0); context.lineTo(width / 2, height);
    context.moveTo(0, height / 2); context.lineTo(width, height / 2);
    context.stroke();
    const scale = Math.min(width, height) * 0.46 / 32767;
    for (let index = 1; index < points.length; index++) {
      const p = points[index], prev = points[index - 1];
      if (!p.color || !prev.color) continue;
      const color = p.color;
      const r = color & 255, g = (color >>> 8) & 255, b = (color >>> 16) & 255;
      context.strokeStyle = `rgb(${r},${g},${b})`;
      context.lineWidth = 1.6;
      context.beginPath();
      context.moveTo(width / 2 + prev.x * scale, height / 2 - prev.y * scale);
      context.lineTo(width / 2 + p.x * scale, height / 2 - p.y * scale);
      context.stroke();
    }
  }, [points]);
  return <canvas ref={canvas} className="fx-real-preview" width={720} height={480}
    aria-label="Rust generated laser scan frame preview" />;
}

type Look = {
  name: string;
  icon: ShapeKind;
  color: string;
  shapes: Omit<ShapeObj, "id">[];
  fx: Omit<FxNode, "id">[];
  fan?: { attr: "phase" | "offset" | "rotation"; span: number };
};
const FX = (type: string, category: FxCategory, o: Partial<FxNode> = {}): Omit<FxNode, "id"> =>
  ({ type, category, enabled: true, amount: 0.5, speed: 0.5, phase: 0, offset: 0, direction: 1, repeat: 1, beatSync: true, ...o });
const SH = (kind: ShapeKind, color: string, o: Partial<ShapeObj> = {}): Omit<ShapeObj, "id"> =>
  ({ kind, color, x: 0, y: 0, sx: 0.6, sy: 0.6, rot: 0, ...o });
// One-tap complete looks: shape + FX chain + how the look fans across the selection.
const LOOKS: Look[] = [
  { name: "Beam Fan", icon: "line", color: "#3b8cff", shapes: [SH("line", "#3b8cff", { sy: 0.02 })], fx: [FX("Rotate", "geometry", { amount: 0.25, speed: 0 })], fan: { attr: "rotation", span: 160 } },
  { name: "Wave Sheet", icon: "wave", color: "#2fd2e0", shapes: [SH("wave", "#2fd2e0", { sx: 0.9 })], fx: [FX("Wave", "animation", { amount: 0.4, speed: 0.4 })], fan: { attr: "phase", span: 360 } },
  { name: "Tunnel", icon: "circle", color: "#a35bff", shapes: [SH("circle", "#a35bff")], fx: [FX("Clone", "clone", { repeat: 6, amount: 0.6 }), FX("Rotate", "geometry", { speed: 0.4 })] },
  { name: "Star Spin", icon: "star", color: "#f4e04d", shapes: [SH("star", "#f4e04d")], fx: [FX("Rotate", "geometry", { speed: 0.6 })], fan: { attr: "rotation", span: 72 } },
  { name: "Rainbow Fan", icon: "line", color: "#ff4fd8", shapes: [SH("line", "#ffffff", { sy: 0.02 })], fx: [FX("Rainbow", "color", { speed: 0.3 }), FX("Rotate", "geometry", { amount: 0.2, speed: 0 })], fan: { attr: "rotation", span: 160 } },
  { name: "Spiral", icon: "spiral", color: "#3ddc6a", shapes: [SH("spiral", "#3ddc6a")], fx: [FX("Rotate", "geometry", { speed: 0.7 })] },
  { name: "Liquid Sky", icon: "wave", color: "#2fd2e0", shapes: [SH("wave", "#2fd2e0", { sx: 1, sy: 0.5 })], fx: [FX("Wave", "animation", { amount: 0.6, speed: 0.25 }), FX("Color Cycle", "color", { speed: 0.15 })], fan: { attr: "phase", span: 180 } },
  { name: "Strobe Dots", icon: "point", color: "#ffffff", shapes: [SH("point", "#ffffff")], fx: [FX("Clone", "clone", { repeat: 8 }), FX("Strobe", "animation", { speed: 0.9 })], fan: { attr: "offset", span: 1 } },
  { name: "Cross Beams", icon: "line", color: "#ff3b3b", shapes: [SH("line", "#ff3b3b", { sy: 0.02 })], fx: [FX("Rotate", "geometry", { amount: 0.5, speed: 0 })], fan: { attr: "rotation", span: 90 } },
  { name: "Comet", icon: "arc", color: "#ffb020", shapes: [SH("arc", "#ffb020")], fx: [FX("Rotate", "geometry", { speed: 0.5 }), FX("Fade", "color", { speed: 0.4 })] },
];

export function LooksPalette({ s, send }: P) {
  const sel = s.lasers.filter((l) => s.selection.includes(l.id));
  const ordered = [...sel].sort((a, b) => a.stage.x - b.stage.x);
  const [applied, setApplied] = useState<string | null>(null);
  const apply = (look: Look) => {
    let sid = 0, fid = 0;
    send({ t: "setShapes", shapes: look.shapes.map((sh) => ({ ...sh, id: ++sid })) });
    send({ t: "setEffect", fx: look.fx.map((f) => ({ ...f, id: ++fid })) });
    if (look.fan && ordered.length > 1) {
      const max = look.fan.attr === "rotation" ? 1 : look.fan.attr === "phase" ? 360 : 1;
      ordered.forEach((l, i) => {
        const t = i / (ordered.length - 1);
        const attr = look.fan!.attr === "rotation" ? "rotation" : look.fan!.attr;
        send({ t: "setAttr", ids: [l.id], attr, value: t * look.fan!.span * (look.fan!.attr === "rotation" ? 1 : max / (look.fan!.attr === "phase" ? 360 : 1)) - (look.fan!.attr === "rotation" ? look.fan!.span / 2 : 0) });
      });
    }
    setApplied(look.name);
  };
  const applyUser = (u: UserLook) => {
    send({ t: "setShapes", shapes: u.shapes.map((x) => ({ ...x })) });
    send({ t: "setEffect", fx: u.fx.map((x) => ({ ...x })) });
    setApplied(u.name);
  };
  const [naming, setNaming] = useState(false);
  return (
    <div className="looks">
      <div className="looks-bar">
        <Btn kind="store" disabled={!s.shapes.length && !s.fx.length} onClick={() => setNaming(true)}>＋ 存成我的 Look</Btn>
        <span className="muted">built-in {LOOKS.length} · 我的 {s.userLooks.length}</span>
      </div>
      <div className="looks-grid">
        {s.userLooks.map((u) => (
          <SwipeCell key={"u" + u.id} className={`look mine ${applied === u.name ? "on" : ""}`} onTap={() => applyUser(u)}
            actions={[
              { label: "Apply", kind: "go", run: () => applyUser(u) },
              { label: "Delete", kind: "danger", run: () => send({ t: "deleteLook", id: u.id }) },
            ]}>
            <svg viewBox="-1.2 -1.2 2.4 2.4"><ShapePath o={{ id: 0, kind: u.shapes[0]?.kind ?? "circle", x: 0, y: 0, sx: 0.85, sy: 0.85, rot: 0, color: u.shapes[0]?.color ?? "#4cd04c" }} /></svg>
            <span>{u.name}</span>
          </SwipeCell>
        ))}
        {LOOKS.map((look) => (
          <SwipeCell key={look.name} className={`look ${applied === look.name ? "on" : ""} ${!sel.length ? "disabled" : ""}`} onTap={() => sel.length && apply(look)}
            actions={[
              { label: "Apply", kind: "go", run: () => sel.length && apply(look) },
              { label: "存成我的", kind: "store", run: () => { apply(look); send({ t: "storeLook", name: look.name }); } },
            ]}>
            <svg viewBox="-1.2 -1.2 2.4 2.4"><ShapePath o={{ id: 0, kind: look.icon, x: 0, y: 0, sx: 0.85, sy: 0.85, rot: 0, color: look.color }} /></svg>
            <span>{look.name}</span>
          </SwipeCell>
        ))}
      </div>
      {naming && <NameDialog title="存成我的 Look" initial={`Look ${s.userLooks.length + 1}`} onDone={(n) => { setNaming(false); if (n) send({ t: "storeLook", name: n }); }} />}
      <div className="looks-foot">
        {!sel.length ? <span className="muted">先選雷射，再點一個 Look 就直接出效果</span>
          : applied ? <>
              <span className="muted">已套用 <b>{applied}</b> 到 {sel.length} 台 · 可到 05 Cue 存起來</span>
              <Btn kind="go" onClick={() => send({ t: "cueOp", op: "store", page: s.workspace.page, slot: (s.cues.find((c) => c.page === s.workspace.page && !c.name)?.slot ?? 1) })}>存成下一個空 Cue</Btn>
            </>
          : <span className="muted">{sel.length} 台已選 · 點一個 Look</span>}
      </div>
    </div>
  );
}

export function FxEditor({ s, send, be }: P) {
  const sendRef = useRef(send);
  sendRef.current = send;
  useEffect(() => {
    if (be.name !== "Windows / BEYOND native") return;
    const start = performance.now();
    sendRef.current({ t: "previewFxFrame", timeMs: 0 });
    const timer = window.setInterval(() =>
      sendRef.current({ t: "previewFxFrame", timeMs: performance.now() - start }), 200);
    return () => window.clearInterval(timer);
  }, [be.name]);
  const [family, setFamily] = useState<FxFamily>("Point");
  const [focus, setFocus] = useState<number>(s.fx[0]?.id ?? 0);
  const fx = s.fx;
  const set = (next: FxNode[]) => send({ t: "setEffect", fx: next });
  const f = fx.find((x) => x.id === focus);
  const upd = (patch: Partial<FxNode>) => set(fx.map((x) => (x.id === focus ? { ...x, ...patch } : x)));
  const mv = (d: number) => { const i = fx.findIndex((x) => x.id === focus); const j = i + d; if (j < 0 || j >= fx.length) return; const n = fx.slice(); [n[i], n[j]] = [n[j], n[i]]; set(n); };
  return (
    <div className="editor">
      <div className="tool-col">
        <div className="tool-title">Effect type</div>
        <div className="fx-families">
          {FX_FAMILIES.map((group) => <Btn key={group} on={family === group} onClick={() => setFamily(group)}>{group}</Btn>)}
        </div>
        <div className="tool-title">Add effect</div>
        {FX_LIB.filter(([, , group]) => group === family).map(([t, c]) => <Btn key={t} onClick={() => { const id = Math.max(0, ...fx.map((x) => x.id)) + 1; set([...fx, { id, type: t, category: c, enabled: true, amount: 0.5, speed: 0.5, phase: 0, offset: 0, direction: 1, repeat: 1, beatSync: false }]); setFocus(id); }}><span className={`dot cat-${c}`} />{t}</Btn>)}
      </div>
      <div className="editor-main">
        <div className="stage-tools"><div className="tool-title">Chain: Shape → {fx.filter((x) => x.enabled).map((x) => x.type).join(" → ") || "(empty)"}</div><CapBadge cap={cap(be, "fxEditor")} /></div>
        <div className="fx-chain">
          <div className="fx-node src">SHAPE<br /><small>{s.shapes.length} objects</small></div>
          {fx.map((x, i) => (
            <React.Fragment key={x.id}>
              <span className="fx-arrow">→</span>
              <button className={`fx-node cat-${x.category} ${focus === x.id ? "on" : ""} ${x.enabled ? "" : "off"}`} onClick={() => setFocus(x.id)}>
                <small>{i + 1} · {x.category}</small><b>{x.type}</b>
                <i style={{ width: `${x.amount * 100}%` }} />
              </button>
            </React.Fragment>
          ))}
          <span className="fx-arrow">→</span><div className="fx-node src">OUT</div>
        </div>
        <div className="fx-preview">
          {be.name === "Windows / BEYOND native" ?
            <FxFrameCanvas points={s.fxFramePreview?.points ?? []} /> :
            <svg viewBox="-1.2 -1.2 2.4 2.4" className="frame-canvas small">
              {s.shapes.map((o) => <ShapePath key={o.id} o={o} />)}
            </svg>}
        </div>
        <div className="fx-preview-caption">{be.name === "Windows / BEYOND native"
          ? `Rust Frame · ${s.fxFramePreview?.points.length ?? 0} scan points · BEYOND SDK Image pipeline`
          : "Mock source preview"}</div>
        <Btn kind="store" onClick={() => send({ t: "saveWorkspace" })}>Save FX in Studio Show</Btn>
        <div className="muted">FX Renderer uses BEYOND SDK Image. Studio Show is not a native BEYOND Cue.</div>
      </div>
      <div className="prop-col">
        {f ? <>
          <div className="tool-title">{f.type}</div>
          <div className="seg"><Btn on={f.enabled} onClick={() => upd({ enabled: !f.enabled })}>{f.enabled ? "Enabled" : "Bypassed"}</Btn><Btn on={f.beatSync} onClick={() => upd({ beatSync: !f.beatSync })}>Beat Sync</Btn></div>
          <div className="seg"><Btn onClick={() => mv(-1)}>◀ Earlier</Btn><Btn onClick={() => mv(1)}>Later ▶</Btn><Btn kind="danger" onClick={() => set(fx.filter((x) => x.id !== focus))}>Remove</Btn></div>
          <Encoder label="Amount" value={f.amount} fmt={pct} onChange={(v) => upd({ amount: v })} />
          <Encoder label="Speed" value={f.speed} fmt={pct} onChange={(v) => upd({ speed: v })} />
          <Encoder label="Phase" value={f.phase} fmt={(v) => deg(v * 360)} onChange={(v) => upd({ phase: v })} />
          <Encoder label="Offset" value={f.offset} fmt={pct} onChange={(v) => upd({ offset: v })} />
          <Encoder label="Repeat" value={f.repeat} min={1} max={16} fmt={(v) => `${Math.round(v)}`} onChange={(v) => upd({ repeat: Math.round(v) })} />
          <div className="seg"><Btn on={f.direction === 1} onClick={() => upd({ direction: 1 })}>Forward</Btn><Btn on={f.direction === -1} onClick={() => upd({ direction: -1 })}>Reverse</Btn></div>
        </> : <p className="muted">Add or pick an effect.</p>}
      </div>
    </div>
  );
}

/* ───────────── Zones: list + geometry + mesh ───────────── */
const GEO: [keyof ZoneGeometry, string, number, number][] = [
  ["sizeX", "Size X", 0, 2], ["sizeY", "Size Y", 0, 2], ["posX", "Position X", -1, 1], ["posY", "Position Y", -1, 1], ["rotation", "Rotation", -180, 180],
  ["linX", "X Linearity", -1, 1], ["linY", "Y Linearity", -1, 1], ["symX", "X Symmetry", -1, 1], ["symY", "Y Symmetry", -1, 1], ["symOffset", "Sym Offset", -1, 1],
  ["keystoneX", "Keystone X", -1, 1], ["keystoneY", "Keystone Y", -1, 1], ["pincushion", "Pincushion", -1, 1], ["pinOffset", "Pin Offset", -1, 1],
  ["bow", "Bow", -1, 1], ["bowOffset", "Bow Offset", -1, 1], ["shear", "Shear", -1, 1],
];

function warp(g: ZoneGeometry, p: Vec2): Vec2 {
  let { x, y } = p;
  x = x + g.linX * (x * x * x - x) * 0.5; y = y + g.linY * (y * y * y - y) * 0.5;
  x *= g.sizeX * (1 + g.keystoneY * y * 0.3); y *= g.sizeY * (1 + g.keystoneX * x * 0.3);
  x += g.pincushion * x * (y * y) * 0.3 + g.symX * y * 0.15; y += g.pincushion * y * (x * x) * 0.3 + g.symY * x * 0.15;
  y += g.bow * (1 - x * x) * 0.3 + g.bowOffset * 0.1; x += g.shear * y * 0.4;
  const a = (g.rotation * Math.PI) / 180;
  return { x: x * Math.cos(a) - y * Math.sin(a) + g.posX, y: x * Math.sin(a) + y * Math.cos(a) + g.posY };
}

// Renders BEYOND's actual free-form Mesh node coordinates, not Studio's
// simplified local warp/mesh approximation. Native nodes use signed 16-bit XY.
function NativeMeshPreview({ mesh, onPoint, onPoints, onSelect, selected, large }: {
  mesh: { cols: number; rows: number; points: Vec2[] };
  onPoint?: (index: number, point: Vec2) => void;
  onPoints?: (changes: { index: number; point: Vec2 }[]) => void;
  onSelect?: (index: number) => void;
  selected?: number;
  large?: boolean;
}) {
  const { cols, rows } = mesh;
  const svg = useRef<SVGSVGElement>(null);
  const pointer = useRef<{ id: number; indices: number[]; start: Vec2; bases: Vec2[]; single: boolean } | null>(null);
  const pending = useRef<{ index: number; point: Vec2 }[]>([]);
  const [draft, setDraft] = useState<Record<number, Vec2>>({});
  if (cols < 2 || rows < 2 || mesh.points.length !== cols * rows) return null;
  const points = mesh.points.map((p, index) => draft[index] ?? p);
  // SVG CTM respects preserveAspectRatio, unlike width/height calculations:
  // the iPad canvas does not need to be a square for precise pointer input.
  const normalized = (e: PointerEvent<SVGSVGElement>): Vec2 => {
    const element = svg.current!;
    const origin = element.createSVGPoint();
    origin.x = e.clientX;
    origin.y = e.clientY;
    const local = origin.matrixTransform(element.getScreenCTM()!.inverse());
    return { x: local.x * 32767, y: -local.y * 32767 };
  };
  const lines = [
    ...Array.from({ length: rows }, (_, r) =>
      Array.from({ length: cols }, (_, c) => r * cols + c)),
    ...Array.from({ length: cols }, (_, c) =>
      Array.from({ length: rows }, (_, r) => r * cols + c)),
  ];
  const toString = (i: number) => String(points[i].x / 32767) + "," + String(-points[i].y / 32767);
  const down = (e: PointerEvent<SVGSVGElement>) => {
    if (!onPoint && !onPoints) return;
    const element = e.target as Element;
    const node = element.getAttribute("data-native-node");
    const line = element.getAttribute("data-native-line");
    const index = node !== null ? Number(node) : -1;
    const lineIndex = line !== null ? Number(line) : -1;
    const indices = Number.isInteger(index) && index >= 0 && index < points.length
      ? [index] : lines[lineIndex] ?? [];
    if (!indices.length) return;
    e.preventDefault();
    pointer.current = {
      id: e.pointerId, indices, start: normalized(e),
      bases: indices.map((i) => ({ ...mesh.points[i] })), single: index >= 0,
    };
    pending.current = [];
    onSelect?.(indices[0]);
    e.currentTarget.setPointerCapture(e.pointerId);
  };
  const move = (e: PointerEvent<SVGSVGElement>) => {
    const active = pointer.current;
    if (!active || active.id !== e.pointerId) return;
    const current = normalized(e);
    const clampNative = (value: number) => Math.max(-32767, Math.min(32768, value));
    const delta = { x: current.x - active.start.x, y: current.y - active.start.y };
    const changes = active.indices.map((index, i) => ({
      index,
      point: active.single
        ? { x: clampNative(current.x), y: clampNative(current.y) }
        : { x: clampNative(active.bases[i].x + delta.x), y: clampNative(active.bases[i].y + delta.y) },
    }));
    pending.current = changes;
    setDraft(Object.fromEntries(changes.map((p) => [p.index, p.point])));
  };
  const up = (e: PointerEvent<SVGSVGElement>) => {
    const active = pointer.current;
    if (!active || active.id !== e.pointerId) return;
    pointer.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId))
      e.currentTarget.releasePointerCapture(e.pointerId);
    const changed = pending.current.filter(({ index, point }) =>
      Math.abs(point.x - mesh.points[index].x) > .01
      || Math.abs(point.y - mesh.points[index].y) > .01);
    pending.current = [];
    setDraft({});
    if (e.type !== "pointercancel" && changed.length) {
      if (onPoints) onPoints(changed);
      else for (const { index, point } of changed) onPoint?.(index, point);
    }
  };
  return <svg ref={svg} viewBox="-1.15 -1.15 2.3 2.3"
    onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}
    className={"native-mesh-svg" + (large ? " large" : "")}
    style={{
      display: "block", width: "100%", maxWidth: large ? 540 : 340,
      height: large ? "100%" : undefined,
      margin: "auto", background: "#080d17", border: "1px solid #384b59",
      borderRadius: 6, touchAction: onPoint || onPoints ? "none" : undefined,
    }} aria-label={"BEYOND original " + cols + " by " + rows + " mesh"}>
    <rect x="-1" y="-1" width="2" height="2" fill="none"
      stroke="#4f687a" strokeDasharray=".045,.045" strokeWidth=".008" pointerEvents="none"/>
    {lines.map((indices, i) => <polyline key={i}
      points={indices.map(toString).join(" ")}
      fill="none" stroke="#47b5bf" strokeWidth=".013" opacity=".85" pointerEvents="none"/>)}
    {(onPoint || onPoints) && lines.map((indices, i) => <polyline key={"hit-"+i}
      data-native-line={i} points={indices.map(toString).join(" ")}
      fill="none" stroke="transparent" strokeWidth=".115"
      pointerEvents="stroke" style={{ cursor: "move" }}/>)}
    {points.map((pt, i) => <React.Fragment key={i}>
      <circle cx={pt.x / 32767} cy={-pt.y / 32767}
        r={selected === i ? .05 : .034} fill={selected === i ? "#ffffff" : "#b6fcf1"}
        stroke={selected === i ? "#47b5bf" : "none"} strokeWidth=".012"
        pointerEvents="none"/>
      {(onPoint || onPoints) && <circle data-native-node={i}
        cx={pt.x / 32767} cy={-pt.y / 32767}
        r=".115" fill="transparent" style={{ cursor: "grab" }}/>}
    </React.Fragment>)}
  </svg>;
}

function NativeMeshEditor({ mesh, zone, send }: {
  mesh?: { cols: number; rows: number; points: Vec2[] };
  zone: number;
  send: (cmd: Command) => void;
}) {
  const [selection, setSelection] = useState(0);
  if (!mesh) return <div className="mesh"><Btn onClick={() =>
    send({ t: "queryZoneMeshNodes", zone })}>Read original BEYOND Mesh</Btn></div>;
  const idx = Math.min(selection, mesh.points.length - 1);
  const point = mesh.points[idx];
  const write = (index: number, next: Vec2) => send({
    t: "setZoneMeshNode", zone, col: index % mesh.cols,
    row: Math.floor(index / mesh.cols), x: next.x, y: next.y,
  });
  return <div className="mesh native-mesh-editor">
    <div className="tool-title">BEYOND Original Free-form Mesh · {mesh.cols} × {mesh.rows}</div>
    <div className="seg">
      {([2, 3, 5, 9] as const).map(size =>
        <Btn key={size} on={mesh.cols === size && mesh.rows === size}
          onClick={() => send({ t: "setZoneMeshGridSize", zone, size })}>
          {size}×{size}
        </Btn>
      )}
    </div>
    <div className="native-mesh-canvas">
      <NativeMeshPreview mesh={mesh} large selected={idx}
        onSelect={setSelection} onPoint={write}
        onPoints={(changes) => send({ t: "setZoneMeshNodes", zone, edits: changes.map(({ index, point }) => ({
          col: index % mesh.cols, row: Math.floor(index / mesh.cols),
          x: point.x, y: point.y,
        })) })} />
    </div>
    <div className="mesh-ctrls">
      <div className="tool-title">
        Node ({idx % mesh.cols + 1}, {Math.floor(idx / mesh.cols) + 1})
      </div>
      <div className="seg">
        {(["x", "y"] as const).map(axis => <label key={axis} className="muted">
          {axis.toUpperCase()} (%)
          <input key={String(zone) + "-" + idx + "-" + axis + "-" + point[axis].toFixed(3)}
            type="number" step="any" style={{ display: "block", width: 116 }}
            defaultValue={(point[axis] / 32767 * 100).toFixed(3)}
            onKeyDown={e => { if (e.key === "Enter") e.currentTarget.blur(); }}
            onBlur={e => {
              const next = e.currentTarget.valueAsNumber * 327.67;
              e.currentTarget.value = (point[axis] / 32767 * 100).toFixed(3);
              if (Number.isFinite(next) && Math.abs(next - point[axis]) > .01)
                write(idx, { ...point, [axis]: next });
            }} />
        </label>)}
      </div>
      <div className="nudge">
        <span/><Btn onClick={() => write(idx, { ...point, y: point.y + 81.9175 })}>▲</Btn><span/>
        <Btn onClick={() => write(idx, { ...point, x: point.x - 81.9175 })}>◀</Btn>
        <Btn onClick={() => send({ t: "queryZoneMeshNodes", zone })}>Read BEYOND</Btn>
        <Btn onClick={() => write(idx, { ...point, x: point.x + 81.9175 })}>▶</Btn>
        <span/><Btn onClick={() => write(idx, { ...point, y: point.y - 81.9175 })}>▼</Btn><span/>
      </div>
      <p className="muted">Drag a point or any grid line to edit the actual BEYOND Mesh.
        Release to write the point and read its actual position back.</p>
    </div>
  </div>;
}

// Native UGC calibration has percent-style BEYOND values, NOT the old
// normalized Studio 0..1 geometry. Keep the original backend as the source
// of truth and commit one native write on finger release.
const UGC_BANKS: { label: string; fields: NativeUgcField[] }[] = [
  { label: "Size / Position", fields: ["SizeX", "SizeY", "PositionX", "PositionY", "RotationZ"] },
  { label: "Linearity / Symmetry", fields: ["LinearityX", "LinearityY", "SymmetryX", "SymmetryY", "SymmetryOffsetX", "SymmetryOffsetY"] },
  { label: "Keystone / Pin", fields: ["KeystoneX", "KeystoneY", "PincussionX", "PincussionY", "PincussionOffsetX", "PincussionOffsetY"] },
  { label: "Bow / Shear", fields: ["BowX", "BowY", "BowOffsetX", "BowOffsetY", "ShearX", "ShearY"] },
];

function NativeUgcControl({ field, value, send }: {
  field: NativeUgcField; value: number;
  send: (value: number) => void;
}) {
  const ref = useRef<{ pointerId: number; origin: number; x: number } | null>(null);
  const [draft, setDraft] = useState<number | null>(null);
  const draftRef = useRef<number | null>(null);
  const shown = draft ?? value;
  const step = field.startsWith("Size") || field.startsWith("Position") ? 1 : .25;
  const commit = (n: number) => {
    draftRef.current = null;
    setDraft(null);
    if (Number.isFinite(n) && Math.abs(n - value) > .00001) send(n);
  };
  return <div className="native-ugc-control">
    <div className="native-ugc-label">{field.replace(/([a-z])([A-Z])/g,"$1 $2")}</div>
    <div className="native-ugc-actions">
      <button type="button" onClick={() => commit(value - step)}>−</button>
      <div className="native-ugc-drag"
        onPointerDown={e => {
          if (e.pointerType === "mouse" && e.button !== 0) return;
          e.preventDefault();
          ref.current = { pointerId: e.pointerId, origin: value, x: e.clientX };
          e.currentTarget.setPointerCapture(e.pointerId);
          draftRef.current = value;
          setDraft(value);
        }}
        onPointerMove={e => {
          const active = ref.current;
          if (active?.pointerId !== e.pointerId) return;
          const precision = e.shiftKey ? .1 : 1;
          const next = Math.round((active.origin + (e.clientX - active.x) * step * .3 * precision) * 1000) / 1000;
          draftRef.current = next;
          setDraft(next);
        }}
        onPointerUp={e => {
          if (ref.current?.pointerId !== e.pointerId) return;
          ref.current = null;
          commit(draftRef.current ?? value);
        }}
        onPointerCancel={() => { ref.current = null; draftRef.current = null; setDraft(null); }}
        title="拖曳調整，放手後寫入 BEYOND 原生 UGC">
        {shown.toFixed(2)}
      </div>
      <button type="button" onClick={() => commit(value + step)}>+</button>
    </div>
    <input type="number" step="any" key={field + ":" + value.toFixed(5)}
      defaultValue={value.toFixed(3)}
      onKeyDown={e => { if (e.key === "Enter") e.currentTarget.blur(); }}
      onBlur={e => {
        const number = e.currentTarget.valueAsNumber;
        if (Number.isFinite(number)) commit(number);
      }} aria-label={field + " 原生數值輸入"} />
  </div>;
}

function NativeUgcEditor({ z, send, showAdvanced, toggleAdvanced }: {
  z: StudioState["zones"][number]; send: (c: Command) => void;
  showAdvanced: boolean; toggleAdvanced: () => void;
}) {
  const [bank, setBank] = useState(0);
  const selected = UGC_BANKS[bank];
  return <div className="native-ugc-editor">
    <div className="native-ugc-heading">
      <b>BEYOND 原生幾何校正 · Zone {z.id}</b>
      <div className="seg">
        <Btn onClick={() => send({ t: "queryZoneUgc", zone: z.id })}>重讀原廠</Btn>
        <Btn on={showAdvanced} onClick={toggleAdvanced}>{showAdvanced ? "收合詳細" : "詳細設定"}</Btn>
      </div>
    </div>
    {z.nativeMeshGrid
      ? <div className="native-ugc-mesh"><NativeMeshPreview mesh={z.nativeMeshGrid} /></div>
      : <div className="native-ugc-mesh muted">讀取 BEYOND 原生 Mesh...</div>}
    <div className="native-ugc-right">
      <div className="native-ugc-banks">
        {UGC_BANKS.map((group, i) =>
          <Btn key={group.label} on={bank === i} onClick={() => setBank(i)}>{group.label}</Btn>)}
      </div>
      {z.nativeUgc ? <div className="native-ugc-values">
        {selected.fields.map(field => {
          const val = z.nativeUgc?.[field];
          return typeof val === "number"
            ? <NativeUgcControl key={z.id + ":" + field} field={field} value={val}
                send={(value) => send({ t: "setZoneUgc", zone: z.id, field, value })}/>
            : <span key={field} className="muted">{field}：等候原生值</span>;
        })}
      </div> : <div className="muted">尚未收到 BEYOND UGC 原生回覆</div>}
      <span className="muted">數值為原廠 UGC 校正，不是 Zone Live Offset。點線圖是原始 Mesh 節點，非最終光學輸出。</span>
    </div>
  </div>;
}

export function ZonePage({ s, send, be }: P) {
  const [zid, setZid] = useState(1);
  const [tab, setTab] = useState<"geometry" | "mesh">("geometry");
  const [gbank, setGbank] = useState(0);
  const [showAdvanced, setShowAdvanced] = useState(false);
  // Show original Mesh nodes automatically on zone selection instead of
  // requiring a separate read click before the native preview is usable.
  useEffect(() => {
    if (be.name === "Windows / BEYOND native" && s.connected) {
      be.send({ t: "queryZoneMeshNodes", zone: zid });
      be.send({ t: "queryZoneUgc", zone: zid });
    }
  }, [be, zid, s.connected]);
  const z = s.zones.find((x) => x.id === zid)!;
  const projs = s.projectors.filter((p) => z.projectorIds.includes(p.id));
  const users = s.lasers.filter((l) => l.zoneIds.includes(z.id));
  const per = 6;
  return (
    <div className="zone-page">
      <div className="zone-list">
        {s.zones.map((x) => {
          const ps = s.projectors.filter((q) => x.projectorIds.includes(q.id));
          const allOnline = ps.length > 0 && ps.every((q) => q.online);
          return (
            <button key={x.id} className={`zone-row ${x.id === zid ? "on" : ""} ${x.enabled ? "" : "disabled"}`} onClick={() => setZid(x.id)}>
              <b>{x.id}</b><span>{x.name}<small>{ps.length ? ps.map((q) => q.name).join(" + ") : "no projector"}</small></span>
              <i className={`sled ${allOnline ? (x.enabled && s.safety.outputEnabled ? "out" : "ok") : "bad"}`} />
            </button>
          );
        })}
      </div>
      <div className="zone-main">
        <div className="stage-tools">
          <Tabs items={[["geometry", "Geometry"], ["mesh", "Mesh"]] as const} value={tab} onChange={setTab} big />
          <div className="seg">
            <Btn on={z.enabled} onClick={() => send({ t: "setZone", zone: zid, patch: { enabled: !z.enabled } })}>{z.enabled ? "Zone Enabled" : "Zone Disabled"}</Btn>
          </div>
          <CapBadge cap={cap(be, tab === "mesh" ? "zoneMesh" : "zoneGeometry")} />
        </div>
        {tab === "mesh" && be.name === "Windows / BEYOND native"
          ? <NativeMeshEditor key={zid} mesh={z.nativeMeshGrid} zone={zid} send={send} />
          : <>
        <div className="routing-edit">
          <span className="re-label">Output to</span>
          {s.projectors.map((p) => (
            <Btn key={p.id} on={z.projectorIds.includes(p.id)} title={p.online ? "online" : "offline"}
              onClick={() => send({ t: "setZoneRouting", zone: zid,
                projectorIds: be.name === "Windows / BEYOND native"
                  ? [p.id]
                  : z.projectorIds.includes(p.id) ? z.projectorIds.filter((x) => x !== p.id) : [...z.projectorIds, p.id] })}>
              {p.online ? "" : "⚠ "}{p.name}
            </Btn>
          ))}
        </div>
        {be.name === "Windows / BEYOND native" && (
          <div className="routing-edit">
            <span className="re-label">Also to zones</span>
            <Btn onClick={() => send({ t: "queryZoneDistribution", zone: zid })}>Read BEYOND</Btn>
            {s.zones.filter((other) => other.id !== zid).map((other) => (
              <Btn key={other.id} on={z.alsoToZoneNames?.includes(other.name) ?? false}
                onClick={() => send({ t: "setZoneDistribution", zone: zid,
                  destination: other.name, enabled: !(z.alsoToZoneNames?.includes(other.name) ?? false) })}>
                {other.name}
              </Btn>
            ))}
            {z.alsoToZoneNames?.filter((name) => !s.zones.some((other) => other.name === name))
              .map((name) => <span key={name} className="tag">Also to: {name}</span>)}
            {z.alsoToZoneNames === undefined && <span className="muted">Not read yet</span>}
          </div>
        )}
        <div className="routing-edit">
          <span className="re-label">{be.name === "Windows / BEYOND native" ? "Studio Laser Mapping" : "Played by"}</span>
          {s.lasers.map((l) => (
            <Btn key={l.id} on={l.zoneIds.includes(zid)}
              onClick={() => send({ t: "setLaserZones", laser: l.id, zoneIds: l.zoneIds.includes(zid) ? l.zoneIds.filter((x) => x !== zid) : [...l.zoneIds, zid] })}>
              {l.name}
            </Btn>
          ))}
          {!users.length && <span className="tag">No laser uses this zone</span>}
          {projs.some((p) => !p.online) && <span className="tag warn-tag">Some output projectors are offline</span>}
        </div>
        {be.name === "Windows / BEYOND native" && tab === "geometry" &&
          <NativeUgcEditor z={z} send={send} showAdvanced={showAdvanced}
            toggleAdvanced={() => setShowAdvanced(v => !v)} />}
        {be.name === "Windows / BEYOND native" && showAdvanced && <div className="panel">
          <div className="tool-title">BEYOND native Geometric Correction</div>
          <Btn onClick={() => send({ t: "queryZoneGeometry", zone: zid })}>Read native correction</Btn>
          <Btn onClick={() => send({ t: "queryZoneUgc", zone: zid })}>Read native UGC + Mesh</Btn>
          <Btn onClick={() => send({ t: "queryZoneMeshNodes", zone: zid })}>
            Read full original Mesh nodes
          </Btn>
          {tab === "geometry" && z.nativeMeshGrid && <>
            <div className="muted" style={{ marginTop: 8 }}>
              Original Free-form Mesh: {z.nativeMeshGrid.cols} × {z.nativeMeshGrid.rows},
              {" "}{z.nativeMeshGrid.points.length} actual native nodes
            </div>
            <NativeMeshPreview mesh={z.nativeMeshGrid} />
            <div style={{ overflow: "auto", maxHeight: 300, marginTop: 6 }}>
              <div style={{ display: "grid", gap: 4,
                  gridTemplateColumns: "repeat(" + z.nativeMeshGrid.cols + ", minmax(90px, 1fr))",
                  width: "max-content" }}>
                {z.nativeMeshGrid.points.map((p, i) => (
                  <div className="muted" key={i} style={{ padding: 4, border: "1px solid #555" }}>
                    ({i % z.nativeMeshGrid!.cols},{Math.floor(i / z.nativeMeshGrid!.cols)})
                    <div>{(p.x / 32767 * 100).toFixed(2)}%, {(p.y / 32767 * 100).toFixed(2)}%</div>
                  </div>
                ))}
              </div>
            </div>
          </>}

          {z.nativeMeshCorners && <div style={{ marginTop: 8 }}>
            <div className="muted">Original Mesh corners · native BEYOND values (%)</div>
            <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(115px, 1fr))", gap: 6, marginTop: 6 }}>
              {(["ax", "ay", "bx", "by", "cx", "cy", "dx", "dy"] as const).map((field) => {
                const current = z.nativeMeshCorners?.[field];
                return <label className="muted" key={field}>
                  {field.toUpperCase()}
                  <input key={zid + "-" + field + "-" + current?.toFixed(4)}
                    type="number" step="any"
                    style={{ display: "block", width: "100%", marginTop: 3 }}
                    defaultValue={current?.toFixed(4) ?? ""}
                    onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }}
                    onBlur={(e) => {
                      if (current === undefined) return;
                      const next = e.currentTarget.valueAsNumber;
                      e.currentTarget.value = current.toFixed(4);
                      if (Number.isFinite(next) && Math.abs(next - current) > 0.0001) {
                        send({ t: "setZoneMeshCorner", zone: zid, field, value: next });
                      }
                    }} />
                </label>;
              })}
            </div>
          </div>}
          {z.nativeUgc && <div style={{ display: "grid",
              gridTemplateColumns: "repeat(auto-fit, minmax(145px, 1fr))", gap: 6, marginTop: 8 }}>
            {NATIVE_UGC_FIELDS.map((field) => {
              const current = z.nativeUgc?.[field];
              return <label className="muted" key={field}>
                {field}
                <input key={field + "-" + current?.toFixed(3)} type="number"
                  step="any" style={{ display: "block", width: "100%", marginTop: 3 }}
                  defaultValue={current?.toFixed(3) ?? ""}
                  onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }}
                  onBlur={(e) => {
                    const next = e.currentTarget.valueAsNumber;
                    if (current === undefined) return;
                    // Keep the native value visible until BEYOND confirms the write.
                    e.currentTarget.value = current.toFixed(3);
                    if (Number.isFinite(next) && Math.abs(next - current) > 0.0001) {
                      send({ t: "setZoneUgc", zone: zid, field, value: next });
                    }
                  }} />
              </label>;
            })}
          </div>}
          {z.nativeGeometry && <>
            <div className="muted">Calculation order: {z.nativeGeometry.ugcFirst
              ? "UGC first" : "Free-form Mesh first"}</div>
            <div className="muted">Selected correction: {z.nativeGeometry.correctionType}</div>
          </>}
        </div>}
        {be.name === "Windows / BEYOND native" && showAdvanced && <div className="panel">
          <div className="tool-title">BEYOND native Beam Attenuation Map</div>
          <Btn onClick={() => send({ t: "queryZoneBam", zone: zid })}>Read native BAM</Btn>
          {z.nativeBam && <>
            <div className="muted">Native BAM: {z.nativeBam.enabled === null ? "State unavailable" : z.nativeBam.enabled ? "Enabled" : "Disabled"}</div>
            <div className="muted">Cursor: {z.nativeBam.cursorEnabled === null ? "Unknown" : z.nativeBam.cursorEnabled ? "Enabled" : "Disabled"} · Apply BAM: {z.nativeBam.applyToCursor === null ? "Unknown" : z.nativeBam.applyToCursor ? "Yes" : "No"}</div>
            <div className="muted">Operation order: {z.nativeBam.bamAfterGeometry
              ? "BAM after geometric correction" : "Geometric correction after BAM"}</div>
          </>}
        </div>}
        {z.nativeReadback && (be.name !== "Windows / BEYOND native" || showAdvanced) && <div className="panel">
          <div className="tool-title">BEYOND Zone Object Tree · readback</div>
          <div className="muted">Size X / Y: {z.nativeReadback.sizeX ?? "—"} / {z.nativeReadback.sizeY ?? "—"}</div>
          <div className="muted">Position X / Y: {z.nativeReadback.positionX ?? "—"} / {z.nativeReadback.positionY ?? "—"}</div>
          <div className="muted">Brightness: {z.nativeReadback.brightness ?? "—"}</div>
        </div>}
        {tab === "geometry" && be.name !== "Windows / BEYOND native" ? (
          <div className="zone-geo">
            <svg viewBox="-1.6 -1.3 3.2 2.6" className="zone-preview">
              <rect x="-1" y="-1" width="2" height="2" className="frame-bounds" />
              {Array.from({ length: 9 }, (_, i) => -1 + i * 0.25).map((t) => (
                <React.Fragment key={t}>
                  <polyline className="zone-grid" points={Array.from({ length: 21 }, (_, k) => { const p = warp(z.geometry, { x: -1 + k * 0.1, y: t }); return `${p.x},${-p.y}`; }).join(" ")} />
                  <polyline className="zone-grid" points={Array.from({ length: 21 }, (_, k) => { const p = warp(z.geometry, { x: t, y: -1 + k * 0.1 }); return `${p.x},${-p.y}`; }).join(" ")} />
                </React.Fragment>
              ))}
            </svg>
            <div className="geo-ctrls">
              <div className="seg">
                {Array.from({ length: Math.ceil(GEO.length / per) }, (_, i) => <Btn key={i} on={gbank === i} onClick={() => setGbank(i)}>{["Size · Pos · Rot", "Linearity · Sym · Keystone", "Pincushion · Bow · Shear"][i]}</Btn>)}
                <Btn kind="warn" onClick={() => send({ t: "setZoneGeometry", zone: zid, key: "reset", value: 0 })}>Reset</Btn>
              </div>
              <div className="encoders">
                {GEO.slice(gbank * per, gbank * per + per).map(([k, l, min, max]) => (
                  <Encoder key={k} label={l} value={z.geometry[k]} min={min} max={max} reset={k === "sizeX" || k === "sizeY" ? 1 : 0}
                    fmt={k === "rotation" ? deg : (v) => v.toFixed(3)} onChange={(v) => send({ t: "setZoneGeometry", zone: zid, key: k, value: v })} />
                ))}
              </div>
            </div>
          </div>
        ) : tab === "mesh" && be.name !== "Windows / BEYOND native"
          ? <MeshEditor key={zid} s={s} send={send} be={be} zone={zid} /> : null}
        </>}
      </div>
    </div>
  );
}

function MeshEditor({ s, send, zone }: P & { zone: number }) {
  const z = s.zones.find((x) => x.id === zone)!;
  const { cols, rows, points } = z.mesh;
  const svg = useRef<SVGSVGElement>(null);
  const [sel, setSel] = useState<number[]>([]);
  const hist = useRef<Vec2[][]>([]);
  const fut = useRef<Vec2[][]>([]);
  const clip = useRef<Vec2[] | null>(null);
  const drags = useRef(new Map<number, { idx: number; start: Vec2; base: Vec2[] }>());
  const set = (pts: Vec2[], c = cols, r = rows) => send({ t: "setZoneMesh", zone, points: pts, cols: c, rows: r });
  const snap = () => { hist.current.push(points); fut.current = []; };
  const norm = (e: { clientX: number; clientY: number }): Vec2 => {
    const r = svg.current!.getBoundingClientRect();
    return { x: ((e.clientX - r.left) / r.width) * 2.8 - 1.4, y: 1.4 - ((e.clientY - r.top) / r.height) * 2.8 };
  };
  const down = (e: PointerEvent<SVGSVGElement>) => {
    const h = (e.target as Element).getAttribute("data-pt");
    if (h === null) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const idx = Number(h);
    const ns = sel.includes(idx) ? sel : e.shiftKey ? [...sel, idx] : [idx];
    setSel(ns);
    snap();
    drags.current.set(e.pointerId, { idx, start: norm(e), base: points });
  };
  const move = (e: PointerEvent<SVGSVGElement>) => {
    const d = drags.current.get(e.pointerId);
    if (!d) return;
    const p = norm(e);
    const k = e.shiftKey ? 0.15 : 1; // fine
    const dx = (p.x - d.start.x) * k, dy = (p.y - d.start.y) * k;
    // Multi-finger: each finger moves its own point; one finger moves the selection.
    const own = drags.current.size > 1 ? [d.idx] : sel.includes(d.idx) ? sel : [d.idx];
    set(points.map((q, i) => (own.includes(i) ? { x: d.base[i].x + dx, y: d.base[i].y + dy } : q)));
  };
  const up = (e: PointerEvent<SVGSVGElement>) => drags.current.delete(e.pointerId);
  const nudge = (dx: number, dy: number) => { if (!sel.length) return; snap(); set(points.map((q, i) => (sel.includes(i) ? { x: q.x + dx, y: q.y + dy } : q))); };
  const idx = (c: number, r: number) => r * cols + c;
  const lines: string[] = [];
  for (let r = 0; r < rows; r++) lines.push(Array.from({ length: cols }, (_, c) => { const p = points[idx(c, r)]; return `${p.x},${-p.y}`; }).join(" "));
  for (let c = 0; c < cols; c++) lines.push(Array.from({ length: rows }, (_, r) => { const p = points[idx(c, r)]; return `${p.x},${-p.y}`; }).join(" "));
  const F = 0.005;
  return (
    <div className="mesh">
      <svg ref={svg} viewBox="-1.4 -1.4 2.8 2.8" className="mesh-canvas" onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up}>
        <rect x="-1" y="-1" width="2" height="2" className="frame-bounds" />
        {lines.map((l, i) => <polyline key={i} points={l} className="mesh-line" />)}
        {points.map((p, i) => <circle key={i} data-pt={i} cx={p.x} cy={-p.y} r={0.075} className={`mesh-pt ${sel.includes(i) ? "on" : ""}`} />)}
        {cols === 2 && rows === 2 && ["BL", "BR", "TL", "TR"].map((t, i) => <text key={t} x={points[i].x} y={-points[i].y + (i < 2 ? -0.13 : 0.2)} className="mesh-lbl" textAnchor="middle">{t}</text>)}
      </svg>
      <div className="mesh-ctrls">
        <div className="seg">
          {[[2, 2], [3, 3], [5, 5], [9, 9]].map(([c, r]) => <Btn key={c} on={cols === c} onClick={() => { snap(); set([], c, r); setSel([]); }}>{c}×{r}</Btn>)}
        </div>
        <div className="seg">
          <Btn onClick={() => { const p = hist.current.pop(); if (p) { fut.current.push(points); set(p); } }}>Undo</Btn>
          <Btn onClick={() => { const p = fut.current.pop(); if (p) { hist.current.push(points); set(p); } }}>Redo</Btn>
          <Btn onClick={() => { clip.current = points; }}>Copy</Btn>
          <Btn onClick={() => { if (clip.current && clip.current.length === points.length) { snap(); set(clip.current); } }}>Paste</Btn>
          <Btn onClick={() => { snap(); set(points.map((_, i) => { const r = Math.floor(i / cols), c = i % cols; const m = points[idx(cols - 1 - c, r)]; return { x: -m.x, y: m.y }; })); }}>Mirror H</Btn>
          <Btn kind="warn" onClick={() => { snap(); set(gridMesh(cols, rows)); }}>Reset</Btn>
        </div>
        <div className="tool-title">Fine adjust {sel.length ? `(${sel.length} pt)` : "— select a point"}</div>
        <div className="nudge">
          <span /><Btn onClick={() => nudge(0, F)}>▲</Btn><span />
          <Btn onClick={() => nudge(-F, 0)}>◀</Btn><Btn onClick={() => setSel(points.map((_, i) => i))}>All</Btn><Btn onClick={() => nudge(F, 0)}>▶</Btn>
          <span /><Btn onClick={() => nudge(0, -F)}>▼</Btn><span />
        </div>
        {sel.length === 1 && <div className="muted">Point {sel[0] + 1}: X {points[sel[0]].x.toFixed(3)} · Y {points[sel[0]].y.toFixed(3)}</div>}
        <p className="muted">Drag points with fingers (several at once). Shift-drag on desktop = fine.</p>
      </div>
    </div>
  );
}

/* ───────────── Projectors ───────────── */
export function ProjectorPage({ s, send, be }: P) {
  const [pid, setPid] = useState(1);
  const p = s.projectors.find((x) => x.id === pid)!;
  const set = (patch: Partial<typeof p>) => send({ t: "setProjector", id: pid, patch });
  return (
    <div className="zone-page">
      <div className="zone-list">
        {s.projectors.map((x) => (
          <button key={x.id} className={`zone-row ${x.id === pid ? "on" : ""}`} onClick={() => setPid(x.id)}>
            <b>{x.id}</b><span>{x.name}<small>{x.serial}</small></span><i className={`sled ${x.online ? "ok" : "bad"}`} />
          </button>
        ))}
      </div>
      <div className="zone-main scroll">
        <div className="stage-tools">
          <div className="tool-title">{p.name} · {p.serial} · {p.online ? "Online" : "OFFLINE"}</div>
          {be.name === "Windows / BEYOND native"
            ? <span className="muted">{p.nativeReadback ? "Native feedback connected" : "Native feedback pending"}{p.online ? "" : " · hardware offline"}</span>
            : <CapBadge cap={cap(be, "projector")} />}
        </div>
        <div className="seg">
          {be.name === "Windows / BEYOND native"
            ? <span className="muted">原廠輸出狀態：{p.online ? "已連線" : "硬體未連線"} · Projector Enable 尚未有原生控制</span>
            : <Btn on={p.enabled} onClick={() => set({ enabled: !p.enabled })}>{p.enabled ? "Enabled" : "Disabled"}</Btn>}
          <Btn on={p.swapXY} onClick={() => set({ swapXY: !p.swapXY })}>Swap XY</Btn>
          <Btn on={p.invX} onClick={() => set({ invX: !p.invX })}>Invert X</Btn>
          <Btn on={p.invY} onClick={() => set({ invY: !p.invY })}>Invert Y</Btn>
        </div>
        <div className="encoders">
          <Encoder label="Size X" value={p.sizeX} max={1} fmt={pct} onChange={(v) => set({ sizeX: v })} />
          <Encoder label="Size Y" value={p.sizeY} max={1} fmt={pct} onChange={(v) => set({ sizeY: v })} />
          <Encoder label="Position X" value={p.posX} min={-1} max={1} reset={0} onChange={(v) => set({ posX: v })} />
          <Encoder label="Position Y" value={p.posY} min={-1} max={1} reset={0} onChange={(v) => set({ posY: v })} />
          <Encoder label="Scan rate" value={p.scanRate} min={5000} max={60000} fmt={(v) => `${Math.round(v / 1000)}k`} onChange={(v) => set({ scanRate: Math.round(v) })} />
        </div>
        <div className="tool-title">Color levels / shift
          {be.name === "Windows / BEYOND native"
            ? <span className="muted"> · Native RGB feedback{p.online ? "" : " · hardware offline"}</span>
            : <CapBadge cap={cap(be, "colorCalibration")} />}
        </div>
        <div className="sfaders">
          {(["r", "g", "b"] as const).map((c) => <Fader key={c} label={`${c.toUpperCase()} level`} color={{ r: "#e33", g: "#3c3", b: "#36f" }[c]} value={p.colorLevels[c]} onChange={(v) => set({ colorLevels: { ...p.colorLevels, [c]: v } })} />)}
          <Fader label="Color shift" min={-10} max={10} fmt={(v) => v.toFixed(1)} value={p.colorShiftScalar} onChange={(v) => set({ colorShiftScalar: v })} />
        </div>
        {p.nativeReadback && <div className="panel">
          <div className="tool-title">BEYOND native calibration · readback</div>
          <div className="muted">Pre / Post rotation: {p.nativeReadback.preRotation ?? "—"}° / {p.nativeReadback.postRotation ?? "—"}°</div>
          <div className="muted">Idle center X / Y: {p.nativeReadback.idleCenterOffsetX ?? "—"} / {p.nativeReadback.idleCenterOffsetY ?? "—"}</div>
          <div className="muted">Maximum PPS: {p.nativeReadback.maxSampleRate ?? "—"} · Minimum points: {p.nativeReadback.minimumPoints ?? "—"}</div>
          <div className="muted">Minimum RGB: {(["minRed", "minGreen", "minBlue"] as const).map((key) => p.nativeReadback?.[key] === undefined ? "—" : Math.round(p.nativeReadback[key]! * 100) + "%").join(" / ")}</div>
        </div>}
        <div className="tool-title">Output routing</div>
        <div className="routing">{s.zones.filter((z) => z.projectorIds.includes(pid)).map((z) => <span key={z.id} className="tag">Zone {z.id} → {p.name}</span>)}</div>
      </div>
    </div>
  );
}

/* ───────────── Safety ───────────── */
export function SafetyPage({ s, send, be }: P) {
  const sf = s.safety;
  return (
    <div className="safety">
      <div className="safety-big">
        <button className={`big-safety ${sf.outputEnabled ? "armed" : ""}`} onClick={() => send({ t: "setSafety", patch: { outputEnabled: !sf.outputEnabled } })}>
          Laser Output<b>{sf.outputEnabled ? "Enabled" : "Disabled"}</b>
        </button>
        <button className={`big-safety bo ${sf.blackout ? "armed" : ""}`} onClick={() => send({ t: "setSafety", patch: { blackout: !sf.blackout } })}>
          Blackout<b>TRIGGER</b>
        </button>
      </div>
      <div className="safety-cols">
        <div className="panel">
          <div className="tool-title">BAM / Audience <CapBadge cap={cap(be, "bam")} /></div>
          <div className="seg">
            <Btn on={sf.bam} kind="warn" onClick={() => send({ t: "setSafety", patch: { bam: !sf.bam } })}>Studio Image BAM {sf.bam ? "ON" : "OFF"}</Btn>
            <span className="muted" title="This hardware safety permission has no native setter in the current bridge">Audience scanning: 原廠安全設定尚未接通</span>
          </div>
          <div className="tool-title">Safe area / projection boundaries</div>
          <div className="encoders">
            {["Left", "Bottom", "Right", "Top"].map((l, i) => (
              <Encoder key={l} label={l} value={sf.safeArea[i]} min={-1} max={1} onChange={(v) => { const a = [...sf.safeArea] as typeof sf.safeArea; a[i] = v; send({ t: "setSafety", patch: { safeArea: a } }); }} />
            ))}
          </div>
        </div>
        <div className="panel">
          <div className="tool-title">Masks</div>
          {sf.masks.map((m) => (
            <div key={m.id} className="mask-row">
              <Btn on={m.enabled} onClick={() => send({ t: "setSafety", patch: { masks: sf.masks.map((x) => (x.id === m.id ? { ...x, enabled: !x.enabled } : x)) } })}>{m.enabled ? "ON" : "OFF"}</Btn>
              <span>{m.name}</span><small>{m.rect.map((v) => v.toFixed(2)).join(" / ")}</small>
            </div>
          ))}
          <Btn onClick={() => send({ t: "setSafety", patch: { masks: [...sf.masks, { id: sf.masks.length + 1, name: `Mask ${sf.masks.length + 1}`, enabled: true, rect: [-0.3, -0.3, 0.3, 0.3] }] } })}>+ Add mask</Btn>
          <MaskEditor s={s} send={send} />
        </div>
      </div>
      <BamEditor s={s} send={send} />
    </div>
  );
}

// Drag masks/safe area directly: drag inside to move, drag a corner handle to resize.
function MaskEditor({ s, send }: { s: StudioState; send: (c: Command) => void }) {
  const sf = s.safety;
  const svg = useRef<SVGSVGElement>(null);
  const drag = useRef<{ id: number | "safe"; mode: "move" | number; start: Vec2; rect: [number, number, number, number] } | null>(null);
  const norm = (e: { clientX: number; clientY: number }): Vec2 => {
    const r = svg.current!.getBoundingClientRect();
    return { x: ((e.clientX - r.left) / r.width) * 2.2 - 1.1, y: 1.1 - ((e.clientY - r.top) / r.height) * 2.2 };
  };
  const put = (id: number | "safe", rect: [number, number, number, number]) => {
    const r: [number, number, number, number] = [Math.min(rect[0], rect[2]), Math.min(rect[1], rect[3]), Math.max(rect[0], rect[2]), Math.max(rect[1], rect[3])];
    if (id === "safe") send({ t: "setSafety", patch: { safeArea: r } });
    else send({ t: "setSafety", patch: { masks: sf.masks.map((m) => (m.id === id ? { ...m, rect: r } : m)) } });
  };
  const down = (e: React.PointerEvent<SVGSVGElement>) => {
    const t = e.target as Element;
    const id = t.getAttribute("data-mask"), h = t.getAttribute("data-h");
    if (!id) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const key = id === "safe" ? "safe" : Number(id);
    const rect = key === "safe" ? sf.safeArea : sf.masks.find((m) => m.id === key)!.rect;
    drag.current = { id: key, mode: h === null ? "move" : Number(h), start: norm(e), rect: [...rect] as [number, number, number, number] };
  };
  const move = (e: React.PointerEvent<SVGSVGElement>) => {
    const d = drag.current; if (!d) return;
    const p = norm(e), dx = p.x - d.start.x, dy = p.y - d.start.y;
    const r = [...d.rect] as [number, number, number, number];
    if (d.mode === "move") { r[0] += dx; r[2] += dx; r[1] += dy; r[3] += dy; }
    else { const h = d.mode; if (h === 0 || h === 3) r[0] += dx; else r[2] += dx; if (h === 0 || h === 1) r[3] += dy; else r[1] += dy; }
    put(d.id, r);
  };
  const handles = (id: number | "safe", [x0, y0, x1, y1]: number[]) => [[x0, y1], [x1, y1], [x1, y0], [x0, y0]].map(([x, y], i) =>
    <rect key={i} data-mask={String(id)} data-h={i} x={x - 0.035} y={-y - 0.035} width="0.07" height="0.07" className="mask-handle" />);
  return (
    <div className="safety-preview">
      <svg ref={svg} viewBox="-1.1 -1.1 2.2 2.2" onPointerDown={down} onPointerMove={move} onPointerUp={() => { drag.current = null; }} onPointerCancel={() => { drag.current = null; }}>
        <rect x="-1" y="-1" width="2" height="2" className="frame-bounds" />
        <rect data-mask="safe" x={sf.safeArea[0]} y={-sf.safeArea[3]} width={sf.safeArea[2] - sf.safeArea[0]} height={sf.safeArea[3] - sf.safeArea[1]} className="stage-safe edit" />
        {handles("safe", sf.safeArea)}
        {sf.masks.filter((m) => m.enabled).map((m) => (
          <g key={m.id}>
            <rect data-mask={m.id} x={m.rect[0]} y={-m.rect[3]} width={m.rect[2] - m.rect[0]} height={m.rect[3] - m.rect[1]} className="stage-mask edit" />
            <text x={(m.rect[0] + m.rect[2]) / 2} y={-(m.rect[1] + m.rect[3]) / 2} className="mask-lbl" textAnchor="middle">{m.name}</text>
            {handles(m.id, m.rect)}
          </g>
        ))}
      </svg>
      <p className="muted">Drag a mask or the green safe area to move it; drag a corner to resize.</p>
    </div>
  );
}

// Beam Attenuation Map: paint cells per zone with a brush value (0% blocks, 100% full).
function BamEditor({ s, send }: { s: StudioState; send: (c: Command) => void }) {
  const [zid, setZid] = useState(1);
  const [brush, setBrush] = useState(0.3);
  const painting = useRef(false);
  const z = s.zones.find((x) => x.id === zid)!;
  const { cols, rows, cells } = z.bam;
  const paint = (i: number) => { if (cells[i] !== brush) { const n = cells.slice(); n[i] = brush; send({ t: "setZoneBam", zone: zid, cells: n }); } };
  return (
    <div className="panel bam">
      <div className="tool-title">Studio SDK Image BAM (not BEYOND's native Zone BAM)</div>
      <div className="seg">{s.zones.map((x) => <Btn key={x.id} on={x.id === zid} onClick={() => setZid(x.id)}>Zone {x.id}</Btn>)}</div>
      <div className="bam-body">
        <div className="bam-grid" style={{ gridTemplateColumns: `repeat(${cols}, 1fr)` }}
          onPointerUp={() => { painting.current = false; }} onPointerLeave={() => { painting.current = false; }}>
          {cells.map((v, i) => (
            <div key={i} className="bam-cell" style={{ background: `rgba(255,255,255,${v})` }}
              onPointerDown={(e) => { (e.currentTarget.parentElement as HTMLElement).releasePointerCapture?.(e.pointerId); painting.current = true; paint(i); }}
              onPointerEnter={() => painting.current && paint(i)}>
              <span>{Math.round(v * 100)}</span>
            </div>
          ))}
        </div>
        <div className="bam-tools">
          <div className="tool-title">Brush</div>
          {[0, 0.3, 0.6, 1].map((b) => <Btn key={b} on={brush === b} onClick={() => setBrush(b)}>{Math.round(b * 100)}%</Btn>)}
          <Btn kind="warn" onClick={() => send({ t: "setZoneBam", zone: zid, cells: cells.map(() => 1) })}>Reset</Btn>
          <span className="muted">{rows}×{cols} · audience rows at bottom</span>
        </div>
      </div>
    </div>
  );
}

/* ───────────── Live control (Master / Cue / Zone) ───────────── */
const MASTER: [keyof Master, string, number, number, ((v: number) => string)?][] = [
  ["brightness", "Brightness", 0, 1], ["size", "Size", 0, 2], ["posX", "Pos X", -1, 1, (v) => v.toFixed(2)], ["posY", "Pos Y", -1, 1, (v) => v.toFixed(2)],
  ["rotation", "Rotation", -180, 180, deg], ["hue", "Color", 0, 360, deg], ["animation", "Animation", 0, 2], ["speed", "Speed", 0, 4, (v) => `${v.toFixed(2)}×`],
];
export function LivePage({ s, send, be }: P) {
  const [tab, setTab] = useState<"master" | "cue" | "zone">("master");
  const running = s.cues.filter((c) => c.running);
  return (
    <div className="live">
      <div className="stage-tools">
        <Tabs items={[["master", "Master"], ["cue", "Cue"], ["zone", "Zone"]] as const} value={tab} onChange={setTab} big />
        <Btn on={s.paused} kind="warn" onClick={() => send({ t: "setPause", on: !s.paused })}>{s.paused ? "Paused" : "Pause"}</Btn>
        <CapBadge cap={cap(be, tab === "master" ? "liveMaster" : tab === "cue" ? "liveCue" : "liveZone")} />
      </div>
      {tab === "master" && (
        <div className="sfaders big">
          {MASTER.map(([k, l, min, max, fmt]) => <Fader key={k} label={l} value={s.master[k]} min={min} max={max} fmt={fmt} onChange={(v) => send({ t: "setLiveControl", key: k, value: v })} />)}
          <div className="xy-col"><XYPad x={s.master.posX} y={s.master.posY} label="Master Position" onChange={(x, y) => { send({ t: "setLiveControl", key: "posX", value: x }); send({ t: "setLiveControl", key: "posY", value: y }); }} /></div>
        </div>
      )}
      {tab === "cue" && (
        <div className="sfaders big">
          {running.length ? running.map((c) => (
            <Fader key={cueKey(c)} label={`${c.slot} ${c.name}`} color={c.color} value={c.transition / 10} onChange={() => {}} />
          )) : <p className="muted">No running cues. Start cues in the Cues page; each running cue gets its own live strip here.</p>}
        </div>
      )}
      {tab === "zone" && (
        <div className="sfaders big">
          {s.zones.map((z) => <Fader key={z.id} label={`Zone ${z.id}`} value={z.live.brightness} onChange={(v) => send({ t: "setZone", zone: z.id, patch: { live: { brightness: v } } })} />)}
        </div>
      )}
    </div>
  );
}

/* ───────────── Timeline + Timecode ───────────── */
export function TimelinePage({ s, send, be, compact }: P & { compact?: boolean }) {
  const tl = s.timeline;
  const [sel, setSel] = useState<number[]>([]);
  const area = useRef<HTMLDivElement>(null);
  const drag = useRef<{ id: number; mode: "move" | "trim"; x0: number; start: number; len: number } | null>(null);
  const setTl = (patch: Partial<typeof tl>) => send({ t: "setTimeline", patch });
  const sn = (t: number) => (tl.snap ? Math.round(t * 2) / 2 : t);
  const fromX = (clientX: number) => { const r = area.current!.getBoundingClientRect(); return (clientX - r.left + area.current!.scrollLeft - 120) / tl.zoom; };
  const tc = s.timecode;
  const fr = tc.frames + tc.offset;
  const f = Math.round(tc.fps);
  const tcStr = [Math.floor(fr / f / 3600), Math.floor(fr / f / 60) % 60, Math.floor(fr / f) % 60, fr % f].map((n) => String(n).padStart(2, "0")).join(":");
  return (
    <div className="timeline">
      <div className="stage-tools">
        <div className="seg">
          <Btn on={tl.playing} kind="go" onClick={() => setTl({ playing: !tl.playing })}>{tl.playing ? "❚❚ Pause" : "▶ Play"}</Btn>
          <Btn onClick={() => setTl({ playing: false, playhead: 0 })}>■ Stop</Btn>
          <Btn on={!!tl.loop} onClick={() => setTl({ loop: tl.loop ? null : [0, 16] })}>Loop</Btn>
          <Btn on={tl.snap} onClick={() => setTl({ snap: !tl.snap })}>Snap</Btn>
          <Btn onClick={() => setTl({ zoom: Math.max(10, tl.zoom / 1.4) })}>Zoom −</Btn>
          <Btn onClick={() => setTl({ zoom: Math.min(200, tl.zoom * 1.4) })}>Zoom +</Btn>
          <Btn onClick={() => setTl({ markers: [...tl.markers, { t: tl.playhead, name: `M${tl.markers.length + 1}` }] })}>+ Marker</Btn>
        </div>
        <div className="seg">
          <Btn disabled={!sel.length} onClick={() => { let id = Math.max(...tl.clips.map((c) => c.id)) + 1; setTl({ clips: [...tl.clips, ...tl.clips.filter((c) => sel.includes(c.id)).map((c) => ({ ...c, id: id++, start: c.start + c.length }))] }); }}>Duplicate</Btn>
          <Btn kind="danger" disabled={!sel.length} onClick={() => { setTl({ clips: tl.clips.filter((c) => !sel.includes(c.id)) }); setSel([]); }}>Delete</Btn>
        </div>
        <CapBadge cap={cap(be, "timeline")} />
      </div>
      <div className="tl-area" ref={area}>
        <div className="tl-inner" style={{ width: 120 + tl.length * tl.zoom }}>
          <div className="tl-ruler" onPointerDown={(e) => setTl({ playhead: Math.max(0, sn(fromX(e.clientX))) })}>
            {Array.from({ length: tl.length + 1 }, (_, t) => t % (tl.zoom < 25 ? 5 : 1) === 0 && <span key={t} style={{ left: 120 + t * tl.zoom }}>{t}s</span>)}
            {tl.markers.map((m) => <b key={m.name} className="tl-marker" style={{ left: 120 + m.t * tl.zoom }}>{m.name}</b>)}
          </div>
          {tl.loop && <div className="tl-loop" style={{ left: 120 + tl.loop[0] * tl.zoom, width: (tl.loop[1] - tl.loop[0]) * tl.zoom }} />}
          {tl.tracks.map((tr) => (
            <div key={tr.id} className={`tl-track kind-${tr.kind}`}
              onDoubleClick={(e) => { const t = sn(fromX(e.clientX)); setTl({ clips: [...tl.clips, { id: Math.max(0, ...tl.clips.map((c) => c.id)) + 1, track: tr.id, start: t, length: 4, label: tr.kind === "cue" ? "New Cue" : cap1(tr.kind) }] }); }}>
              <div className="tl-name">{tr.name}<small>{tr.kind}</small></div>
              {tl.clips.filter((c) => c.track === tr.id).map((c) => (
                <div key={c.id} className={`tl-clip ${sel.includes(c.id) ? "on" : ""}`} style={{ left: 120 + c.start * tl.zoom, width: c.length * tl.zoom }}
                  onPointerDown={(e) => {
                    e.stopPropagation(); e.currentTarget.setPointerCapture(e.pointerId);
                    setSel(e.shiftKey ? [...sel, c.id] : [c.id]);
                    const r = e.currentTarget.getBoundingClientRect();
                    drag.current = { id: c.id, mode: e.clientX > r.right - 16 ? "trim" : "move", x0: e.clientX, start: c.start, len: c.length };
                  }}
                  onPointerMove={(e) => {
                    const d = drag.current; if (!d || d.id !== c.id) return;
                    const dt = (e.clientX - d.x0) / tl.zoom;
                    setTl({ clips: tl.clips.map((x) => x.id !== c.id ? x : d.mode === "move" ? { ...x, start: Math.max(0, sn(d.start + dt)) } : { ...x, length: Math.max(0.5, sn(d.len + dt)) }) });
                  }}
                  onPointerUp={() => { drag.current = null; }}>
                  {c.label}<i className="trim" />
                </div>
              ))}
            </div>
          ))}
          <div className="tl-playhead" style={{ left: 120 + tl.playhead * tl.zoom }} />
        </div>
      </div>
      {!compact && (
        <div className="tc-bar">
          <span className={`tc-display ${tc.sync}`}>{tcStr}</span>
          <div className="seg">{(["internal", "LTC", "MTC", "ArtNet"] as const).map((src) => <Btn key={src} on={tc.source === src} onClick={() => send({ t: "setTimecode", patch: { source: src } })}>{src}</Btn>)}</div>
          <div className="seg">{([24, 25, 29.97, 30] as const).map((r) => <Btn key={r} on={tc.fps === r} onClick={() => send({ t: "setTimecode", patch: { fps: r } })}>{r}</Btn>)}</div>
          <Btn on={tc.running} kind="go" onClick={() => send({ t: "setTimecode", patch: { running: !tc.running } })}>{tc.running ? "TC Stop" : "TC Run"}</Btn>
          <Btn on={tc.follow} onClick={() => send({ t: "setTimecode", patch: { follow: !tc.follow } })}>Follow</Btn>
          <Encoder label="Offset (fr)" value={tc.offset} min={-300} max={300} reset={0} fmt={(v) => `${Math.round(v)}`} onChange={(v) => send({ t: "setTimecode", patch: { offset: Math.round(v) } })} />
          <Encoder label="Slot" value={tc.slot} min={1} max={8} fmt={(v) => `${Math.round(v)}`} onChange={(v) => send({ t: "setTimecode", patch: { slot: Math.round(v) } })} />
          <span className="tag">Sync: {cap1(tc.sync)}</span>
          <CapBadge cap={cap(be, "timecode")} />
        </div>
      )}
    </div>
  );
}

/* ───────────── Workspace / file ───────────── */
export function FilePage({ s, send, be }: P) {
  const [saveAs, setSaveAs] = useState(false);
  const w = s.workspace;
  const caps = Object.entries(be.capabilities);
  return (
    <div className="file">
      <div className="panel">
        <div className="tool-title">Studio Shows · Windows</div>
        <h2>{w.name}{w.dirty && <span className="mod"> ● modified</span>}</h2>
        <div className="muted">{w.path} · autosave {w.autosave}</div>
        <div className="seg">
          <Btn kind="store" onClick={() => send({ t: "saveWorkspace" })}>Save Studio</Btn>
          <Btn onClick={() => setSaveAs(true)}>Save As…</Btn>
        </div>
        <div className="tool-title">Recent</div>
        {w.recent.map((r) => <button key={r} className="zone-row" onClick={() => send({ t: "openWorkspace", name: r })}><span>{r}</span></button>)}
        <div className="tool-title">BEYOND Workspaces · Native</div>
        {w.activeNativePath && <>
          <div className="muted">Loaded in BEYOND: {w.activeNativePath}</div>
          <div className="seg">
            <Btn kind="store" onClick={() => send({ t: "saveNativeWorkspace" })}>Save BEYOND Workspace</Btn>
          </div>
        </>}
        {(w.nativeWorkspaces ?? []).map((name) => {
          const active = w.activeNativePath?.replaceAll("\\", "/").split("/").pop() === name;
          return <button key={name} className="zone-row"
            onClick={() => send({ t: "openNativeWorkspace", name })}>
            <span>{name}</span><span className="muted">{active ? "Active in BEYOND" : "Open in BEYOND"}</span>
          </button>;
        })}
        <div className="tool-title">Cue pages</div>
        <div className="routing">{w.pages.map((p, i) => <span key={p} className="tag">{i + 1} · {p}</span>)}</div>
      </div>
      <div className="panel">
        <div className="tool-title">Backend: {be.name}</div>
        <div className="cap-table">
          {caps.map(([f, c]) => <div key={f} className="cap-row"><span>{f}</span><span className={`cap cap-${c}`}>{c}</span></div>)}
        </div>
        <div className="tool-title">Engine log</div>
        <div className="log">{s.log.map((l, i) => <div key={i}>{l}</div>)}</div>
      </div>
      {saveAs && <NameDialog title="Save Studio show as" initial={w.name} onDone={(n) => { setSaveAs(false); if (n) send({ t: "saveWorkspace", as: n }); }} />}
    </div>
  );
}

/* ───────────── Status bar ───────────── */
export function StatusBar({ s, send, layout, setLayout }: P & { layout: string; setLayout: (l: "touch" | "desk") => void }) {
  const running = s.cues.filter((c) => c.running);
  const online = s.projectors.filter((p) => p.online).length;
  const tc = s.timecode;
  const fr = tc.frames + tc.offset, f = Math.round(tc.fps);
  return (
    <div className="statusbar">
      <span className="brand">BEYOND<b>STUDIO</b></span>
      <a className="mode-switch-studio" href="./live.html">LIVE 模式</a>
      <span className={`st ${s.connected ? "ok" : "bad"}`}>Engine {s.connected ? "online" : "offline"}</span>
      <span className={`st ${online === s.projectors.length ? "ok" : "warn"}`}>Projectors {online}/{s.projectors.length}</span>
      <span className="st">{s.connected ? "NET OK" : "NET OFF"}</span>
      <span className={`st tc ${tc.running ? "ok" : ""}`}>TC {String(Math.floor(fr / f / 60) % 60).padStart(2, "0")}:{String(Math.floor(fr / f) % 60).padStart(2, "0")}:{String(fr % f).padStart(2, "0")} {tc.source}</span>
      <span className="st ws">{s.workspace.name}{s.workspace.dirty ? " ●" : ""} · P{s.workspace.page}</span>
      <span className="st">SEL {s.selection.length ? s.selection.join(",") : "—"}</span>
      <span className="st stcue">{running.length ? `▶ ${running.map((c) => c.name).slice(0, 2).join(", ")}${running.length > 2 ? ` +${running.length - 2}` : ""}` : "No cue"}</span>
      <span className="spacer" />
      <button className="st layout" onClick={() => setLayout(layout === "touch" ? "desk" : "touch")}>{layout === "touch" ? "Touch" : "Desk"} ⇄</button>
      <button className={`st pause ${s.paused ? "on" : ""}`} onClick={() => send({ t: "setPause", on: !s.paused })}>Pause</button>
      <button className={`st bo ${s.safety.blackout ? "on" : ""}`} onClick={() => send({ t: "setSafety", patch: { blackout: !s.safety.blackout } })}>Blackout</button>
      <button className={`st out ${s.safety.outputEnabled ? "on" : ""}`} onClick={() => send({ t: "setSafety", patch: { outputEnabled: !s.safety.outputEnabled } })}>{s.safety.outputEnabled ? "Laser Enabled" : "Laser Disabled"}</button>
    </div>
  );
}
