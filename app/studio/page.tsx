"use client";
import React, { useEffect, useState } from "react";
import "./studio.css";
import { useStudio } from "./store";
import { StageView } from "./stage";
import { PAGES, StatusStrip, Toolbar, type Page } from "./chrome";
import {
  AttributeBar, CueGrid, FilePage, FxEditor, LivePage, PresetPool, ProjectorPage, QuickFxPool,
  SafetyPage, SelectionBar, ShapeEditor, TimelinePage, ZonePage,
} from "./views";

export default function Studio() {
  const [s, send, be] = useStudio();
  const [page, setPage] = useState<Page>("program");
  const [layout, setLayout] = useState<"touch" | "desk">("touch");
  const [rtab, setRtab] = useState<"live" | "presets">("live");

  useEffect(() => {
    const q = new URLSearchParams(window.location.search).get("layout");
    const coarse = window.matchMedia("(pointer: coarse)").matches;
    // eslint-disable-next-line react-hooks/set-state-in-effect -- one-time device detection after mount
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
      if (e.key === "Escape") send({ t: "selectLasers", ids: [] });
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
  const rightPanel = (
    <div className="rp">
      <div className="rp-tabs">
        <button className={rtab === "live" ? "on" : ""} onClick={() => setRtab("live")}>Live Control</button>
        <button className={rtab === "presets" ? "on" : ""} onClick={() => setRtab("presets")}>Presets</button>
      </div>
      <div className="rp-body">{rtab === "live" ? <AttributeBar {...P} /> : <PresetPool {...P} columns={desk ? 4 : 3} slots={desk ? 32 : 18} />}</div>
    </div>
  );

  let main: React.ReactNode;
  switch (page) {
    case "program":
      main = desk ? (
        <div className="program desk">
          <SelectionBar {...P} vertical />
          <CueGrid {...P} cols={8} rows={6} />
          <div className="rcol"><div className="rcol-preview"><StageView s={s} send={send} compact /></div>{rightPanel}</div>
        </div>
      ) : (
        <div className="program touch">
          <SelectionBar {...P} vertical />
          <div className="center"><StageView s={s} send={send} compact /></div>
          {rightPanel}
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
      <Toolbar {...P} page={page} setPage={setPage} layout={layout} setLayout={setLayout} />
      <main className="pagebody">{main}</main>
      <StatusStrip {...P} />
    </div>
  );
}
