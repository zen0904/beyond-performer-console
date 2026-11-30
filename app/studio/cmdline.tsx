"use client";
// MA-style command line + touch keypad. Parses short syntax into Commands.
//   1 thru 4 + 6 - 2      select lasers          group odd / g 2      select group
//   color 3 / p pos 2     apply preset           at 50                brightness %
//   cue 5 / go 5          play cue               off 5                stop cue
//   store cue 7 / store color 9 / update cue 7   delete cue 3
//   clear / undo / redo / page 2 / blackout
import React, { useState } from "react";
import type { Command } from "./backend";
import type { PoolKind, StudioState } from "./model";

const POOL_ALIAS: Record<string, PoolKind> = {
  p: "position", pos: "position", position: "position", c: "color", col: "color", color: "color",
  sh: "shape", shape: "shape", fx: "fx", z: "zone", zone: "zone", o: "output", out: "output", output: "output",
};

function parseIds(tokens: string[], start: number[]): number[] | null {
  let sel = [...start], mode: "+" | "-" = "+", i = 0, any = false;
  while (i < tokens.length) {
    const t = tokens[i];
    if (t === "+") { mode = "+"; i++; continue; }
    if (t === "-") { mode = "-"; i++; continue; }
    const a = Number(t);
    if (!Number.isFinite(a)) return null;
    let ids = [a];
    if (tokens[i + 1] === "thru" && Number.isFinite(Number(tokens[i + 2]))) {
      const b = Number(tokens[i + 2]);
      ids = Array.from({ length: Math.abs(b - a) + 1 }, (_, k) => Math.min(a, b) + k);
      i += 3;
    } else i++;
    sel = mode === "+" ? [...new Set([...sel, ...ids])] : sel.filter((x) => !ids.includes(x));
    any = true;
  }
  return any ? sel : null;
}

export function parseCommand(line: string, s: StudioState): { cmds: Command[]; error?: string } {
  const tokens = line.toLowerCase().replace(/([+-])/g, " $1 ").replace(/\bt\b/g, "thru").split(/\s+/).filter(Boolean);
  if (!tokens.length) return { cmds: [] };
  const [h, ...r] = tokens;
  const page = s.workspace.page;
  const num = (x?: string) => (x !== undefined && Number.isFinite(Number(x)) ? Number(x) : null);
  if (h === "clear") return { cmds: [{ t: "clear" }] };
  if (h === "undo" || h === "oops") return { cmds: [{ t: "undo" }] };
  if (h === "redo") return { cmds: [{ t: "redo" }] };
  if (h === "blackout") return { cmds: [{ t: "setSafety", patch: { blackout: !s.safety.blackout } }] };
  if (h === "page" && num(r[0])) return { cmds: [{ t: "setPage", page: num(r[0])! }] };
  if (h === "at" && num(r[0]) !== null) {
    if (!s.selection.length) return { cmds: [], error: "Select lasers first" };
    return { cmds: [{ t: "setAttr", ids: s.selection, attr: "bri", value: Math.max(0, Math.min(1, num(r[0])! / 100)) }] };
  }
  if (h === "group" || h === "g") {
    const g = s.groups.find((x) => x.name.toLowerCase() === r.join(" ") || x.id === r[0]) ?? s.groups[(num(r[0]) ?? 0) - 1];
    return g ? { cmds: [{ t: "selectLasers", ids: g.members }] } : { cmds: [], error: "No such group" };
  }
  if ((h === "cue" || h === "go") && num(r[0])) return { cmds: [{ t: "playCue", page, slot: num(r[0])!, how: "restart" }] };
  if (h === "off" && num(r[0])) return { cmds: [{ t: "stopCue", page, slot: num(r[0])! }] };
  if (h === "store" || h === "update" || h === "delete") {
    const [what, n] = r;
    if (what === "cue" && num(n)) {
      if (h === "delete") return { cmds: [{ t: "cueOp", op: "delete", page, slot: num(n)! }] };
      return { cmds: [{ t: "cueOp", op: h === "update" ? "update" : "store", page, slot: num(n)! }] };
    }
    if (what === "group" && h === "store") return { cmds: [{ t: "saveGroup", name: r.slice(1).join(" ") || `Group ${s.groups.length - 4}`, members: s.selection }] };
    const kind = POOL_ALIAS[what];
    if (kind && num(n)) {
      if (h === "delete") return { cmds: [{ t: "presetOp", kind, op: "delete", id: num(n)! }] };
      return { cmds: [{ t: "storePreset", kind, id: num(n)!, ids: s.selection }] };
    }
    return { cmds: [], error: "Store / Update / Delete what?" };
  }
  if (POOL_ALIAS[h] || h === "preset") {
    const kind = h === "preset" ? POOL_ALIAS[r[0]] : POOL_ALIAS[h];
    const n = num(h === "preset" ? r[1] : r[0]);
    if (kind && n) return { cmds: [{ t: "applyPreset", kind, id: n, ids: s.selection }] };
  }
  const ids = parseIds(tokens[0] === "laser" || tokens[0] === "fixture" ? tokens.slice(1) : tokens, tokens[0] === "+" || tokens[0] === "-" ? s.selection : []);
  if (ids) return { cmds: [{ t: "selectLasers", ids: ids.filter((i) => s.lasers.some((l) => l.id === i)) }] };
  return { cmds: [], error: `Unknown: ${line}` };
}

export function CommandLine({ s, send, keypad }: { s: StudioState; send: (c: Command) => void; keypad: boolean }) {
  const [line, setLine] = useState("");
  const [msg, setMsg] = useState("");
  const [open, setOpen] = useState(false);
  const run = (l = line) => {
    const { cmds, error } = parseCommand(l, s);
    if (error) { setMsg(error); return; }
    cmds.forEach(send);
    setMsg(l ? `✓ ${l}` : "");
    setLine("");
  };
  const key = (k: string) => {
    if (k === "Please") return run();
    if (k === "⌫") return setLine((x) => x.slice(0, -1).trimEnd());
    if (k === "Clear") { if (line) setLine(""); else send({ t: "clear" }); return; }
    const word = /^\d$/.test(k) || k === "." ? k : ` ${k.toLowerCase()} `;
    setLine((x) => (x + word).replace(/\s+/g, " ").replace(/^ /, ""));
  };
  const KEYS = ["Store", "Update", "Delete", "Group", "Preset", "Cue",
    "7", "8", "9", "Thru", "Color", "Pos",
    "4", "5", "6", "+", "Shape", "FX",
    "1", "2", "3", "-", "At", "Off",
    "Clear", "0", ".", "⌫", "Please", "Please"];
  return (
    <div className="cmdline-wrap">
      <div className="cmdline">
        <span className="cmd-prompt">[Studio]&gt;</span>
        <input value={line} placeholder="1 thru 4  ·  group odd  ·  color 3  ·  at 50  ·  store cue 7"
          onChange={(e) => setLine(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter") run(); if (e.key === "Escape") { setLine(""); send({ t: "clear" }); } }} />
        <span className="cmd-msg">{msg}</span>
        <button className="btn" onClick={() => send({ t: "undo" })}>Undo</button>
        <button className="btn" onClick={() => send({ t: "redo" })}>Redo</button>
        <button className="btn warn" onClick={() => send({ t: "clear" })} title="Selection, then programmer values">
          Clear{s.selection.length ? " sel" : Object.keys(s.touched).length ? " values" : ""}
        </button>
        {keypad && <button className={`btn ${open ? "on" : ""}`} onClick={() => setOpen(!open)}>Keypad</button>}
      </div>
      {keypad && open && (
        <div className="keypad">
          {KEYS.map((k, i) => (k === "Please" && KEYS[i - 1] === "Please") ? null : (
            <button key={i} className={`key ${k === "Please" ? "please" : ""} ${/^\d$|^\.$/.test(k) ? "num" : ""} ${k === "Store" || k === "Update" ? "store" : ""} ${k === "Delete" ? "danger" : ""}`}
              onClick={() => key(k)}>{k}</button>
          ))}
        </div>
      )}
    </div>
  );
}
