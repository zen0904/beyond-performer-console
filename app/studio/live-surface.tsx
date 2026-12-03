"use client";
// Live (現場) mode for an iPad added to the home screen, held in two hands.
// Thumb zones on the left/right edges carry the show-critical controls; the big
// cue grid sits in the middle. Safety: enabling laser output needs a hold; killing
// it (Blackout / output off) is a single touch.
import React, { useEffect, useRef, useState } from "react";
import type { Command } from "./backend";
import type { Cue } from "./model";
import { useStudio } from "./store";
import { ErrorToast, Fader } from "./controls";
import { ShapePath, SwipeCell } from "./views";

type Density = "6x4" | "8x4" | "8x5";
const DENSITY: Record<Density, [number, number]> = { "6x4": [6, 4], "8x4": [8, 4], "8x5": [8, 5] };

function useWakeLock() {
  useEffect(() => {
    let lock: { release: () => Promise<void> } | null = null;
    const nav = navigator as Navigator & { wakeLock?: { request: (t: "screen") => Promise<{ release: () => Promise<void> }> } };
    const get = async () => { try { lock = (await nav.wakeLock?.request("screen")) ?? null; } catch { /* not allowed yet */ } };
    const onVis = () => { if (document.visibilityState === "visible") void get(); };
    void get();
    document.addEventListener("visibilitychange", onVis);
    window.addEventListener("pointerdown", get, { once: true });
    return () => { document.removeEventListener("visibilitychange", onVis); void lock?.release(); };
  }, []);
}

// Hold-to-arm button: fires only after `ms` of continuous press.
function HoldButton({ ms = 700, className, onFire, children }: { ms?: number; className?: string; onFire: () => void; children: React.ReactNode }) {
  const [p, setP] = useState(0);
  const raf = useRef<number | null>(null);
  const t0 = useRef(0);
  const stop = () => { if (raf.current) cancelAnimationFrame(raf.current); raf.current = null; setP(0); };
  const tick = () => {
    const k = Math.min(1, (performance.now() - t0.current) / ms);
    setP(k);
    if (k >= 1) { stop(); onFire(); return; }
    raf.current = requestAnimationFrame(tick);
  };
  return (
    <button type="button" className={className} style={{ "--hold": `${p * 100}%` } as React.CSSProperties}
      onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); t0.current = performance.now(); raf.current = requestAnimationFrame(tick); }}
      onPointerUp={stop} onPointerCancel={stop} onContextMenu={(e) => e.preventDefault()}>
      {children}
    </button>
  );
}

function Pad({ c, flash, send, onEdit }: { c: Cue; flash: boolean; send: (c: Command) => void; onEdit: () => void }) {
  const used = Boolean(c.name || c.nativeThumbnail);
  const cls = `lpad ${used ? "used" : "empty"} ${c.running ? "running" : ""}`;
  const style = { "--cue": c.color || "#3a6fc8" } as React.CSSProperties;
  const body = <>
    {c.nativeThumbnail ? <img src={c.nativeThumbnail} alt="" draggable={false} />
      : c.name ? <svg className="lpad-art" viewBox="-1.2 -1.2 2.4 2.4"><ShapePath o={{ id: 0, kind: c.shape, x: 0, y: 0, sx: 0.8, sy: 0.8, rot: 0, color: c.color || "#3a6fc8" }} /></svg> : null}
    <span className="lpad-num">{c.slot}</span>
    <span className="lpad-name">{c.name}</span>
  </>;
  if (!used) return <div className={cls} style={style}><span className="lpad-num">{c.slot}</span></div>;
  if (flash) {
    return (
      <button type="button" className={cls} style={style}
        onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); send({ t: "playCue", page: c.page, slot: c.slot, how: "flashOn" }); }}
        onPointerUp={() => send({ t: "playCue", page: c.page, slot: c.slot, how: "flashOff" })}
        onPointerCancel={() => send({ t: "playCue", page: c.page, slot: c.slot, how: "flashOff" })}
        onContextMenu={(e) => e.preventDefault()}>{body}</button>
    );
  }
  return (
    <SwipeCell className={cls} style={style}
      onTap={() => send({ t: "playCue", page: c.page, slot: c.slot, how: "toggle" })}
      actions={[
        { label: "Restart", kind: "go", run: () => send({ t: "playCue", page: c.page, slot: c.slot, how: "restart" }) },
        { label: "Solo", kind: "go", run: () => { send({ t: "stopAll" }); send({ t: "playCue", page: c.page, slot: c.slot, how: "restart" }); } },
        { label: "Stop", kind: "danger", run: () => send({ t: "stopCue", page: c.page, slot: c.slot }) },
        { label: "Edit", run: onEdit },
      ]}>
      {body}
    </SwipeCell>
  );
}

export function LiveSurface() {
  const [s, send] = useStudio();
  useWakeLock();
  const [density, setDensity] = useState<Density>("8x4");
  const [flash, setFlash] = useState(false);
  const [fxLayer, setFxLayer] = useState(1);
  const taps = useRef<number[]>([]);

  useEffect(() => {
    const d = window.localStorage.getItem("zenLiveDensity") as Density | null;
    // eslint-disable-next-line react-hooks/set-state-in-effect -- restore saved preference once
    if (d && d in DENSITY) setDensity(d);
  }, []);
  const pickDensity = (d: Density) => { setDensity(d); window.localStorage.setItem("zenLiveDensity", d); };

  const [cols, rows] = DENSITY[density];
  const page = s.workspace.page;
  const pages = s.workspace.pages;
  const cues = s.cues.filter((c) => c.page === page).slice(0, cols * rows);
  const running = s.cues.filter((c) => c.running);
  const online = s.projectors.filter((p) => p.online).length;
  const go = (d: number) => { const n = page + d; if (n >= 1 && n <= Math.max(1, pages.length)) send({ t: "setPage", page: n }); };
  const tap = () => {
    const now = performance.now();
    taps.current = [...taps.current.filter((t) => now - t < 2500), now].slice(-5);
    if (taps.current.length >= 2) {
      const iv = taps.current.slice(1).map((t, i) => t - taps.current[i]);
      const bpm = 60000 / (iv.reduce((a, b) => a + b, 0) / iv.length);
      if (bpm >= 40 && bpm <= 300) send({ t: "setBpm", bpm: Math.round(bpm * 10) / 10 });
    }
  };
  const layers = [...new Set(s.quickfx.map((q) => q.layer))];
  const out = s.safety.outputEnabled;

  const FADERS: [keyof typeof s.master, string, number, number, ((v: number) => string)?, boolean?, number?, number?][] = [
    ["brightness", "總亮度", 0, 1, undefined, false, 1, 45],
    ["speed", "速度", 0, 4, (v) => `${Math.round(s.master.bpm * v)} BPM`, false, 1, 210],
    ["size", "大小", 0, 2, undefined, false, 1, 140],
    ["animation", "動畫", 0, 2, undefined, false, 1, 275],
    ["hue", "顏色", 0, 360, undefined, true],
    ["rotation", "旋轉", -180, 180, (v) => `${Math.round(v)}°`, false, 0, 190],
  ];
  const fx16 = s.quickfx.filter((q) => q.layer === fxLayer).slice(0, 16);

  return (
    <div className="live-surface console">
      <ErrorToast error={s.engineError} />
      {!s.connected && <div className="live-offline">與 BEYOND 斷線 — 指令不會送出，檢查 Bridge／網路</div>}

      <header className="lv-top">
        <span className={`lv-dot ${s.connected ? "ok" : "bad"}`} />
        <span className="lv-ws">{s.workspace.name}</span>
        <span className="lv-proj">投影機 {online}/{s.projectors.length}</span>
        <span className="lv-run">{running.length ? `▶ ${running.length} 個播放中` : "無播放"}</span>
        <span className="lv-spacer" />
        <div className="lv-modes">
          <button type="button" className={!flash ? "on" : ""} onClick={() => setFlash(false)}>Toggle</button>
          <button type="button" className={flash ? "on flash" : ""} onClick={() => setFlash(true)}>Flash</button>
          <button type="button" className={s.cueMode === "single" ? "on" : ""} onClick={() => send({ t: "setCueMode", mode: s.cueMode === "single" ? "multi" : "single" })}>{s.cueMode === "single" ? "One Cue" : "Multi"}</button>
          <select value={density} onChange={(e) => pickDensity(e.target.value as Density)} aria-label="格子密度">
            {(Object.keys(DENSITY) as Density[]).map((d) => <option key={d} value={d}>{d.replace("x", "×")}</option>)}
          </select>
        </div>
        <span className="lv-bpm"><b>{s.master.bpm.toFixed(1)}</b> BPM</span>
        <a className="lv-studio" href="./timecode.html">時間碼</a>
        <a className="lv-studio" href="./studio.html?layout=touch">Studio</a>
      </header>

      <main className="lv-grid" style={{ gridTemplateColumns: `repeat(${cols}, 1fr)`, gridTemplateRows: `repeat(${rows}, 1fr)` }}>
        {cues.map((c) => <Pad key={c.slot} c={c} flash={flash} send={send} onEdit={() => { window.location.href = "./studio.html?layout=touch"; }} />)}
      </main>

      <aside className="lv-right">
        <button type="button" className="lv-btn page" onClick={() => go(-1)} disabled={page <= 1}>▲<small>上一頁</small></button>
        <div className="lv-pagename"><b>{page}</b><span>{pages[page - 1] ?? ""}</span></div>
        <button type="button" className="lv-btn page" onClick={() => go(1)} disabled={page >= pages.length}>▼<small>下一頁</small></button>
        <button type="button" className="lv-btn tap" onPointerDown={tap}>TAP</button>
        <button type="button" className="lv-btn" onClick={() => send({ t: "resyncBeat" })}>Resync</button>
        <button type="button" className="lv-btn stopall" onClick={() => send({ t: "stopAll" })}>全部停止</button>
      </aside>

      <section className="lv-faders">
        {FADERS.map(([k, label, min, max, fmt, hue, reset, baseHue]) => (
          <div className="lv-fader" key={k}>
            <Fader label={label} value={s.master[k]} min={min} max={max} fmt={fmt} hue={hue} reset={reset} baseHue={baseHue}
              onChange={(v) => send({ t: "setLiveControl", key: k, value: v })} />
          </div>
        ))}
      </section>

      <section className="lv-fx">
        <div className="lv-fx-head">
          <button type="button" className="lv-fxctl" onClick={() => { const i = layers.indexOf(fxLayer); setFxLayer(layers[(i + 1) % layers.length] ?? 1); }}>
            QuickFX Layer<b>{fxLayer}</b>
          </button>
          <button type="button" className="lv-fxctl" onClick={() => s.quickfx.filter((q) => q.layer === fxLayer && q.playing).forEach((q) => send({ t: "quickFx", layer: q.layer, slot: q.slot, on: false }))}>
            本層全關
          </button>
        </div>
        <div className="lv-fx-grid">
          {fx16.map((q) => (
            <button type="button" key={q.slot} className={`lv-fxchip ${q.used ? "used" : "empty"} ${q.playing ? "on" : ""}`} disabled={!q.used}
              onClick={() => send({ t: "quickFx", layer: q.layer, slot: q.slot, on: !q.playing })}>
              {q.name || q.slot}
            </button>
          ))}
        </div>
      </section>

      <section className="lv-safety">
        {out
          ? <button type="button" className="lv-laser on" onClick={() => send({ t: "setSafety", patch: { outputEnabled: false } })}>雷射輸出 ON<small>點一下關閉</small></button>
          : <HoldButton className="lv-laser" onFire={() => send({ t: "setSafety", patch: { outputEnabled: true } })}>雷射輸出 OFF<small>按住開啟</small></HoldButton>}
        <button type="button" className={`lv-btn pause ${s.paused ? "on" : ""}`} onClick={() => send({ t: "setPause", on: !s.paused })}>{s.paused ? "暫停中" : "暫停"}</button>
        <button type="button" className="lv-btn blackout" onClick={() => send({ t: "setSafety", patch: { blackout: true } })}>BLACKOUT</button>
      </section>
    </div>
  );
}

