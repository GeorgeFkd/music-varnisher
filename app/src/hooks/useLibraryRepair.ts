import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  checkLibrary,
  checkLibraryFolder,
  createRepairedCopy,
  repairInPlace,
  stopMeasuringVolume,
} from "../api/musicVarnisher.ts";
import type {
  ExecuteProgress,
  Fix,
  FixKind,
  FolderReport,
  InPlaceResult,
  LibraryCheck,
  RepairDecisions,
  RepairResult,
  TagRule,
} from "../types/musicVarnisher.ts";
import i18n from "../i18n/index.ts";
import { errorText, type Text } from "../i18n/message.ts";
import { useAlbumLookups } from "./useAlbumLookups.ts";
import {
  isPluginOn,
  usesTrackVolume,
  type MusicVarnisher,
} from "./useMusicVarnisher.ts";

/** "fine": nothing to do, "ready": all fixes are obvious or decided, "choice": one is undecided */
export type FolderState = "fine" | "ready" | "choice";

export interface RepairFolderEntry {
  name: string;
  report: FolderReport;
  decisions: RepairDecisions;
  /** The state after the check. Used for the order, so folders don't jump around. */
  initialState: FolderState;
}

/** A cover that is only offered, while the tracks keep the one they share. */
function isOnlyOffered(fix: Fix): boolean {
  return fix.cover !== null && fix.changes.length === 0 && !fix.needsChoice;
}

export function folderState(report: FolderReport): FolderState {
  if (report.fixes.some((fix) => fix.needsChoice)) return "choice";
  const problems = report.fixes.filter((fix) => !isOnlyOffered(fix));
  if (problems.length > 0 || report.unreadable.length > 0) return "ready";
  return "fine";
}

/** Fixes that change something, or that need a choice. */
export function problemCount(report: FolderReport): number {
  return report.fixes.filter((fix) => !isOnlyOffered(fix)).length;
}

const NO_DECISIONS: RepairDecisions = {
  kind: null,
  artist: null,
  album: null,
  numbering: null,
  onlineAlbum: null,
  cover: null,
  onlineCover: null,
  onlineLyrics: {},
  onlineGenres: null,
  measuredGain: null,
  skipped: [],
};

/** Measuring on this page doesn't stop when the Library page stops its own */
const OWNER = "repair";

const STATE_ORDER: FolderState[] = ["choice", "ready", "fine"];

/** The check that is shown, with the settings it was made with. */
interface CheckInfo {
  libraryFolder: string;
  noiseWords: string[];
  uniformNames: boolean;
  /** Also the volume tags of each song */
  trackVolume: boolean;
  tagRules: TagRule[];
  copyName: string;
  totalBytes: number;
}

export function useLibraryRepair(mv: MusicVarnisher) {
  const [check, setCheck] = useState<CheckInfo | null>(null);
  const [folders, setFolders] = useState<RepairFolderEntry[]>([]);
  const lookups = useAlbumLookups(mv.albumCacheFile);
  const measuring = useAlbumLookups(
    mv.albumCacheFile,
    () => void stopMeasuringVolume(OWNER)
  );
  // The current folders for lookups, which finish long after they were started
  const latestFolders = useRef<RepairFolderEntry[]>([]);
  const latestCheck = useRef<CheckInfo | null>(null);
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [pendingChecks, setPendingChecks] = useState<number>(0);
  const [progress, setProgress] = useState<ExecuteProgress | null>(null);
  const [result, setResult] = useState<RepairResult | null>(null);
  const [inPlaceResult, setInPlaceResult] = useState<InPlaceResult | null>(
    null
  );
  const [errorMessage, setErrorMessage] = useState<Text | null>(null);
  // Only the answer to the last decision of a folder counts
  const latestRequest = useRef<Record<string, number>>({});
  // The names that covers were already searched with
  const searchedCovers = useRef<Record<string, string>>({});
  const searchedLyrics = useRef<Record<string, string>>({});
  const searchedGenres = useRef<Record<string, string>>({});
  // Measured once per check, as the songs don't change in the meantime
  const measuredFolders = useRef<Set<string>>(new Set());
  // Folders that are left out of lookups and repairing
  const [ignored, setIgnored] = useState<Record<string, boolean>>({});

  useEffect(() => {
    const unlisten = listen<ExecuteProgress>("repair-progress", (event) => {
      setProgress(event.payload);
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  function updateFolders(
    update: (previous: RepairFolderEntry[]) => RepairFolderEntry[]
  ) {
    latestFolders.current = update(latestFolders.current);
    setFolders(latestFolders.current);
  }

  function updateCheck(info: CheckInfo | null) {
    latestCheck.current = info;
    setCheck(info);
  }

  function clearCheck() {
    lookups.reset();
    measuring.reset();
    measuredFolders.current = new Set();
    latestRequest.current = {};
    searchedCovers.current = {};
    searchedLyrics.current = {};
    searchedGenres.current = {};
    setIgnored({});
    updateCheck(null);
    updateFolders(() => []);
    setResult(null);
    setInPlaceResult(null);
    setErrorMessage(null);
  }

  /** Looks for the covers of albums that have none, once for every name. */
  function findMissingCovers(reports: { name: string; report: FolderReport }[]) {
    if (
      !isPluginOn(mv.global, "cover_art") ||
      !isPluginOn(mv.global, "cover_lookup")
    ) {
      return;
    }
    const albums = [];
    for (const { name, report } of reports) {
      const key = JSON.stringify(report.coverQuery);
      if (!report.coverQuery || searchedCovers.current[name] === key) continue;
      searchedCovers.current[name] = key;
      albums.push({ id: name, ...report.coverQuery });
    }
    lookups.findCovers(
      albums,
      (name, cover) => void recheck(name, { onlineCover: cover })
    );
  }

  /** Looks for the genres of albums with known names, once for every name. */
  function findMissingGenres(reports: { name: string; report: FolderReport }[]) {
    if (!isPluginOn(mv.global, "genre_lookup")) return;
    const albums = [];
    for (const { name, report } of reports) {
      // Only set for albums, as the songs of a playlist each have their own genres
      const query = report.coverSearch;
      const key = JSON.stringify(query);
      if (!query || searchedGenres.current[name] === key) continue;
      searchedGenres.current[name] = key;
      albums.push({ id: name, ...query });
    }
    lookups.findGenres(
      albums,
      mv.global.genreMinVotes,
      (name, genres) => void recheck(name, { onlineGenres: genres })
    );
  }

  /** Looks for the lyrics of songs without timed ones, once for the same names. */
  function findMissingLyrics(reports: { name: string; report: FolderReport }[]) {
    const libraryFolder = latestCheck.current?.libraryFolder;
    if (!libraryFolder || !isPluginOn(mv.global, "lyrics_lookup")) return;
    const missing = [];
    for (const { name, report } of reports) {
      const songs = report.lyricsQueries;
      // The album only helps the search, so a new one is no reason to repeat it
      const key = JSON.stringify(songs.map((q) => [q.file, q.artist, q.title]));
      if (songs.length === 0 || searchedLyrics.current[name] === key) continue;
      searchedLyrics.current[name] = key;
      missing.push({ id: name, name, tracks: songs });
    }
    lookups.findLyrics(
      libraryFolder,
      missing,
      (name, found) => void recheck(name, { onlineLyrics: found })
    );
  }

  /** Measures the albums whose songs don't all have the same volume tags. */
  function measureMissingVolumes(
    reports: { name: string; report: FolderReport }[]
  ) {
    const libraryFolder = latestCheck.current?.libraryFolder;
    if (!libraryFolder || !isPluginOn(mv.global, "volume_normalisation")) return;
    const missing = [];
    for (const { name, report } of reports) {
      if (!report.needsVolume || measuredFolders.current.has(name)) continue;
      measuredFolders.current.add(name);
      missing.push({ id: name, name });
    }
    measuring.measureVolumes(
      OWNER,
      libraryFolder,
      missing,
      (name, measured) => void recheck(name, { measuredGain: measured })
    );
  }

  async function pickLibrary() {
    const selected = await open({ directory: true, title: i18n.t("repair.selectLibrary") });
    if (typeof selected !== "string" || selected.length === 0) return;
    mv.setRepairLibraryFolder(selected);
    clearCheck();
  }

  async function pickDestination() {
    const selected = await open({
      directory: true,
      title: i18n.t("repair.selectCopyFolderTitle"),
    });
    if (typeof selected !== "string" || selected.length === 0) return;
    mv.setRepairDestinationFolder(selected);
    setResult(null);
  }

  async function runCheck() {
    clearCheck();
    setIsBusy(true);
    const libraryFolder = mv.repairLibraryFolder;
    const trackVolume = usesTrackVolume(mv.global);
    try {
      const found: LibraryCheck = await checkLibrary(
        libraryFolder,
        mv.global.noiseWords,
        mv.repairUniformNames,
        trackVolume,
        mv.global.tagRules,
        {}
      );
      updateFolders(() =>
        found.folders
          .map(({ name, report }) => ({
            name,
            report,
            decisions: NO_DECISIONS,
            initialState: folderState(report),
          }))
          .sort(
            (a, b) =>
              STATE_ORDER.indexOf(a.initialState) -
                STATE_ORDER.indexOf(b.initialState) ||
              a.name.localeCompare(b.name)
          )
      );
      updateCheck({
        libraryFolder,
        noiseWords: mv.global.noiseWords,
        uniformNames: mv.repairUniformNames,
        trackVolume,
        tagRules: mv.global.tagRules,
        copyName: found.copyName,
        totalBytes: found.totalBytes,
      });

      // Not awaited, so the problems can be solved in the meantime
      lookups.findAlbums(
        libraryFolder,
        latestFolders.current
          .filter((f) => f.report.isAlbumMissing)
          .filter(() => isPluginOn(mv.global, "album_lookup"))
          .map(({ name }) => ({ id: name, name })),
        (name, album) => void recheck(name, { onlineAlbum: album })
      );
      findMissingCovers(latestFolders.current);
      findMissingGenres(latestFolders.current);
      findMissingLyrics(latestFolders.current);
      measureMissingVolumes(latestFolders.current);
    } catch (err) {
      setErrorMessage(errorText(err));
    } finally {
      setIsBusy(false);
      setProgress(null);
    }
  }

  /** Applies the setting to all folders, and keeps what was already decided. */
  async function setUniformNames(uniformNames: boolean) {
    mv.setRepairUniformNames(uniformNames);
    if (!check) return;
    setResult(null);
    setErrorMessage(null);
    setIsBusy(true);
    // Used by lookups that finish from now on. Earlier answers are outdated.
    updateCheck({ ...check, uniformNames });
    const requests: Record<string, number> = {};
    for (const { name } of latestFolders.current) {
      requests[name] = (latestRequest.current[name] ?? 0) + 1;
    }
    latestRequest.current = { ...requests };
    try {
      const found = await checkLibrary(
        check.libraryFolder,
        check.noiseWords,
        uniformNames,
        check.trackVolume,
        check.tagRules,
        Object.fromEntries(
          latestFolders.current.map((f) => [f.name, f.decisions])
        )
      );
      const reports = new Map(found.folders.map((f) => [f.name, f.report]));
      updateFolders((prev) =>
        prev.map((folder) => {
          const report = reports.get(folder.name);
          const isLatest =
            latestRequest.current[folder.name] === requests[folder.name];
          return report && isLatest ? { ...folder, report } : folder;
        })
      );
    } catch (err) {
      // The folders would not match the setting anymore
      clearCheck();
      setErrorMessage(errorText(err));
    } finally {
      setIsBusy(false);
      setProgress(null);
    }
  }

  function decide(name: string, patch: Partial<RepairDecisions>) {
    if (!check) return;
    if (patch.album || patch.kind === "playlist") lookups.skip("album", name);
    if (patch.cover || patch.kind === "playlist") lookups.skip("cover", name);
    if (patch.album || patch.artist) {
      // It was searched with the old names
      lookups.skip("cover", name);
      patch = { ...patch, onlineCover: null };
      delete searchedCovers.current[name];
    }
    if (patch.album || patch.artist || patch.kind) {
      lookups.skip("genres", name);
      patch = { ...patch, onlineGenres: null };
      delete searchedGenres.current[name];
    }
    if (patch.artist || patch.kind) {
      lookups.skip("lyrics", name);
      patch = { ...patch, onlineLyrics: {} };
      delete searchedLyrics.current[name];
    }
    setResult(null);
    setErrorMessage(null);
    void recheck(name, patch);
  }

  /** Changes what was decided for a folder and works out its fixes again. */
  async function recheck(name: string, patch: Partial<RepairDecisions>) {
    const info = latestCheck.current;
    const folder = latestFolders.current.find((f) => f.name === name);
    if (!info || !folder) return;
    const decisions = { ...folder.decisions, ...patch };
    const request = (latestRequest.current[name] ?? 0) + 1;
    latestRequest.current[name] = request;
    updateFolders((prev) =>
      prev.map((f) => (f.name === name ? { ...f, decisions } : f))
    );
    setPendingChecks((prev) => prev + 1);
    try {
      const report = await checkLibraryFolder(
        info.libraryFolder,
        name,
        info.noiseWords,
        info.uniformNames,
        info.trackVolume,
        info.tagRules,
        decisions
      );
      if (latestRequest.current[name] === request) {
        updateFolders((prev) =>
          prev.map((f) => (f.name === name ? { ...f, report } : f))
        );
        if (!decisions.cover) findMissingCovers([{ name, report }]);
        if (!decisions.onlineGenres) findMissingGenres([{ name, report }]);
        findMissingLyrics([{ name, report }]);
      }
    } catch (err) {
      setErrorMessage(errorText(err));
    } finally {
      setPendingChecks((prev) => prev - 1);
    }
  }

  /** Choosing something also ticks its fix. */
  function choose(
    name: string,
    fix: FixKind,
    choice: Partial<RepairDecisions>
  ) {
    const skipped = folders.find((f) => f.name === name)?.decisions.skipped;
    decide(name, {
      ...choice,
      skipped: (skipped ?? []).filter((kind) => kind !== fix),
    });
  }

  function toggleFix(name: string, fix: FixKind) {
    const skipped =
      folders.find((f) => f.name === name)?.decisions.skipped ?? [];
    decide(name, {
      skipped: skipped.includes(fix)
        ? skipped.filter((kind) => kind !== fix)
        : [...skipped, fix],
    });
  }

  /** The folders that are not in here stay as they are. */
  function decisionsToApply(): Record<string, RepairDecisions> {
    return Object.fromEntries(
      folders
        .filter((f) => folderState(f.report) !== "fine" && !ignored[f.name])
        .map((f) => [f.name, f.decisions])
    );
  }

  /**
   * Ignored folders stop their lookups. Folders that are included again are looked up again,
   * as their lookups may have been stopped.
   */
  function changeIgnored(next: Record<string, boolean>) {
    const included = [];
    for (const folder of latestFolders.current) {
      const { name } = folder;
      if (next[name] && !ignored[name]) {
        lookups.skip("album", name);
        lookups.skip("cover", name);
        lookups.skip("lyrics", name);
        lookups.skip("genres", name);
        measuring.skip("volume", name);
        delete searchedCovers.current[name];
        delete searchedGenres.current[name];
        delete searchedLyrics.current[name];
        measuredFolders.current.delete(name);
      } else if (!next[name] && ignored[name]) {
        included.push(folder);
      }
    }
    setIgnored(next);
    const libraryFolder = latestCheck.current?.libraryFolder;
    if (included.length === 0 || !libraryFolder) return;
    lookups.findAlbums(
      libraryFolder,
      included
        .filter((f) => f.report.isAlbumMissing && !f.decisions.onlineAlbum)
        .filter(() => isPluginOn(mv.global, "album_lookup"))
        .map(({ name }) => ({ id: name, name })),
      (name, album) => void recheck(name, { onlineAlbum: album })
    );
    findMissingCovers(included.filter((f) => !f.decisions.onlineCover));
    findMissingGenres(included.filter((f) => !f.decisions.onlineGenres));
    findMissingLyrics(included);
    measureMissingVolumes(included.filter((f) => !f.decisions.measuredGain));
  }

  function setFolderIgnored(name: string, isIgnored: boolean) {
    changeIgnored({ ...ignored, [name]: isIgnored });
  }

  function ignoreAllBut(name: string) {
    changeIgnored(
      Object.fromEntries(folders.map((f) => [f.name, f.name !== name]))
    );
  }

  function ignoreOnly(name: string) {
    changeIgnored({ [name]: true });
  }

  function includeAll() {
    changeIgnored({});
  }

  /** Asked for by the user, also if the folder has covers, and also if none was found lately. */
  function searchCover(name: string) {
    const folder = latestFolders.current.find((f) => f.name === name);
    const query = folder?.report.coverSearch;
    if (!query) return;
    searchedCovers.current[name] = JSON.stringify(query);
    lookups.findCovers(
      [{ id: name, ...query }],
      (found, cover) => void recheck(found, { onlineCover: cover }),
      true
    );
  }

  async function changeLibrary() {
    if (!check) return;
    setErrorMessage(null);
    setIsBusy(true);
    lookups.cancel();
    measuring.cancel();
    try {
      const changed = await repairInPlace(
        check.libraryFolder,
        check.noiseWords,
        check.uniformNames,
        check.trackVolume,
        check.tagRules,
        decisionsToApply(),
        mv.officialVideosFile
      );
      // What was checked has changed
      clearCheck();
      setInPlaceResult(changed);
    } catch (err) {
      setErrorMessage(errorText(err));
    } finally {
      setIsBusy(false);
      setProgress(null);
    }
  }

  async function createCopy() {
    if (!check) return;
    setErrorMessage(null);
    setResult(null);
    setIsBusy(true);
    try {
      setResult(
        await createRepairedCopy(
          check.libraryFolder,
          mv.repairDestinationFolder,
          check.noiseWords,
          check.uniformNames,
          check.trackVolume,
          check.tagRules,
          decisionsToApply(),
          mv.officialVideosFile
        )
      );
    } catch (err) {
      setErrorMessage(errorText(err));
    } finally {
      setIsBusy(false);
      setProgress(null);
    }
  }

  return {
    check,
    folders,
    isBusy,
    lookups,
    measuring,
    isUpdating: pendingChecks > 0,
    progress,
    result,
    inPlaceResult,
    errorMessage,
    pickLibrary,
    pickDestination,
    runCheck,
    setUniformNames,
    decide,
    choose,
    toggleFix,
    createCopy,
    changeLibrary,
    ignored,
    setFolderIgnored,
    ignoreAllBut,
    ignoreOnly,
    includeAll,
    searchCover,
  };
}

export type LibraryRepair = ReturnType<typeof useLibraryRepair>;
