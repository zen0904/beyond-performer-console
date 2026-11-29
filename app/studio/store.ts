"use client";
import { useSyncExternalStore } from "react";
import { MockBackend, type Backend, type Command } from "./backend";
import type { StudioState } from "./model";

// One backend instance per page. Swap MockBackend for a real backend here;
// the UI never imports protocol code.
let backend: Backend | null = null;
export function getBackend(): Backend {
  if (!backend) backend = new MockBackend();
  return backend;
}

export function useStudio(): [StudioState, (c: Command) => void, Backend] {
  const b = getBackend();
  const s = useSyncExternalStore(
    (cb) => b.subscribe(cb),
    () => b.snapshot(),
    () => b.snapshot(),
  );
  return [s, (c) => b.send(c), b];
}
