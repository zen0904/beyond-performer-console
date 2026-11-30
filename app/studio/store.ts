"use client";
import { useSyncExternalStore } from "react";
import { MockBackend, type Backend, type Command } from "./backend";
import { LiveBackend } from "./live-backend";
import type { StudioState } from "./model";

// One backend instance for both touch and desktop. ?backend=mock opens the design preview.
let backend: Backend | null = null;
export function getBackend(): Backend {
  if (!backend) backend = typeof window !== "undefined" && new URLSearchParams(window.location.search).get("backend") === "mock"
    ? new MockBackend()
    : new LiveBackend();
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
