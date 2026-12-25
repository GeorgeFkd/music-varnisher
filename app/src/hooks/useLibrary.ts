import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  checkLibrary,
  checkLibraryFolder,
  copyToDestination,
  recordMissing,
  repairInPlace,
  stopMeasuringVolume,
} from "../api/musicVarnisher.ts";
import type {
  CheckSettings,
  ExecuteProgress,
  Fix,
  FixKind,
  FolderReport,
  FolderSearch,
  GlobalSettings,
  RepairDecisions,
  RepairResult,
  SettingsFile,
  TrackEdit,
} from "../types/musicVarnisher.ts";
import i18n from "../i18n/index.ts";
import { errorText, type Text } from "../i18n/message.ts";
import { useAlbumLookups, type LookupKind } from "./useAlbumLookups.ts";
import type { MusicVarnisher } from "./useMusicVarnisher.ts";

/** "fine": nothing to do, "ready": all fixes are obvious or decided, "choice": one is undecided */
export type FolderState = "fine" | "ready" | "choice";

export interface LibraryFolder {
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

/** Fixes that change something, or that need a choice. */
export function problemCount(report: FolderReport): number {
  return report.fixes.filter((fix) => !isOnlyOffered(fix)).length;
}

export function folderState(report: FolderReport): FolderState {
  if (report.fixes.some((fix) => fix.needsChoice)) return "choice";
  if (problemCount(report) > 0 || report.unreadable.length > 0) return "ready";
  return "fine";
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
  tracks: {},
  destination: null,
};

const NO_SEARCH: FolderSearch = {
  artist: null,
  album: null,
  genresMissing: null,
  songs: [],
};

const NO_EDIT: TrackEdit = { title: null, number: null, leftOut: false };

/** Fixes, and what was typed in, which is written without being a problem. */
export function hasChanges({ report, decisions }: LibraryFolder): boolean {
  return (
    report.fixes.some((fix) => fix.enabled) ||
    Object.values(decisions.tracks).some(
      (t) => !t.leftOut && (t.title !== null || t.number !== null)
    )
  );
}

function hasSongs({ report }: LibraryFolder): boolean {
  return report.unreadable.length > 0 || report.songs.some((s) => !s.leftOut);
}

function enabledActions(global: GlobalSettings): string[] {
  return global.plugins.filter((p) => p.enabled).map((p) => p.name);
}

/** Who measures the volume, to stop it */
const OWNER = "library";

/** The actions that have to be on for a lookup */
const LOOKUP_ACTIONS: [LookupKind, string[]][] = [
  ["album", ["album_tagging", "album_lookup"]],
  ["cover", ["cover_art", "cover_lookup"]],
  ["lyrics", ["lyrics_lookup"]],
  ["genres", ["genre_lookup"]],
  ["volume", ["volume_normalisation"]],
];

function lookupsThatAreOn(actions: string[]): LookupKind[] {
  return LOOKUP_ACTIONS.filter(([, needed]) =>
    needed.every((action) => actions.includes(action))
  ).map(([kind]) => kind);
}

const STATE_ORDER: FolderState[] = ["choice", "ready", "fine"];

export interface WriteResult extends RepairResult {
  inPlace: boolean;
}

/** The check that is shown, with the settings it was made with. */
interface CheckInfo {
  libraryFolder: string;
  settings: CheckSettings;
}

/** `onMissingChanged` is called when the list of the Repair page has changed. */
export function useLibrary(mv: MusicVarnisher, onMissingChanged: () => void) {
  const [check, setCheck] = useState<CheckInfo | null>(null);
  const [folders, setFolders] = useState<LibraryFolder[]>([]);
  const lookups = useAlbumLookups(mv.albumCacheFile);
  const measuring = useAlbumLookups(
    mv.albumCacheFile,
    () => void stopMeasuringVolume(OWNER)
  );
  // The current folders for lookups, which finish long after they were started
  const latestFolders = useRef<LibraryFolder[]>([]);
  const latestCheck = useRef<CheckInfo | null>(null);
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [pendingChecks, setPendingChecks] = useState<number>(0);
  const [progress, setProgress] = useState<ExecuteProgress | null>(null);
  const [result, setResult] = useState<WriteResult | null>(null);
  const [errorMessage, setErrorMessage] = useState<Text | null>(null);
  // Only the answer to the last decision of a folder counts
  const latestRequest = useRef<Record<string, number>>({});
  // The names that covers were already searched with
  const searchedCovers = useRef<Record<string, string>>({});
  const searchedLyrics = useRef<Record<string, string>>({});
  const searchedGenres = useRef<Record<string, string>>({});
  const searchedAlbums = useRef<Set<string>>(new Set());
  // What the lookups answered, for the list of the Repair page
  const searches = useRef<Record<string, FolderSearch>>({});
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
    update: (previous: LibraryFolder[]) => LibraryFolder[]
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
    searchedAlbums.current = new Set();
    searchedCovers.current = {};
    searchedLyrics.current = {};
    searchedGenres.current = {};
    searches.current = {};
    setIgnored({});
    updateCheck(null);
    updateFolders(() => []);
    setResult(null);
    setErrorMessage(null);
  }

  /** Songs that are copied are only listed once the copies exist. */
  function recordSearch(name: string, patch: Partial<FolderSearch>) {
    const search = { ...NO_SEARCH, ...searches.current[name], ...patch };
    searches.current[name] = search;
    const info = latestCheck.current;
    if (!info?.settings.inPlace) return;
    recordMissing(info.libraryFolder, name, search)
      .then(onMissingChanged)
      .catch((err) => setErrorMessage(errorText(err)));
  }

  function isLookupOn(kind: LookupKind): boolean {
    const actions = latestCheck.current?.settings.actions ?? [];
    return lookupsThatAreOn(actions).includes(kind);
  }

  function forgetSearch(name: string, patch: Partial<FolderSearch>) {
    const search = searches.current[name];
    if (search) searches.current[name] = { ...search, ...patch };
  }

  /** Stops a lookup that wasn't finished, so that it can be started again later. */
  function forgetLookup(kind: LookupKind, name: string) {
    (kind === "volume" ? measuring : lookups).skip(kind, name);
    if (kind === "album") searchedAlbums.current.delete(name);
    if (kind === "cover") delete searchedCovers.current[name];
    if (kind === "genres") {
      delete searchedGenres.current[name];
      forgetSearch(name, { genresMissing: null });
    }
    if (kind === "lyrics") {
      delete searchedLyrics.current[name];
      forgetSearch(name, { songs: [] });
    }
    if (kind === "volume") measuredFolders.current.delete(name);
  }

  /** Looks for the covers of albums that have none, once for every name. */
  function findMissingCovers(reports: { name: string; report: FolderReport }[]) {
    if (!isLookupOn("cover")) return;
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
    const libraryFolder = latestCheck.current?.libraryFolder;
    if (!libraryFolder || !isLookupOn("genres")) return;
    const albums: { id: string; artist: string; album: string }[] = [];
    for (const { name, report } of reports) {
      // Only set for albums, as the songs of a playlist each have their own genres
      const query = report.coverSearch;
      const key = JSON.stringify(query);
      if (!query || searchedGenres.current[name] === key) continue;
      searchedGenres.current[name] = key;
      albums.push({ id: name, ...query });
    }
    lookups.findGenres(
      libraryFolder,
      albums,
      mv.global.genreMinVotes,
      (name, genres) => void recheck(name, { onlineGenres: genres }),
      (name, genresMissing) => {
        const names = albums.find((a) => a.id === name);
        recordSearch(name, {
          artist: names?.artist ?? null,
          album: names?.album ?? null,
          genresMissing,
        });
      }
    );
  }

  /** Looks for the lyrics of songs without timed ones, once for the same names. */
  function findMissingLyrics(reports: { name: string; report: FolderReport }[]) {
    const libraryFolder = latestCheck.current?.libraryFolder;
    if (!libraryFolder || !isLookupOn("lyrics")) return;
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
      (name, found) => void recheck(name, { onlineLyrics: found }),
      (name, songs) => recordSearch(name, { songs })
    );
  }

  /** Measures the albums whose songs don't all have the same volume tags. */
  function measureMissingVolumes(
    reports: { name: string; report: FolderReport }[]
  ) {
    const libraryFolder = latestCheck.current?.libraryFolder;
    if (!libraryFolder || !isLookupOn("volume")) return;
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

  async function pickSource() {
    const selected = await open({
      directory: true,
      title: i18n.t("library.selectSource"),
    });
    if (typeof selected !== "string" || selected.length === 0) return;
    mv.setSourceFolder(selected);
    clearCheck();
  }

  async function pickDestination() {
    const selected = await open({
      directory: true,
      title: i18n.t("library.selectDestination"),
    });
    if (typeof selected !== "string" || selected.length === 0) return;
    mv.setDestinationFolder(selected);
    setResult(null);
  }

  /** The lookups that are enabled, for the folders that need them. */
  function startLookups(wanted: LibraryFolder[]) {
    const libraryFolder = latestCheck.current?.libraryFolder;
    if (wanted.length === 0 || !libraryFolder) return;
    if (isLookupOn("album")) {
      const albums = wanted.filter(
        ({ name, report, decisions }) =>
          report.isAlbumMissing &&
          !decisions.onlineAlbum &&
          !searchedAlbums.current.has(name)
      );
      for (const { name } of albums) searchedAlbums.current.add(name);
      lookups.findAlbums(
        libraryFolder,
        albums.map(({ name }) => ({ id: name, name })),
        (name, album) => void recheck(name, { onlineAlbum: album })
      );
    }
    findMissingCovers(wanted.filter((f) => !f.decisions.onlineCover));
    findMissingGenres(wanted.filter((f) => !f.decisions.onlineGenres));
    findMissingLyrics(wanted);
    measureMissingVolumes(wanted.filter((f) => !f.decisions.measuredGain));
  }

  async function runCheck() {
    clearCheck();
    setIsBusy(true);
    const libraryFolder = mv.sourceFolder;
    const settings: CheckSettings = {
      libraryFolder,
      inPlace: mv.inPlace,
      actions: enabledActions(mv.global),
      noiseWords: mv.global.noiseWords,
      tagRules: mv.global.tagRules,
    };
    try {
      const found = await checkLibrary(settings, {});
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
      updateCheck({ libraryFolder, settings });

      // Not awaited, so the problems can be solved in the meantime
      startLookups(latestFolders.current);
    } catch (err) {
      setErrorMessage(errorText(err));
    } finally {
      setIsBusy(false);
      setProgress(null);
    }
  }

  /** An open check follows the options, without checking it again by hand. */
  function toggleAction(name: string) {
    mv.toggleGlobalPlugin(name);
    const actions = enabledActions(mv.global);
    void changeSettings({
      actions: actions.includes(name)
        ? actions.filter((action) => action !== name)
        : [...actions, name],
    });
  }

  /** Applies the imported settings to an open check as well. */
  function importSettings(file: SettingsFile) {
    mv.importSettings(file);
    const imported = file.librarySettings?.actions ?? {};
    const { noiseWords, tagRules } = file.settings ?? {};
    void changeSettings({
      actions: mv.global.plugins
        .filter((p) => imported[p.name] ?? p.enabled)
        .map((p) => p.name),
      ...(noiseWords && { noiseWords }),
      ...(tagRules && { tagRules }),
    });
  }

  function setInPlace(inPlace: boolean) {
    mv.setInPlace(inPlace);
    void changeSettings({ inPlace });
  }

  /** Applies the settings to all folders, and keeps what was already decided. */
  async function changeSettings(patch: Partial<CheckSettings>) {
    if (!check) return;
    const settings = { ...check.settings, ...patch };
    setResult(null);
    setErrorMessage(null);
    setIsBusy(true);
    // Used by lookups that finish from now on. Earlier answers are outdated.
    updateCheck({ ...check, settings });
    const stillOn = lookupsThatAreOn(settings.actions);
    const switchedOff = lookupsThatAreOn(check.settings.actions).filter(
      (kind) => !stillOn.includes(kind)
    );
    const requests: Record<string, number> = {};
    for (const { name } of latestFolders.current) {
      for (const kind of switchedOff) forgetLookup(kind, name);
      requests[name] = (latestRequest.current[name] ?? 0) + 1;
    }
    latestRequest.current = { ...requests };
    try {
      const found = await checkLibrary(
        settings,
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
      if (settings.inPlace && !check.settings.inPlace) {
        for (const name of Object.keys(searches.current)) {
          if (!ignored[name]) recordSearch(name, {});
        }
      }
      startLookups(latestFolders.current.filter((f) => !ignored[f.name]));
    } catch (err) {
      // The folders would not match the setting anymore
      clearCheck();
      setErrorMessage(errorText(err));
    } finally {
      setIsBusy(false);
      setProgress(null);
    }
  }

  function folderNamed(name: string): LibraryFolder | undefined {
    return latestFolders.current.find((f) => f.name === name);
  }

  function decide(name: string, patch: Partial<RepairDecisions>) {
    if (!check) return;
    const { tracks } = folderNamed(name)?.decisions ?? NO_DECISIONS;
    // Lyrics were searched with the old titles
    const changesTitles = Object.entries(patch.tracks ?? {}).some(
      ([file, edit]) => edit.title !== (tracks[file]?.title ?? null)
    );
    if (patch.album || patch.kind === "playlist") lookups.skip("album", name);
    if (patch.cover || patch.kind === "playlist") lookups.skip("cover", name);
    if ("album" in patch || "artist" in patch) {
      // It was searched with the old names
      lookups.skip("cover", name);
      patch = { ...patch, onlineCover: null };
      delete searchedCovers.current[name];
    }
    if ("album" in patch || "artist" in patch || patch.kind) {
      forgetLookup("genres", name);
      patch = { ...patch, onlineGenres: null };
    }
    if ("artist" in patch || patch.kind || changesTitles) {
      forgetLookup("lyrics", name);
      patch = { ...patch, onlineLyrics: {} };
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
        info.settings,
        name,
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

  function editSong(name: string, file: string, patch: Partial<TrackEdit>) {
    const tracks = folderNamed(name)?.decisions.tracks ?? {};
    const edit = { ...NO_EDIT, ...tracks[file], ...patch };
    decide(name, { tracks: { ...tracks, [file]: edit } });
  }

  /** What is written. In place, folders without changes are left out. */
  const foldersToWrite = folders.filter(
    (f) =>
      !ignored[f.name] &&
      (mv.inPlace ? hasChanges(f) || folderState(f.report) !== "fine" : hasSongs(f))
  );

  function decisionsToApply(): Record<string, RepairDecisions> {
    return Object.fromEntries(
      foldersToWrite.map((f) => [f.name, f.decisions])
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
        for (const [kind] of LOOKUP_ACTIONS) forgetLookup(kind, name);
      } else if (!next[name] && ignored[name]) {
        included.push(folder);
      }
    }
    setIgnored(next);
    startLookups(included);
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
    const query = folderNamed(name)?.report.coverSearch;
    if (!query) return;
    searchedCovers.current[name] = JSON.stringify(query);
    lookups.findCovers(
      [{ id: name, ...query }],
      (found, cover) => void recheck(found, { onlineCover: cover }),
      true
    );
  }

  /** Copies to the destination, or changes the library. */
  async function write() {
    if (!check) return;
    const { settings } = check;
    setErrorMessage(null);
    setResult(null);
    setIsBusy(true);
    try {
      const videos = mv.officialVideosFile;
      const decisions = decisionsToApply();
      const searched = Object.fromEntries(
        Object.entries(searches.current).filter(([name]) => name in decisions)
      );
      const written = settings.inPlace
        ? await repairInPlace(settings, decisions, searched, videos)
        : await copyToDestination(
            settings,
            mv.global.destinationFolder,
            decisions,
            searched,
            videos
          );
      // What was checked has changed
      if (settings.inPlace) clearCheck();
      onMissingChanged();
      setResult({ ...written, inPlace: settings.inPlace });
    } catch (err) {
      setErrorMessage(errorText(err));
    } finally {
      setIsBusy(false);
      setProgress(null);
    }
  }

  /** The Repair page has changed songs of this folder. */
  async function folderChanged(folder: string) {
    const clean = (path: string) => path.replaceAll("\\", "/").replace(/\/+$/, "");
    const root = clean(latestCheck.current?.libraryFolder ?? "");
    const name = clean(folder).slice(root.length + 1);
    if (!root || clean(folder) !== `${root}/${name}` || !folderNamed(name)) return;
    // It was measured with the files as they were
    forgetLookup("volume", name);
    await recheck(name, { measuredGain: null });
    const changed = folderNamed(name);
    if (changed && !ignored[name]) measureMissingVolumes([changed]);
  }

  function isActionOn(name: string): boolean {
    return check?.settings.actions.includes(name) ?? false;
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
    errorMessage,
    pickSource,
    pickDestination,
    runCheck,
    isActionOn,
    folderChanged,
    toggleAction,
    importSettings,
    setInPlace,
    editSong,
    foldersToWrite,
    decide,
    choose,
    toggleFix,
    write,
    ignored,
    setFolderIgnored,
    ignoreAllBut,
    ignoreOnly,
    includeAll,
    searchCover,
  };
}

export type Library = ReturnType<typeof useLibrary>;
