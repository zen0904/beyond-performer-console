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

export default function Studio() {
  const [s, send, be] = useStudio();
  const [page, setPage] = useState<Page>("program");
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
    case "program":
      main = desk ? (
        <div className="program desk">
          <SelectionBar {...P} vertical />
          <div className="center"><StageView s={s} send={send} /><CueGrid {...P} cols={10} rows={2} /></div>
          <PresetPool {...P} columns={4} slots={32} />
          <AttributeBar {...P} />
        </div>
      ) : (
        <div className="program touch">
          <SelectionBar {...P} vertical />
          <div className="center"><StageView s={s} send={send} compact /></div>
          <PresetPool {...P} columns={3} slots={18} />
          <AttributeBar {...P} />
        </div>
      );
      break;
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
