"use client";
// Timecode / show-playback surface. Watch a running Timeline show: big timecode,
// transport, a BEYOND-like scrolling timeline (playhead fixed at centre, clips flow
// past), markers, now-playing + next-up, plus a punch-in strip so live effects can be
// layered on top without leaving the view. The running show keeps playing on any view
// (one shared backend), so this is a monitor + punch-in, not a separate player.
import React, { useEffect, useRef, useState } from "react";
import type { Command } from "./backend";
import type { StudioState, Timeline } from "./model";
import { useStudio } from "./store";
import { ErrorToast, Fader } from "./controls";

const TRACK_COLOR: Record<string, string> = { cue: "#3a6fc8", fx: "#f0b020", zone: "#40d0e0", automation: "#e468d8" };
const fmtTc = (s: StudioState) => {
  const f = Math.round(s.timecode.fps);
  const fr = Math.max(0, s.timecode.frames + s.timecode.offset);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(fr / f / 3600))}:${pad(Math.floor(fr / f / 60) % 60)}:${pad(Math.floor(fr / f) % 60)}:${pad(fr % f)}`;
};
const clock = (sec: number) => { const s = Math.max(0, Math.floor(sec)); return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`; };

function Ribbon({ s, send }: { s: StudioState; send: (c: Command) => void }) {
  const tl = s.timeline;
  const ref = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(900);
  useEffect(() => {
    const el = ref.current; if (!el) return;
    const ro = new ResizeObserver(() => setW(el.clientWidth));
    ro.observe(el); setW(el.clientWidth);
    return () => ro.disconnect();
  }, []);
  const PPS = 90; // px per second window
  const cx = w / 2;
  const x = (t: number) => cx + (t - tl.playhead) * PPS;
  const tracks = tl.tracks.length ? tl.tracks : [{ id: 0, name: "Timeline", kind: "cue" as const }];
  const seek = (clientX: number) => {
    const r = ref.current!.getBoundingClientRect();
    send({ t: "setTimeline", patch: { playhead: Math.max(0, tl.playhead + ((clientX - r.left) - cx) / PPS) } });
  };
  return (
    <div className="tc-ribbon" ref={ref} onPointerDown={(e) => seek(e.clientX)}>
      {/* second gridlines */}
      {Array.from({ length: 13 }, (_, i) => Math.floor(tl.playhead) - 6 + i).map((t) => t >= 0 && (
        <div key={t} className="tc-grid" style={{ left: x(t) }}><span>{clock(t)}</span></div>
      ))}
      {tracks.map((tr, row) => (
        <div key={tr.id} className="tc-track" style={{ top: 30 + row * 34 }}>
          <span className="tc-trackname">{tr.name}</span>
          {tl.clips.filter((c) => c.track === tr.id).map((c) => {
            const left = x(c.start), width = c.length * PPS;
            if (left + width < 0 || left > w) return null;
            const live = tl.playhead >= c.start && tl.playhead < c.start + c.length;
            return <div key={c.id} className={`tc-clip ${live ? "live" : ""}`} style={{ left, width, background: TRACK_COLOR[tr.kind] }}>{c.label}</div>;
          })}
        </div>
      ))}
      {tl.markers.map((m) => <div key={m.name} className="tc-marker" style={{ left: x(m.t) }}><b>{m.name}</b></div>)}
      <div className="tc-playhead" />
    </div>
  );
}

export function TimecodeSurface() {
  const [s, send] = useStudio();
  const [fxLayer, setFxLayer] = useState(1);
  const tl = s.timeline;
  const tc = s.timecode;
  const nowCue = s.cues.filter((c) => c.running);
  const nextClip = tl.clips.filter((c) => c.start >= tl.playhead).sort((a, b) => a.start - b.start)[0];
  const progress = tl.length > 0 ? Math.min(1, tl.playhead / tl.length) : 0;
  const layers = [...new Set(s.quickfx.map((q) => q.layer))];
  const fx = s.quickfx.filter((q) => q.layer === fxLayer).slice(0, 8);
  const out = s.safety.outputEnabled;

  return (
    <div className="live-surface tc-surface">
      <ErrorToast error={s.engineError} />
      {!s.connected && <div className="live-offline">與 BEYOND 斷線 — 時間碼為最後讀回值</div>}

      <header className="lv-top">
        <span className={`lv-dot ${s.connected ? "ok" : "bad"}`} />
        <span className="lv-ws">{s.workspace.name}</span>
        <span className="lv-spacer" />
        <a className="lv-studio" href="./live.html">現場控台</a>
        <a className="lv-studio" href="./studio.html?layout=touch">Studio</a>
      </header>

      <section className="tc-head">
        <div className={`tc-big ${tc.sync}`}>{fmtTc(s)}</div>
        <div className="tc-meta">
          <span className="tag">{tc.source}</span>
          <span className={`tag ${tc.sync}`}>{tc.sync === "locked" ? "LOCKED" : tc.sync === "lost" ? "LOST" : "FREE"}</span>
          <span className="tag">{tc.fps} fps</span>
          <span className="tag">{clock(tl.playhead)} / {clock(tl.length)}</span>
        </div>
        <div className="tc-transport">
          <button type="button" className={`lv-btn ${tl.playing ? "on" : "go"}`} onClick={() => send({ t: "setTimeline", patch: { playing: !tl.playing } })}>{tl.playing ? "❚❚ 暫停" : "▶ 播放"}</button>
          <button type="button" className="lv-btn" onClick={() => send({ t: "setTimeline", patch: { playing: false, playhead: 0 } })}>■ 停止</button>
        </div>
      </section>

      <Ribbon s={s} send={send} />

      <section className="tc-progress">
        <div className="tc-nowrow">
          <span className="tc-now">{nowCue.length ? `▶ ${nowCue.map((c) => c.name).join(" · ")}` : "無播放中 Cue"}</span>
          <span className="tc-next">{nextClip ? `下一個 ${clock(nextClip.start)} · ${nextClip.label}` : "—"}</span>
        </div>
        <div className="tc-bar"><i style={{ width: `${progress * 100}%` }} /></div>
        <span className="tc-audio-note">音訊波形：BEYOND 未提供音訊饋送，暫以播放進度顯示</span>
      </section>

      <section className="tc-punch">
        <div className="tc-punch-l">
          <div className="lv-fader"><Fader label="總亮度" value={s.master.brightness} onChange={(v) => send({ t: "setLiveControl", key: "brightness", value: v })} /></div>
          {out
            ? <button type="button" className="lv-laser on" onClick={() => send({ t: "setSafety", patch: { outputEnabled: false } })}>雷射 ON</button>
            : <button type="button" className="lv-laser" onClick={() => send({ t: "setSafety", patch: { outputEnabled: true } })}>雷射 OFF</button>}
          <button type="button" className="lv-btn blackout" onClick={() => send({ t: "setSafety", patch: { blackout: true } })}>BLACKOUT</button>
        </div>
        <div className="tc-punch-fx">
          <button type="button" className="lv-fxctl" onClick={() => { const i = layers.indexOf(fxLayer); setFxLayer(layers[(i + 1) % layers.length] ?? 1); }}>Punch FX L<b>{fxLayer}</b></button>
          <div className="tc-fx-grid">
            {fx.map((q) => (
              <button type="button" key={q.slot} className={`lv-fxchip ${q.used ? "used" : "empty"} ${q.playing ? "on" : ""}`} disabled={!q.used}
                onPointerDown={() => q.used && send({ t: "quickFx", layer: q.layer, slot: q.slot, on: true })}
                onPointerUp={() => q.used && send({ t: "quickFx", layer: q.layer, slot: q.slot, on: false })}
                onPointerCancel={() => q.used && send({ t: "quickFx", layer: q.layer, slot: q.slot, on: false })}>
                {q.name || q.slot}
              </button>
            ))}
          </div>
        </div>
      </section>
    </div>
  );
}
