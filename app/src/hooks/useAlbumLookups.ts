import { useRef, useState } from "react";
import {
  lookUpAlbum,
  lookUpCover,
  lookUpGenres,
  lookUpLyrics,
  measureVolume,
} from "../api/musicVarnisher.ts";
import type {
  CoverOption,
  LyricsQuery,
  LyricsRef,
  MeasuredGain,
  SearchedSong,
} from "../types/musicVarnisher.ts";
import { errorText, message, type Text } from "../i18n/message.ts";

export type LookupKind = "album" | "cover" | "lyrics" | "volume" | "genres";

interface Answer {
  /** Passes the result on, null if nothing was found */
  apply: (() => void) | null;
  /** Tells what was searched, also if nothing was found */
  report?: () => void;
  message: Text | null;
  serviceFailed: boolean;
  cacheProblem: Text | null;
}

interface QueuedLookup {
  kind: LookupKind;
  id: string;
  label: string;
  look: () => Promise<Answer>;
  isSkipped: boolean;
}

export interface LookupState {
  status: "pending" | "found" | "failed";
  /** Why it failed, or details about what was found */
  message: Text | null;
}

export interface LookupProgress {
  kind: LookupKind;
  done: number;
  total: number;
  folder: string;
}

export type LookupStates = Record<string, LookupState>;

/** After this many failures in a row the service is considered unreachable. */
const MAX_SERVICE_FAILURES = 2;

function keyOf(kind: LookupKind, id: string): string {
  return `${kind}:${id}`;
}

/** As in "−6.52 dB" */
export function formatGain(hundredths: number): string {
  const sign = hundredths < 0 ? "−" : "+";
  return `${sign}${(Math.abs(hundredths) / 100).toFixed(2)} dB`;
}

export function lookupState(
  states: LookupStates,
  kind: LookupKind,
  id: string
): LookupState | undefined {
  return states[keyOf(kind, id)];
}

/**
 * Looks up albums, covers and lyrics online one by one in the background, as the service allows only
 * about one search per second. Results are reported as they arrive, more can be added while it
 * is running, and it can be stopped at any time.
 *
 * Measuring the volume uses a queue of its own, as it doesn't wait for a service. `onCancel`
 * stops the work that is still running in the background.
 */
export function useAlbumLookups(cacheFile: string, onCancel?: () => void) {
  const [states, setStates] = useState<LookupStates>({});
  const [progress, setProgress] = useState<LookupProgress | null>(null);
  const [problem, setProblem] = useState<Text | null>(null);
  // Cancelling makes the request that is still running outdated
  const currentRun = useRef<number>(0);
  const isRunning = useRef<boolean>(false);
  const queue = useRef<QueuedLookup[]>([]);
  const active = useRef<QueuedLookup | null>(null);
  const done = useRef<number>(0);

  /** Stops, and forgets everything except for what was already found. */
  function cancel() {
    if (isRunning.current) onCancel?.();
    currentRun.current += 1;
    isRunning.current = false;
    queue.current = [];
    active.current = null;
    done.current = 0;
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

  /** The user decided it, or what was searched for has changed. */
  function skip(kind: LookupKind, id: string) {
    for (const lookup of [...queue.current, active.current]) {
      if (lookup?.kind === kind && lookup.id === id) lookup.isSkipped = true;
    }
    setStates((prev) => {
      const rest = { ...prev };
      delete rest[keyOf(kind, id)];
      return rest;
    });
  }

  async function run() {
    isRunning.current = true;
    const thisRun = currentRun.current;
    let failuresInARow = 0;
    for (;;) {
      const lookup = queue.current.shift();
      if (!lookup) break;
      if (lookup.isSkipped) {
        done.current += 1;
        continue;
      }
      active.current = lookup;
      setProgress({
        kind: lookup.kind,
        done: done.current,
        total: done.current + queue.current.length + 1,
        folder: lookup.label,
      });

      let answer: Answer;
      try {
        answer = await lookup.look();
      } catch (err) {
        answer = {
          apply: null,
          message: errorText(err),
          serviceFailed: false,
          cacheProblem: null,
        };
      }
      if (currentRun.current !== thisRun) return;
      active.current = null;
      done.current += 1;
      if (answer.cacheProblem) setProblem(answer.cacheProblem);

      if (!lookup.isSkipped) {
        const state: LookupState = answer.apply
          ? { status: "found", message: answer.message }
          : { status: "failed", message: answer.message };
        setStates((prev) => ({
          ...prev,
          [keyOf(lookup.kind, lookup.id)]: state,
        }));
        answer.report?.();
        answer.apply?.();
      }

      failuresInARow = answer.serviceFailed ? failuresInARow + 1 : 0;
      if (failuresInARow === MAX_SERVICE_FAILURES) {
        cancel();
        setProblem(
          message("lookup.stopped", {
            reason: answer.message ?? message("lookup.unknownReason"),
          })
        );
        return;
      }
    }
    isRunning.current = false;
    done.current = 0;
    setProgress(null);
  }

  function enqueue(lookups: Omit<QueuedLookup, "isSkipped">[]) {
    if (lookups.length === 0) return;
    for (const { kind, id } of lookups) skip(kind, id);
    queue.current.push(...lookups.map((l) => ({ ...l, isSkipped: false })));
    setStates((prev) => ({
      ...prev,
      ...Object.fromEntries(
        lookups.map(({ kind, id }): [string, LookupState] => [
          keyOf(kind, id),
          { status: "pending", message: null },
        ])
      ),
    }));
    if (!isRunning.current) void run();
  }

  function findAlbums(
    parentFolder: string,
    folders: { id: string; name: string }[],
    onFound: (id: string, album: string) => void
  ) {
    enqueue(
      folders.map(({ id, name }) => ({
        kind: "album",
        id,
        label: name,
        look: async () => {
          const { album, ...rest } = await lookUpAlbum(
            parentFolder,
            name,
            cacheFile
          );
          return { ...rest, apply: album ? () => onFound(id, album) : null };
        },
      }))
    );
  }

  function findCovers(
    albums: { id: string; artist: string; album: string }[],
    onFound: (id: string, cover: CoverOption) => void,
    retry = false
  ) {
    enqueue(
      albums.map(({ id, artist, album }) => ({
        kind: "cover",
        id,
        label: album,
        look: async () => {
          const { cover, ...rest } = await lookUpCover(
            artist,
            album,
            cacheFile,
            retry
          );
          return {
            ...rest,
            cacheProblem: null,
            apply: cover ? () => onFound(id, cover) : null,
          };
        },
      }))
    );
  }

  /** Only for albums, as the songs of a playlist each have their own genres. */
  function findGenres(
    parentFolder: string,
    albums: { id: string; artist: string; album: string }[],
    minVotes: number,
    onFound: (id: string, genres: string[]) => void,
    onSearched: (id: string, isMissing: boolean) => void
  ) {
    enqueue(
      albums.map(({ id, artist, album }) => ({
        kind: "genres",
        id,
        label: album,
        look: async () => {
          const { genres, fromArtist, isOwn, message: reason, serviceFailed } =
            await lookUpGenres(
              artist,
              album,
              cacheFile,
              minVotes,
              parentFolder,
              id
            );
          const found = genres.join(", ");
          return {
            message:
              genres.length === 0
                ? reason
                : fromArtist
                  ? message("lookup.artistGenres", { genres: found })
                  : found,
            serviceFailed,
            cacheProblem: null,
            apply: genres.length > 0 ? () => onFound(id, genres) : null,
            report:
              serviceFailed || isOwn
                ? undefined
                : () => onSearched(id, genres.length === 0),
          };
        },
      }))
    );
  }

  /** All songs of a folder are one lookup. */
  function findLyrics(
    parentFolder: string,
    folders: { id: string; name: string; tracks: LyricsQuery[] }[],
    onFound: (id: string, found: Record<string, LyricsRef>) => void,
    onSearched: (id: string, songs: SearchedSong[]) => void
  ) {
    enqueue(
      folders.map(({ id, name, tracks }) => ({
        kind: "lyrics",
        id,
        label: name,
        look: async () => {
          const { found, songs, ...rest } = await lookUpLyrics(
            parentFolder,
            name,
            tracks,
            cacheFile
          );
          const hasFound = Object.keys(found).length > 0;
          return {
            ...rest,
            cacheProblem: null,
            apply: hasFound ? () => onFound(id, found) : null,
            report: () => onSearched(id, songs),
          };
        },
      }))
    );
  }

  /** All songs of a folder are measured together. */
  function measureVolumes(
    owner: string,
    parentFolder: string,
    folders: { id: string; name: string }[],
    onMeasured: (id: string, measured: MeasuredGain) => void
  ) {
    enqueue(
      folders.map(({ id, name }) => ({
        kind: "volume",
        id,
        label: name,
        look: async () => {
          const measured = await measureVolume(owner, parentFolder, name);
          return {
            apply: measured ? () => onMeasured(id, measured) : null,
            message: measured
              ? formatGain(measured.gain.gainHundredths)
              : message("lookup.measuringStopped"),
            serviceFailed: false,
            cacheProblem: null,
          };
        },
      }))
    );
  }

  return {
    states,
    measureVolumes,
    progress,
    problem,
    findAlbums,
    findCovers,
    findGenres,
    findLyrics,
    cancel,
    reset,
    skip,
  };
}

export type AlbumLookups = ReturnType<typeof useAlbumLookups>;
