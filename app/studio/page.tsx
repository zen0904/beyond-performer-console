"use client";
import React, { useEffect, useState } from "react";
import "./studio.css";
import { useStudio } from "./store";
import { StageView } from "./stage";
import { CommandLine } from "./cmdline";
import {
  AttributeBar, CueGrid, FilePage, FxEditor, LivePage, PresetPool, ProjectorPage, QuickFxPool,
  SafetyPage, SelectionBar, ShapeEditor, StatusBar, TimelinePage, ZonePage, LooksPalette,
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
  const [effectMode, setEffectMode] = useState<"looks" | "quick" | "source" | "design">("looks");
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

  // Stay within the existing Program surface. The steps navigate the actual
  // Position/Shape/FX/Attribute/Cue editors and never submit a native write
  // just because the user moved to the next step.
  const nextFlow = () => {
    if (flowStep === "position") {
      setFlowStep("effect");
      setEffectMode("source");
    } else if (flowStep === "effect") {
      if (effectMode === "source") setEffectMode("design");
      else setFlowStep("adjust");
    } else if (flowStep === "adjust") {
      setFlowStep("cue");
    }
  };
  const previousFlow = () => {
    if (flowStep === "cue") setFlowStep("adjust");
    else if (flowStep === "adjust") setFlowStep("effect");
    else if (flowStep === "effect") {
      if (effectMode === "design") setEffectMode("source");
      else setFlowStep("position");
    }
  };
  const nextLabel = flowStep === "position" ? "下一步：建立 Point / Line"
    : flowStep === "effect" && effectMode === "source" ? "下一步：加入動畫／顏色 FX"
    : flowStep === "effect" ? "下一步：調整控制參數"
    : "下一步：選擇 Cue";
  let main: React.ReactNode;
  switch (page) {
    case "program": {
      const chosen = s.lasers.filter((laser) => s.selection.includes(laser.id));
      const runningFx = s.quickfx.filter((fx) => fx.playing);
      const activeCue = s.cues.find((cue) => cue.running);
      const group = s.groups.find((g) => g.members.length > 0
        && g.members.length === chosen.length
        && g.members.every((id) => s.selection.includes(id)));
      const zoneIds = [...new Set(chosen.flatMap((laser) => laser.zoneIds))];
      const zoneLabels = zoneIds.map((id) => s.zones.find((z) => z.id === id)?.name ?? ("Zone " + id));
      const fxCount = s.fx.filter((fx) => fx.enabled).length;
      main = <div className="program workflow">
        <section className="flow-select">
          <div className="flow-section-title">01 · Lasers / Groups</div>
          <SelectionBar {...P} vertical />
        </section>
        <section className="flow-stage">
          <div className="flow-context">
            <b>{chosen.length ? group ? group.name + " · " + chosen.length + " 台" :
              chosen.map((laser) => laser.name).join(" · ") : "先選雷射或群組"}</b>
            {chosen.length > 0 && zoneLabels.length > 0 &&
              <button type="button" onClick={() => setPage("zones")}
                title="查看目前選取雷射的 Studio Zone 對應">位置：{zoneLabels.join(" / ")}</button>}
            <button type="button" onClick={() => { setFlowStep("effect"); setEffectMode("source"); }}>
              圖形 {s.shapes.length}
            </button>
            <button type="button" onClick={() => { setFlowStep("effect"); setEffectMode("design"); }}>
              FX {fxCount}
            </button>
            {runningFx.length > 0 && <span>QuickFX：{runningFx.map((fx) => fx.name || `FX ${fx.layer}/${fx.slot}`).join(" · ")}</span>}
            {activeCue && <button type="button" onClick={() => setFlowStep("cue")}>
              播放中 Cue {activeCue.page}/{activeCue.slot} · {activeCue.name}
            </button>}
          </div>
          <StageView s={s} send={send} compact={!desk} />
          {/* MA3-style persistent encoder bar: always under the stage, no need to switch step */}
          <AttributeBar {...P} />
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
                <button className={effectMode === "looks" ? "on" : ""} onClick={() => setEffectMode("looks")}>一鍵 Looks</button>
                <button className={effectMode === "quick" ? "on" : ""} onClick={() => setEffectMode("quick")}>QuickFX</button>
                <button className={effectMode === "source" ? "on" : ""} onClick={() => setEffectMode("source")}>Point / Line</button>
                <button className={effectMode === "design" ? "on" : ""} onClick={() => setEffectMode("design")}>Build FX</button>
              </div>
              {effectMode === "looks" ? <LooksPalette {...P} />
                : effectMode === "quick" ? <QuickFxPool {...P} />
                : effectMode === "source" ? <ShapeEditor {...P} /> : <FxEditor {...P} />}
            </>}
            {flowStep === "adjust" && <AttributeBar {...P} />}
            {flowStep === "cue" && <CueGrid {...P} cols={desk ? 8 : 6} rows={5} />}
          </div>
          <div className="flow-next">
            <span>{flowStep === "position"
              ? "選好雷射／群組後，在舞台 Aim、Fan 或選 Position Preset。"
              : flowStep === "effect" ? (effectMode === "quick"
                ? "QuickFX 控制 BEYOND 原生效果；不是 Studio 圖形編輯器。"
                : effectMode === "source"
                ? "先建立 Point、Line、圖形，再進入 FX 編輯；兩個編輯器使用同一份 Studio 資料。"
                : "Rust FX 透過 BEYOND SDK 預覽；要寫進既有原生 Cue，請到下一步選擇原生 Frame Update。")
              : flowStep === "adjust"
                ? "調整已選雷射／群組的即時參數；選取不會因為切換步驟而消失。"
              : be.name === "Windows / BEYOND native"
                ? "原生 Cue 需要明確選擇 Frame／動畫 Update；Studio Store 不會寫入原廠。"
                : "選擇 Cue 再播放、編輯或儲存。"}
            </span>
            <div className="flow-actions">
              {flowStep !== "position" &&
                <button type="button" onClick={previousFlow}>上一步</button>}
              {flowStep === "position" &&
                <button type="button" onClick={() => { setFlowStep("effect"); setEffectMode("quick"); }}>
                  直接使用 QuickFX
                </button>}
              {flowStep === "effect" && effectMode === "quick" &&
                <button type="button" onClick={() => setEffectMode("source")}>
                  改做 Point／Line
                </button>}
              {flowStep !== "cue" &&
                <button type="button" className="primary" onClick={nextFlow}>{nextLabel}</button>}
              {flowStep === "cue" &&
                <button type="button" onClick={() => setPage("cues")}>開啟完整 Cue 編輯</button>}
            </div>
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
