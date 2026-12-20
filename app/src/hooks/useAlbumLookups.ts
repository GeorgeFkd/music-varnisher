import { useRef, useState } from "react";
import { lookUpAlbum } from "../api/musicVarnisher.ts";

export interface LookupItem {
  id: string;
  /** Folder name inside the parent folder */
  folder: string;
}

export interface LookupState {
  status: "pending" | "found" | "failed";
  /** Why it failed */
  message: string | null;
}

export interface LookupProgress {
  done: number;
  total: number;
  folder: string;
}

/** After this many failures in a row the service is considered unreachable. */
const MAX_SERVICE_FAILURES = 2;

/**
 * Looks up albums online one by one in the background, as the service allows only about one
 * search per second. Results are reported as they arrive, and it can be stopped at any time.
 */
export function useAlbumLookups(cacheFile: string) {
  const [states, setStates] = useState<Record<string, LookupState>>({});
  const [progress, setProgress] = useState<LookupProgress | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  // Starting or cancelling makes everything that is still running outdated
  const currentRun = useRef<number>(0);
  const skipped = useRef<Set<string>>(new Set());

  /** Stops, and forgets everything except for what was already found. */
  function cancel() {
    currentRun.current += 1;
    setProgress(null);
    setStates((prev) =>
      Object.fromEntries(
        Object.entries(prev).filter(([, state]) => state.status !== "pending")
      )
    );
  }

  function reset() {
    cancel();
    setStates({});
    setProblem(null);
  }

  /** The user decided on an album, so the one that would be found is not needed. */
  function skip(id: string) {
    skipped.current.add(id);
    setStates((prev) => {
      const rest = { ...prev };
      delete rest[id];
      return rest;
    });
  }

  async function start(
    parentFolder: string,
    items: LookupItem[],
    onFound: (id: string, album: string) => void
  ) {
    reset();
    if (items.length === 0) return;
    const run = currentRun.current;
    skipped.current = new Set();
    setStates(
      Object.fromEntries(
        items.map(({ id }) => [id, { status: "pending", message: null }])
      )
    );

    let failuresInARow = 0;
    for (const [done, { id, folder }] of items.entries()) {
      if (skipped.current.has(id)) continue;
      setProgress({ done, total: items.length, folder });

      let album: string | null = null;
      let message: string | null;
      let serviceFailed = false;
      try {
        const result = await lookUpAlbum(parentFolder, folder, cacheFile);
        ({ album, message, serviceFailed } = result);
        if (currentRun.current === run && result.cacheProblem) {
          setProblem(result.cacheProblem);
        }
      } catch (err) {
        message = String(err);
      }
      if (currentRun.current !== run) return;

      if (!skipped.current.has(id)) {
        const state: LookupState = album
          ? { status: "found", message: null }
          : { status: "failed", message };
        setStates((prev) => ({ ...prev, [id]: state }));
        if (album) onFound(id, album);
      }

      failuresInARow = serviceFailed ? failuresInARow + 1 : 0;
      if (failuresInARow === MAX_SERVICE_FAILURES) {
        cancel();
        setProblem(`The online lookup was stopped: ${message}`);
        return;
      }
    }
    setProgress(null);
  }

  return { states, progress, problem, start, cancel, reset, skip };
}

export type AlbumLookups = ReturnType<typeof useAlbumLookups>;
