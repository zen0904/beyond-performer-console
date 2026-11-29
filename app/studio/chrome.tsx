"use client";
// BEYOND-style window chrome: big icon toolbar on top, status strip at the bottom.
import React from "react";
import type { Backend, Command } from "./backend";
import type { StudioState } from "./model";

type P = { s: StudioState; send: (c: Command) => void; be: Backend };

const I: Record<string, React.ReactNode> = {
  grid: <g>{[0, 1, 2].map((r) => [0, 1, 2, 3].map((c) => <rect key={`${r}${c}`} x={2 + c * 7} y={4 + r * 6} width="6" height="5" fill="#5aa0ff" />))}</g>,
  stage: <g fill="none" strokeWidth="1.6"><path d="M4 22 L15 6 L26 22" stroke="#ff5a5a" /><path d="M9 22 L15 6 L21 22" stroke="#5aff7a" /><circle cx="15" cy="6" r="2" fill="#fff" /></g>,
  timeline: <g>{[5, 11, 17].map((y, i) => <rect key={y} x={3 + i * 5} y={y} width={16 - i * 3} height="4" fill={["#5aa0ff", "#5aff7a", "#ffcf40"][i]} />)}</g>,
  shape: <g fill="none" stroke="#ff7ad8" strokeWidth="1.8"><path d="M15 3 L18 11 L27 11 L20 16 L23 25 L15 20 L7 25 L10 16 L3 11 L12 11 Z" /></g>,
  fx: <g fill="none" strokeWidth="1.8"><path d="M3 15 Q8 4 13 15 T23 15 T28 12" stroke="#ffcf40" /><path d="M3 20 Q8 10 13 20 T23 20" stroke="#5aa0ff" /></g>,
  zone: <g fill="none" strokeWidth="1.6"><path d="M5 6 L25 4 L27 24 L3 22 Z" stroke="#5aff7a" /><path d="M5 14 L26 13 M14 5 L15 23" stroke="#5aff7a" opacity=".6" /></g>,
  proj: <g><rect x="4" y="9" width="18" height="11" fill="#888" /><circle cx="17" cy="14.5" r="3.5" fill="#222" stroke="#5aa0ff" strokeWidth="1.5" /><path d="M22 12 L28 8 M22 17 L28 21" stroke="#5aff7a" strokeWidth="1.5" /></g>,
  live: <g>{[6, 12, 18, 24].map((x, i) => <g key={x}><rect x={x - 1} y="4" width="2" height="22" fill="#666" /><rect x={x - 3} y={[16, 8, 12, 20][i]} width="6" height="4" fill="#ddd" /></g>)}</g>,
  qfx: <g fill="none" stroke="#ffcf40" strokeWidth="2"><path d="M8 4 L5 15 L13 15 L10 26 L24 11 L15 11 L19 4 Z" fill="#ffcf40" fillOpacity=".25" /></g>,
  file: <g><path d="M7 3 H18 L24 9 V27 H7 Z" fill="#ddd" /><path d="M18 3 V9 H24" fill="#aaa" /></g>,
  one: <g>{[0, 1, 2].map((i) => <rect key={i} x={3 + i * 9} y="9" width="7" height="12" fill={i === 0 ? "#ff9a1a" : "none"} stroke="#ff9a1a" strokeWidth="1.3" />)}</g>,
  multi: <g>{["1", "2", "3"].map((t, i) => <g key={t}><rect x={3 + i * 9} y="9" width="7" height="12" fill="#ff9a1a" /><text x={6.5 + i * 9} y="19" fontSize="9" textAnchor="middle" fill="#000" fontWeight="700">{t}</text></g>)}</g>,
  blackout: <g><circle cx="15" cy="14" r="11" fill="#e02828" stroke="#fff" strokeWidth="1.5" /><rect x="8" y="12" width="14" height="4" fill="#fff" /></g>,
  pause: <g><rect x="8" y="5" width="5" height="19" fill="#5aa0ff" /><rect x="17" y="5" width="5" height="19" fill="#5aa0ff" /></g>,
  warn: <g><path d="M15 3 L28 26 H2 Z" fill="#ffcf40" stroke="#5a4000" /><rect x="14" y="10" width="2.5" height="9" fill="#000" /><rect x="14" y="21" width="2.5" height="2.5" fill="#000" /></g>,
  safe: <g><path d="M15 3 L26 7 V15 C26 21 21 25 15 27 C9 25 4 21 4 15 V7 Z" fill="#e02828" /><path d="M10 15 L14 19 L21 11" stroke="#fff" strokeWidth="2.5" fill="none" /></g>,
};
const Icon = ({ n }: { n: string }) => <svg viewBox="0 0 30 28" className="tb-ico">{I[n]}</svg>;

export const PAGES = [
  ["program", "Grid", "grid"], ["cues", "Cues", "multi"], ["timeline", "Timeline", "timeline"], ["quickfx", "QuickFX", "qfx"],
  ["shape", "Shape", "shape"], ["fx", "Effects", "fx"], ["zones", "Zones", "zone"], ["projectors", "Projectors", "proj"],
  ["live", "Live", "live"], ["safety", "Safety", "safe"], ["file", "File", "file"],
] as const;
export type Page = (typeof PAGES)[number][0];

function TB({ icon, label, on, onClick, cls }: { icon: string; label: string; on?: boolean; onClick: () => void; cls?: string }) {
  return (
    <button className={`tb ${on ? "on" : ""} ${cls ?? ""}`} onClick={onClick}>
      <Icon n={icon} /><span>{label}</span>
    </button>
  );
}

export function Toolbar({ s, send, page, setPage, layout, setLayout }: P & { page: Page; setPage: (p: Page) => void; layout: "touch" | "desk"; setLayout: (l: "touch" | "desk") => void }) {
  const desk = layout === "desk";
  return (
    <div className="b-top">
      <div className="b-title">
        <span className="b-logo">B</span>
        <span>BEYOND Studio</span>
        <span className="b-dim">Editing workspace: &quot;{s.workspace.name}{s.workspace.dirty ? "*" : ""}&quot;</span>
        <span className="spacer" />
        <button className="b-mini" onClick={() => setLayout(desk ? "touch" : "desk")}>{desk ? "Desktop" : "Touch"} layout ⇄</button>
      </div>
      <div className="b-toolbar">
        <div className="tb-group">
          {PAGES.filter(([k]) => k !== "safety" && k !== "file").map(([k, l, ic]) => (
            <TB key={k} icon={ic} label={l} on={page === k} onClick={() => setPage(k)} />
          ))}
        </div>
        <div className="tb-group">
          <TB icon="one" label="One Cue" on={s.cueMode === "single"} onClick={() => send({ t: "setCueMode", mode: "single" })} />
          <TB icon="multi" label="Multi cue" on={s.cueMode === "multi"} onClick={() => send({ t: "setCueMode", mode: "multi" })} />
        </div>
        <div className="b-bpm"><b>{(120 * s.master.speed).toFixed(1)}</b><small>BPM</small></div>
        <span className="spacer" />
        <div className="tb-group">
          <TB icon="file" label="File" on={page === "file"} onClick={() => setPage("file")} />
          <TB icon="safe" label="Safety" on={page === "safety"} onClick={() => setPage("safety")} cls="safety" />
          <TB icon="blackout" label="Blackout" on={s.safety.blackout} onClick={() => send({ t: "setSafety", patch: { blackout: !s.safety.blackout } })} cls="danger" />
          <TB icon="pause" label="Pause" on={s.paused} onClick={() => send({ t: "setPause", on: !s.paused })} />
        </div>
        <button className={`b-enable ${s.safety.outputEnabled ? "on" : ""}`} onClick={() => send({ t: "setSafety", patch: { outputEnabled: !s.safety.outputEnabled } })}>
          <Icon n="warn" />{s.safety.outputEnabled ? "Disable Laser Output" : "Enable Laser Output"}
        </button>
      </div>
    </div>
  );
}

export function StatusStrip({ s, be }: P) {
  const tc = s.timecode;
  const fr = tc.frames + tc.offset, f = Math.round(tc.fps);
  const tcs = [Math.floor(fr / f / 3600), Math.floor(fr / f / 60) % 60, Math.floor(fr / f) % 60, fr % f].map((n) => String(n).padStart(2, "0")).join(":");
  const running = s.cues.filter((c) => c.running);
  return (
    <div className="b-status">
      <span className={`b-cell ${s.connected ? "ok" : "bad"}`}>{s.connected ? "✔" : "✖"} Engine: {be.name}</span>
      <span className="b-cell">Page {s.workspace.page} · {s.workspace.pages[s.workspace.page - 1]}</span>
      <span className="b-cell">Selected: {s.selection.length ? s.selection.join(", ") : "none"}</span>
      <span className="b-cell run">{running.length ? `Playing: ${running.map((c) => c.name).join(", ")}` : "No cue playing"}</span>
      <span className="b-cell mono">TC {tcs} {tc.source}</span>
      <span className="spacer" />
      {s.projectors.map((p) => (
        <span key={p.id} className={`b-proj ${p.online ? "" : "off"}`}>
          {p.online ? "✔" : "✖"} Projector {p.id}: {p.serial}
          {p.online && <b>{s.safety.outputEnabled ? "30 FPS" : "idle"}</b>}
        </span>
      ))}
    </div>
  );
}
