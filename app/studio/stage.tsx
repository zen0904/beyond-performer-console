"use client";
// Stage view: front projection plane with every laser, its beam and aim point.
// Tap lasers to select, drag empty space to marquee, Aim tool moves the selection.
// Two fingers: pinch = spread/scale, twist = rotate around the selection centroid.
import React, { useRef, useState, type PointerEvent } from "react";
import type { Command } from "./backend";
import { hasLiveOffset, type StudioState, type Vec2 } from "./model";
import { Btn } from "./controls";

type Tool = "aim" | "select";
const W = 1000, H = 600;
const toSvg = (p: Vec2) => ({ x: (p.x + 1) * 500, y: (1 - p.y) * 260 + 20 });
const laserSvg = (i: number, n: number) => ({ x: 70 + (860 * i) / Math.max(1, n - 1), y: 560 });

export function StageView({ s, send, compact }: { s: StudioState; send: (c: Command) => void; compact?: boolean }) {
  const [tool, setTool] = useState<Tool>("aim");
  const [view, setView] = useState<"front" | "top">("front");
  const [marquee, setMarquee] = useState<[Vec2, Vec2] | null>(null);
  const svg = useRef<SVGSVGElement>(null);
  const ptrs = useRef(new Map<number, Vec2>());
  const gesture = useRef<{
    base: Record<number, Vec2>; c: Vec2; d0: number; a0: number;
    aimStart?: Vec2; aimPointer?: number; moved?: boolean;
  } | null>(null);
  const sel = s.selection;
  const selL = s.lasers.filter((l) => sel.includes(l.id));

  const norm = (e: { clientX: number; clientY: number }): Vec2 => {
    // Stage viewBox uses preserveAspectRatio=meet. DOM rect mapping is wrong
    // whenever a wide iPad panel letterboxes the native 1000x600 stage.
    const el = svg.current!;
    const matrix = el.getScreenCTM();
    if (matrix) {
      const point = new DOMPoint(e.clientX, e.clientY).matrixTransform(matrix.inverse());
      return { x: point.x / 500 - 1, y: 1 - (point.y - 20) / 260 };
    }
    const r = el.getBoundingClientRect();
    const sx = ((e.clientX - r.left) / r.width) * W, sy = ((e.clientY - r.top) / r.height) * H;
    return { x: sx / 500 - 1, y: 1 - (sy - 20) / 260 };
  };
  const basePos = () => Object.fromEntries(selL.map((l) => [l.id, { ...l.pos }]));
  const centroid = (b: Record<number, Vec2>) => {
    const v = Object.values(b);
    return { x: v.reduce((a, p) => a + p.x, 0) / (v.length || 1), y: v.reduce((a, p) => a + p.y, 0) / (v.length || 1) };
  };
  const pushPos = (pos: Record<number, Vec2>) => send({ t: "setPosition", ids: Object.keys(pos).map(Number), pos });

  const down = (e: PointerEvent<SVGSVGElement>) => {
    const target = e.target as Element;
    if (target.closest("[data-laser]")) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const p = norm(e);
    ptrs.current.set(e.pointerId, p);
    if (ptrs.current.size === 2 && sel.length) {
      const [a, b] = [...ptrs.current.values()];
      const base = basePos();
      gesture.current = { base, c: centroid(base), d0: Math.hypot(a.x - b.x, a.y - b.y), a0: Math.atan2(b.y - a.y, b.x - a.x) };
      setMarquee(null);
      return;
    }
    if (tool === "select" || !sel.length) { setMarquee([p, p]); return; }
    // A tap aims on release. Do NOT move the beams on pointer-down: the
    // second finger of a pinch would otherwise cause an unintended jump.
    const base = basePos();
    const c = centroid(base);
    gesture.current = { base, c, d0: 0, a0: 0, aimStart: p,
      aimPointer: e.pointerId, moved: false };
  };
  const move = (e: PointerEvent<SVGSVGElement>) => {
    if (!ptrs.current.has(e.pointerId)) return;
    const p = norm(e);
    ptrs.current.set(e.pointerId, p);
    const g = gesture.current;
    if (ptrs.current.size === 2 && g) {
      const [a, b] = [...ptrs.current.values()];
      const k = Math.hypot(a.x - b.x, a.y - b.y) / (g.d0 || 1);
      const da = Math.atan2(b.y - a.y, b.x - a.x) - g.a0;
      pushPos(Object.fromEntries(Object.entries(g.base).map(([id, q]) => {
        const dx = (q.x - g.c.x) * k, dy = (q.y - g.c.y) * k;
        return [id, { x: g.c.x + dx * Math.cos(da) - dy * Math.sin(da), y: g.c.y + dx * Math.sin(da) + dy * Math.cos(da) }];
      })));
      return;
    }
    if (marquee) { setMarquee([marquee[0], p]); return; }
    if (g?.aimStart && g.aimPointer === e.pointerId && ptrs.current.size === 1) {
      if (!g.moved && Math.hypot(p.x - g.aimStart.x, p.y - g.aimStart.y) < 0.015) return;
      g.moved = true;
      pushPos(Object.fromEntries(Object.entries(g.base).map(([id, q]) =>
        [id, { x: q.x - g.c.x + p.x, y: q.y - g.c.y + p.y }])));
    }
  };
  const up = (e: PointerEvent<SVGSVGElement>) => {
    const g = gesture.current;
    // A one-finger tap keeps tap-to-aim, but only when it really ended as
    // one finger. Pointer cancel/lost capture never changes laser position.
    if (e.type === "pointerup" && ptrs.current.size === 1
        && g?.aimStart && g.aimPointer === e.pointerId && !g.moved) {
      const p = norm(e);
      pushPos(Object.fromEntries(Object.entries(g.base).map(([id, q]) =>
        [id, { x: q.x - g.c.x + p.x, y: q.y - g.c.y + p.y }])));
    }
    ptrs.current.delete(e.pointerId);
    if (marquee) {
      const [a, b] = marquee;
      const [x0, x1, y0, y1] = [Math.min(a.x, b.x), Math.max(a.x, b.x), Math.min(a.y, b.y), Math.max(a.y, b.y)];
      const hit = s.lasers.filter((l) => l.pos.x >= x0 && l.pos.x <= x1 && l.pos.y >= y0 && l.pos.y <= y1).map((l) => l.id);
      const tiny = Math.abs(a.x - b.x) + Math.abs(a.y - b.y) < 0.02;
      if (e.type === "pointerup" && !tiny) send({ t: "selectLasers", ids: e.shiftKey ? [...new Set([...sel, ...hit])] : hit });
      setMarquee(null);
    }
    if (ptrs.current.size === 0) gesture.current = null;
  };

  // One-shot geometry ops on the selection.
  const op = (kind: string) => {
    if (!selL.length) return;
    const n = selL.length;
    const base = basePos();
    const c = centroid(base);
    const out: Record<number, Vec2> = {};
    selL.forEach((l, i) => {
      const t = n === 1 ? 0 : i / (n - 1) - 0.5;
      const q = base[l.id];
      if (kind === "fan") out[l.id] = { x: c.x + t * 1.6, y: c.y };
      if (kind === "spread") out[l.id] = { x: c.x + (q.x - c.x) * 1.25, y: c.y + (q.y - c.y) * 1.25 };
      if (kind === "tight") out[l.id] = { x: c.x + (q.x - c.x) * 0.8, y: c.y + (q.y - c.y) * 0.8 };
      if (kind === "align") out[l.id] = { x: q.x, y: c.y };
      if (kind === "alignV") out[l.id] = { x: c.x, y: q.y };
      if (kind === "mirror") out[l.id] = { x: -q.x, y: q.y };
      if (kind === "sym") out[l.id] = { x: i < n / 2 ? q.x : -base[selL[n - 1 - i].id].x, y: i < n / 2 ? q.y : base[selL[n - 1 - i].id].y };
      if (kind === "rot") {
        const a = Math.PI / 12, dx = q.x - c.x, dy = q.y - c.y;
        out[l.id] = { x: c.x + dx * Math.cos(a) - dy * Math.sin(a), y: c.y + dx * Math.sin(a) + dy * Math.cos(a) };
      }
      if (kind === "center") out[l.id] = { x: 0, y: 0 };
    });
    pushPos(out);
  };

  const toggle = (id: number, add: boolean) =>
    send({ t: "selectLasers", ids: sel.includes(id) ? sel.filter((x) => x !== id) : add ? [...sel, id] : [...sel, id] });

  const n = s.lasers.length;
  return (
    <div className="stage-wrap">
      <div className="stage-tools">
        <div className="seg">
          <Btn on={tool === "aim"} onClick={() => setTool("aim")}>Aim</Btn>
          <Btn on={tool === "select"} onClick={() => setTool("select")}>Box Select</Btn>
        </div>
        <div className="seg">
          {[["fan", "Fan"], ["spread", "Spread +"], ["tight", "Spread −"], ["align", "Align H"], ["alignV", "Align V"], ["sym", "Symmetry"], ["mirror", "Mirror"], ["rot", "Rotate"], ["center", "Center"]]
            .map(([k, l]) => <Btn key={k} onClick={() => op(k)} disabled={!sel.length}>{l}</Btn>)}
        </div>
        {!compact && <div className="seg right"><Btn on={view === "front"} onClick={() => setView("front")}>Front</Btn><Btn on={view === "top"} onClick={() => setView("top")}>Top</Btn></div>}
      </div>
      <svg ref={svg} className="stage" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="xMidYMid meet"
        onPointerDown={down} onPointerMove={move} onPointerUp={up}
        onPointerCancel={up} onLostPointerCapture={up}>
        {/* Masks are a black cloth: beams can go anywhere, but whatever falls outside the safe
            area or on a mask is covered (not output). The covered part is drawn as a faint ghost. */}
        {(() => {
          const r = (x0: number, y0: number, x1: number, y1: number) => { const a = toSvg({ x: x0, y: y1 }), b = toSvg({ x: x1, y: y0 }); return { x: a.x, y: a.y, width: b.x - a.x, height: b.y - a.y }; };
          const [sx0, sy0, sx1, sy1] = s.safety.safeArea;
          return (
            <>
              <defs>
                <mask id="cloth" maskUnits="userSpaceOnUse" x="0" y="0" width={W} height={H}>
                  <rect {...r(sx0, sy0, sx1, sy1)} fill="#fff" />
                  {s.safety.masks.filter((m) => m.enabled).map((m) => <rect key={m.id} {...r(m.rect[0], m.rect[1], m.rect[2], m.rect[3])} fill="#000" />)}
                </mask>
              </defs>
              <rect x="0" y="20" width="1000" height="520" className="stage-outside" />
              <rect {...r(sx0, sy0, sx1, sy1)} className="stage-safe" />
              {s.safety.masks.filter((m) => m.enabled).map((m) => <rect key={m.id} {...r(m.rect[0], m.rect[1], m.rect[2], m.rect[3])} className="stage-mask" />)}
            </>
          );
        })()}
        {[-0.5, 0, 0.5].map((g) => <line key={g} x1={toSvg({ x: g, y: -1 }).x} x2={toSvg({ x: g, y: 1 }).x} y1="20" y2="540" className="grid" />)}
        {[-0.5, 0, 0.5].map((g) => <line key={`h${g}`} y1={toSvg({ x: 0, y: g }).y} y2={toSvg({ x: 0, y: g }).y} x1="0" x2="1000" className="grid" />)}
        {s.lasers.map((l, i) => {
          const o = view === "front" ? laserSvg(i, n) : { x: (l.stage.x + 1) * 500, y: 560 };
          const p = toSvg(l.pos);
          const on = sel.includes(l.id);
          const c = `rgb(${l.color.r * 255},${l.color.g * 255},${l.color.b * 255})`;
          const out = s.safety.outputEnabled && !s.safety.blackout;
          const shape = (cls: string, extra: Record<string, unknown> = {}) => (
            <ellipse cx={p.x} cy={p.y} rx={Math.max(6, l.size.x * 60 * s.master.size)} ry={Math.max(6, l.size.y * 40 * s.master.size)}
              fill="none" stroke={c} strokeWidth={on ? 3 : 2} className={cls} transform={`rotate(${-l.rotation} ${p.x} ${p.y})`} {...extra} />
          );
          return (
            <g key={l.id}>
              <line x1={o.x} y1={o.y} x2={p.x} y2={p.y} stroke={c} strokeOpacity={0.3} strokeWidth={on ? 2 : 1} strokeDasharray="3 5" />
              {shape("ghost")}
              <g mask="url(#cloth)">
                <line x1={(o.x + p.x) / 2} y1={(o.y + p.y) / 2} x2={p.x} y2={p.y} stroke={c} strokeOpacity={out ? 0.8 : 0.4} strokeWidth={on ? 3 : 1.5} />
                {shape(out ? "lit" : "lit idle")}
              </g>
              <circle cx={p.x} cy={p.y} r={on ? 7 : 4} className={on ? "aim on" : "aim"} />
              <g data-laser={l.id} className={`laser-ico ${on ? "on" : ""}`}
                onPointerDown={(e) => { e.stopPropagation(); toggle(l.id, true); }}>
                <rect x={o.x - 34} y={o.y - 22} width="68" height="40" rx="3" />
                <text x={o.x} y={o.y + 5} textAnchor="middle">{l.id}</text>
                {hasLiveOffset(l) && <circle cx={o.x + 28} cy={o.y - 16} r="6" className="moved-dot" />}
              </g>
            </g>
          );
        })}
        {marquee && (() => { const a = toSvg(marquee[0]), b = toSvg(marquee[1]);
          return <rect x={Math.min(a.x, b.x)} y={Math.min(a.y, b.y)} width={Math.abs(a.x - b.x)} height={Math.abs(a.y - b.y)} className="marquee" />; })()}
      </svg>
      <div className="stage-hint">{sel.length ? `${sel.length} selected · tap/drag = aim · 2 fingers = scale/rotate` : "Select lasers first (tap laser boxes or Box Select)"}</div>
    </div>
  );
}
