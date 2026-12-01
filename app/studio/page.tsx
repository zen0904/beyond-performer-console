"use client";
import React, { useEffect, useState } from "react";
import "./studio.css";
import { useStudio } from "./store";
import { StageView } from "./stage";
import { CommandLine } from "./cmdline";
import {
  AttributeBar, CueGrid, FilePage, FxEditor, LivePage, PresetPool, ProjectorPage, QuickFxPool,
  SafetyPage, SelectionBar, ShapeEditor, StatusBar, TimelinePage, ZonePage,
} from "./views";

const PAGES = [
  ["program", "Program", "F1"], ["cues", "Cues", "F2"], ["quickfx", "QuickFX", "F3"], ["shape", "Shape", "F4"],
  ["fx", "Effects", "F5"], ["zones", "Zones", "F6"], ["projectors", "Projectors", "F7"], ["live", "Live Ctrl", "F8"],
  ["timeline", "Timeline", "F9"], ["safety", "Safety", "F10"], ["file", "File", "F11"],
] as const;
type Page = (typeof PAGES)[number][0];
type FlowStep = "position" | "effect" | "adjust" | "cue";
const FLOW_STEPS: [FlowStep, string][] = [
  ["position", "02 Position"], ["effect", "03 Effect"],
  ["adjust", "04 Control"], ["cue", "05 Cue"],
];

export default function Studio() {
  const [s, send, be] = useStudio();
  const [page, setPage] = useState<Page>("program");
  const [flowStep, setFlowStep] = useState<FlowStep>("position");
  const [effectMode, setEffectMode] = useState<"quick" | "source" | "design">("quick");
  const [layout, setLayout] = useState<"touch" | "desk">("touch");

  useEffect(() => {
    const q = new URLSearchParams(window.location.search).get("layout");
    const coarse = window.matchMedia("(pointer: coarse)").matches;
    setLayout(q === "desk" || q === "touch" ? q : coarse || window.innerWidth < 1500 ? "touch" : "desk");
  }, []);

  useEffect(() => {
    if (layout !== "desk") return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).tagName === "INPUT") return;
      const fn = /^F(\d+)$/.exec(e.key);
      if (fn) { const p = PAGES[Number(fn[1]) - 1]; if (p) { e.preventDefault(); setPage(p[0]); } return; }
      if ((e.ctrlKey || e.metaKey) && e.key === "s") { e.preventDefault(); send({ t: "saveWorkspace" }); }
      if ((e.ctrlKey || e.metaKey) && e.key === "a") { e.preventDefault(); send({ t: "selectLasers", ids: s.lasers.map((l) => l.id) }); }
      if (e.key === "Escape") send({ t: "clear" });
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") { e.preventDefault(); send({ t: e.shiftKey ? "redo" : "undo" }); }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "y") { e.preventDefault(); send({ t: "redo" }); }
      if (e.key === " " && page === "timeline") { e.preventDefault(); send({ t: "setTimeline", patch: { playing: !s.timeline.playing } }); }
      if (/^[1-8]$/.test(e.key) && !e.ctrlKey) {
        const id = Number(e.key);
        send({ t: "selectLasers", ids: e.shiftKey ? [...new Set([...s.selection, id])] : [id] });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [layout, page, s, send]);

  const P = { s, send, be };
  const desk = layout === "desk";
  let main: React.ReactNode;
  switch (page) {
    case "program": {
      const chosen = s.lasers.filter((laser) => s.selection.includes(laser.id));
      const runningFx = s.quickfx.filter((fx) => fx.playing);
      const activeCue = s.cues.find((cue) => cue.running);
      main = <div className="program workflow">
        <section className="flow-select">
          <div className="flow-section-title">01 · Lasers / Groups</div>
          <SelectionBar {...P} vertical />
        </section>
        <section className="flow-stage">
          <div className="flow-context">
            <b>{chosen.length ? chosen.map((laser) => laser.name).join(" · ") : "Select lasers / groups"}</b>
            <span>{chosen.length} selected</span>
            {runningFx.length > 0 && <span>{runningFx.map((fx) => fx.name || `FX ${fx.layer}/${fx.slot}`).join(" · ")}</span>}
            {activeCue && <span>Cue {activeCue.page}/{activeCue.slot} · {activeCue.name}</span>}
          </div>
          <StageView s={s} send={send} compact={!desk} />
        </section>
        <section className="flow-tools">
          <div className="flow-step-tabs">
            {FLOW_STEPS.map(([step, text]) =>
              <button key={step} className={step === flowStep ? "on" : ""}
                onClick={() => setFlowStep(step)}>{text}</button>)}
          </div>
          <div className={`flow-tool-body step-${flowStep}`}>
            {flowStep === "position" && <PresetPool {...P} fixedKind="position" columns={4} slots={16} />}
            {flowStep === "effect" && <>
              <div className="flow-fx-modes">
                <button className={effectMode === "quick" ? "on" : ""} onClick={() => setEffectMode("quick")}>QuickFX</button>
                <button className={effectMode === "source" ? "on" : ""} onClick={() => setEffectMode("source")}>Point / Line</button>
                <button className={effectMode === "design" ? "on" : ""} onClick={() => setEffectMode("design")}>Build FX</button>
              </div>
              {effectMode === "quick" ? <QuickFxPool {...P} />
                : effectMode === "source" ? <ShapeEditor {...P} /> : <FxEditor {...P} />}
            </>}
            {flowStep === "adjust" && <AttributeBar {...P} />}
            {flowStep === "cue" && <CueGrid {...P} cols={desk ? 8 : 6} rows={5} />}
          </div>
          <div className="flow-next">
            {flowStep === "position" ? "Pick a Position preset or aim directly on the stage."
              : flowStep === "effect" ? (effectMode === "quick"
                ? "Native BEYOND QuickFX applies to the selected zones."
                : effectMode === "source" ? "Draw Point, Line and Shape sources for the Rust SDK renderer."
                : "Point/Line/Color FX runs in Rust through BEYOND SDK Image; it is not yet a native BEYOND Cue.")
              : flowStep === "adjust" ? "Adjust size, color and other live attributes for the selection."
              : be.name === "Windows / BEYOND native"
                ? "Playback and Cue properties are native. Studio Store is not a BEYOND Cue write."
                : "Tap a Cue to play, edit or store your programmer changes."}
          </div>
        </section>
      </div>;
      break;
    }
    case "cues": main = desk ? <div className="split-v"><CueGrid {...P} cols={10} rows={4} /><TimelinePage {...P} compact /></div> : <CueGrid {...P} cols={8} rows={5} />; break;
    case "quickfx": main = <QuickFxPool {...P} />; break;
    case "shape": main = <ShapeEditor {...P} />; break;
    case "fx": main = <FxEditor {...P} />; break;
    case "zones": main = <ZonePage {...P} />; break;
    case "projectors": main = <ProjectorPage {...P} />; break;
    case "live": main = <LivePage {...P} />; break;
    case "timeline": main = <TimelinePage {...P} />; break;
    case "safety": main = <SafetyPage {...P} />; break;
    case "file": main = <FilePage {...P} />; break;
  }

  return (
    <div className={`studio ${layout}`}>
      <StatusBar {...P} layout={layout} setLayout={setLayout} />
      <nav className="pagenav">
        {PAGES.map(([k, l, key]) => (
          <button key={k} className={`${page === k ? "on" : ""} ${k === "safety" ? "safety-tab" : ""}`} onClick={() => setPage(k)}>
            {l}{desk && <small>{key}</small>}
          </button>
        ))}
      </nav>
      <main className="pagebody">{main}</main>
      <CommandLine s={s} send={send} keypad={!desk} />
    </div>
  );
}
