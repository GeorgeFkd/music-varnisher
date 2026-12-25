import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  scanMusicFolder,
  calculatePlan,
  executePlan,
  loadConfig,
  removeArtistFromTracks,
  saveConfig,
  stopMeasuringVolume,
  type FolderScan,
} from "../api/musicVarnisher.ts";
import i18n, { applyLanguage } from "../i18n/index.ts";
import { errorText, message, type Text } from "../i18n/message.ts";
import { useAlbumLookups } from "./useAlbumLookups.ts";
import type {
  ExecuteProgress,
  FolderOverride,
  GlobalSettings,
  CoverChoice,
  CoverOption,
  LyricsRef,
  MeasuredGain,
  Plan,
  PlannedSubfolder,
  PlannedTrack,
  SettingsFile,
  TagRule,
} from "../types/musicVarnisher.ts";

const INITIAL_GLOBAL: GlobalSettings = {
  destinationFolder: "~/Music/Organized",
  plugins: [
    { name: "album_tagging", enabled: true, options: [] },
    { name: "album_lookup", enabled: false, options: [] },
    { name: "track_sorting", enabled: true, options: [] },
    { name: "artist_album_folders", enabled: false, options: [] },
    { name: "volume_normalisation", enabled: false, options: [] },
    { name: "track_volume", enabled: true, options: [] },
    { name: "cover_art", enabled: true, options: ["cover.jpg", "unify_tracks"] },
    { name: "cover_lookup", enabled: false, options: [] },
    { name: "lyrics_lookup", enabled: false, options: [] },
    { name: "genre_lookup", enabled: false, options: [] },
    { name: "name_shortening", enabled: true, options: [] }
  ],
  // The defaults come from the backend, together with the saved settings
  noiseWords: [],
  tagRules: [],
  genreMinVotes: 1,
};

/** Saved settings win, but plugins added since they were saved get their defaults. */
function withDefaults(saved: GlobalSettings): GlobalSettings {
  return {
    ...saved,
    plugins: INITIAL_GLOBAL.plugins.map(
      (plugin) => saved.plugins.find((p) => p.name === plugin.name) ?? plugin
    ),
  };
}

export function isPluginOn(global: GlobalSettings, name: string): boolean {
  return global.plugins.some((p) => p.name === name && p.enabled);
}

/** Volume tags for each song on its own as well, besides the ones of the album. */
export function usesTrackVolume(global: GlobalSettings): boolean {
  return (
    isPluginOn(global, "volume_normalisation") &&
    isPluginOn(global, "track_volume")
  );
}

function needsReview(sub: PlannedSubfolder): boolean {
  return (
    !sub.album.trim() || !sub.artist.trim() || Boolean(sub.cover?.needsChoice)
  );
}

/** Replaces one folder of the plan, and works out if it still needs a review. */
function withSubfolder(
  plan: Plan | null,
  folderId: string,
  change: (sub: PlannedSubfolder) => PlannedSubfolder
): Plan | null {
  const sub = plan?.subfolders[folderId];
  if (!plan || !sub) return plan;
  const changed = change(sub);
  if (changed === sub) return plan;
  return {
    ...plan,
    subfolders: {
      ...plan.subfolders,
      [folderId]: { ...changed, needsReview: needsReview(changed) },
    },
  };
}

/** Uses a cover that was found online, unless the user chose one by now. */
function withFoundCover(
  sub: PlannedSubfolder,
  option: CoverOption
): PlannedSubfolder {
  if (sub.cover?.state !== "missing" || sub.cover.chosen) return sub;
  const { id, source } = option;
  return {
    ...sub,
    cover: { ...sub.cover, options: [option], chosen: { id, source } },
  };
}

function withChosenCover(
  sub: PlannedSubfolder,
  choice: CoverChoice,
  option: CoverOption | null
): PlannedSubfolder {
  if (!sub.cover) return sub;
  const { options } = sub.cover;
  const isNew = option && !options.some((o) => o.id === option.id);
  return {
    ...sub,
    cover: {
      ...sub.cover,
      options: isNew ? [option, ...options] : options,
      chosen:
        choice.kind === "use" ? { id: choice.id, source: choice.source } : null,
      isKept: choice.kind === "keep",
      needsChoice: false,
      problem: null,
    },
  };
}

/** Measuring on this page doesn't stop when the Repair page stops its own */
const MEASURING_OWNER = "library";

function withMeasuredGain(
  sub: PlannedSubfolder,
  measuredGain: MeasuredGain
): PlannedSubfolder {
  return sub.needsVolume ? { ...sub, measuredGain } : sub;
}

/** Adds lyrics that were found online, unless the song got another name by now. */
function withFoundLyrics(
  sub: PlannedSubfolder,
  searched: PlannedSubfolder,
  found: Record<string, LyricsRef>
): PlannedSubfolder {
  if (sub.artist !== searched.artist) return sub;
  return {
    ...sub,
    tracks: sub.tracks.map((track) => {
      const before = searched.tracks.find((t) => t.id === track.id);
      const lyrics = found[track.sourceFile];
      return lyrics && before?.title === track.title
        ? { ...track, lyrics }
        : track;
    }),
  };
}

/** Fills in an album that was found online, unless there is one by now. */
function withFoundAlbum(sub: PlannedSubfolder, album: string): PlannedSubfolder {
  return sub.album.trim() ? sub : { ...sub, album };
}

/** Leaves out the folders the user chose to ignore. */
function withoutIgnored(plan: Plan, ignored: Record<string, boolean>): Plan {
  return {
    ...plan,
    subfolders: Object.fromEntries(
      Object.entries(plan.subfolders).filter(([id]) => !ignored[id])
    ),
  };
}

function createDefaultOverride(): FolderOverride {
  return {
    destinationFolder: null,
    plugins: [],
    album: null,
    artist: null,
    pinnedAlbum: false,
    pinnedArtist: false,
    cover: null,
  };
}

export type MusicVarnisher = ReturnType<typeof useMusicVarnisher>;

export function useMusicVarnisher() {
  const [sourceFolder, setSourceFolder] = useState<string>("");
  const [folderScan, setFolderScan] = useState<FolderScan | null>(null);
  const [global, setGlobal] = useState<GlobalSettings>(INITIAL_GLOBAL);
  const [overrides, setOverrides] = useState<Record<string, FolderOverride>>({});
  const [plan, setPlan] = useState<Plan | null>(null);
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [statusMessage, setStatusMessage] = useState<Text>(() =>
    message("library.status.start")
  );
  const [errorMessage, setErrorMessage] = useState<Text | null>(null);
  const [reviewGroup, setReviewGroup] = useState<Record<string, boolean>>({});
  const [reviewed, setReviewed] = useState<Record<string, boolean>>({});
  // Tracks whose names changed by marking a folder as reviewed, to be able to undo it
  const [renamedTracks, setRenamedTracks] = useState<
    Record<string, { before: PlannedTrack; after: PlannedTrack }[]>
  >({});
  const [baseline, setBaseline] = useState<Plan | null>(null);
  // Folders that are left out of calculating, lookups and executing
  const [ignoredFolders, setIgnoredFolders] = useState<Record<string, boolean>>({});
  // For lookups, which finish long after they were started
  const latestPlan = useRef<Plan | null>(null);
  useEffect(() => {
    latestPlan.current = plan;
  }, [plan]);

  const [repairLibraryFolder, setRepairLibraryFolder] = useState<string>("");
  const [repairDestinationFolder, setRepairDestinationFolder] =
    useState<string>("");

  const [repairInPlace, setRepairInPlace] = useState<boolean>(false);
  const [repairUniformNames, setRepairUniformNames] = useState<boolean>(false);
  const [repairArtistAlbumFolders, setRepairArtistAlbumFolders] =
    useState<boolean>(false);
  const [albumCacheFile, setAlbumCacheFile] = useState<string>("");
  const [officialVideosFile, setOfficialVideosFile] = useState<string>("");
  // Empty for the one of the system
  const [language, setLanguage] = useState<string>("");
  useEffect(() => applyLanguage(language), [language]);
  const lookups = useAlbumLookups(albumCacheFile);
  const measuring = useAlbumLookups(
    albumCacheFile,
    () => void stopMeasuringVolume(MEASURING_OWNER)
  );

  const [configPath, setConfigPath] = useState<string | null>(null);
  const [defaultNoiseWords, setDefaultNoiseWords] = useState<string[]>([]);
  // Stays false if the config file is broken, so it doesn't get overwritten
  const [canSaveConfig, setCanSaveConfig] = useState<boolean>(false);

  const [executeProgress, setExecuteProgress] = useState<ExecuteProgress | null>(null);

  async function scanFolder(folder: string) {
    setIsBusy(true);
    try {
      const scanResult = await scanMusicFolder(folder);
      setFolderScan(scanResult);
      setStatusMessage(
        message("library.status.scanned", {
          folder,
          files: message("library.scannedFiles", {
            count: scanResult.summary.totalMp3s,
          }),
          folders: message("library.scannedFolders", {
            count: scanResult.summary.subfolderCount,
          }),
        })
      );
    } catch (err) {
      setFolderScan(null);
      setErrorMessage(errorText(err));
      setStatusMessage(message("library.status.scanFailed"));
    } finally {
      setIsBusy(false);
    }
  }

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void listen<ExecuteProgress>("execute-progress", (event) => {
      setExecuteProgress(event.payload);
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let cancelled = false;

    async function restoreConfig() {
      try {
        const loaded = await loadConfig();
        const { path, config, error, defaultNoiseWords } = loaded;
        if (cancelled) return;
        setConfigPath(path);
        setDefaultNoiseWords(defaultNoiseWords);
        setAlbumCacheFile(loaded.albumCacheFile);
        setOfficialVideosFile(loaded.officialVideosFile);
        setGlobal((prev) => ({ ...prev, noiseWords: defaultNoiseWords }));
        if (error) {
          setErrorMessage(
            message("library.status.configError", { reason: error })
          );
          return;
        }
        if (config) {
          setGlobal(withDefaults(config.global));
          setSourceFolder(config.sourceFolder);
          setRepairLibraryFolder(config.repairLibraryFolder);
          setRepairDestinationFolder(config.repairDestinationFolder);
          setRepairUniformNames(config.repairUniformNames);
          setRepairArtistAlbumFolders(config.repairArtistAlbumFolders);
          setRepairInPlace(config.repairInPlace);
          setLanguage(config.language);
        }
        setCanSaveConfig(true);
        if (config?.sourceFolder) {
          await scanFolder(config.sourceFolder);
        }
      } catch (err) {
        if (!cancelled) setErrorMessage(errorText(err));
      }
    }

    void restoreConfig();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!canSaveConfig) return;
    saveConfig({
      sourceFolder,
      repairLibraryFolder,
      repairDestinationFolder,
      repairUniformNames,
      repairArtistAlbumFolders,
      repairInPlace,
      albumCacheFile,
      officialVideosFile,
      language,
      global,
    }).catch((err) => setErrorMessage(errorText(err)));
  }, [
    canSaveConfig,
    sourceFolder,
    repairLibraryFolder,
    repairDestinationFolder,
    repairUniformNames,
    repairArtistAlbumFolders,
    repairInPlace,
    albumCacheFile,
    officialVideosFile,
    language,
    global,
  ]);

  async function pickSourceFolder() {
    setErrorMessage(null);
    console.log("Going to open file dialog")
    const selected = await open({ directory: true, title: i18n.t("library.selectSource") });
    if (typeof selected !== "string" || selected.length === 0) {
      console.log("Selected is: ", selected);
      return;
    };
    console.log("Selected finally is: ", selected)

    lookups.reset();
    setSourceFolder(selected);
    setOverrides({});
    setPlan(null);
    setBaseline(null);
    setReviewGroup({});
    setReviewed({});
    setRenamedTracks({});
    setIgnoredFolders({});
    await scanFolder(selected);
  }

  async function pickDestinationFolder() {
    setErrorMessage(null);
    const selected = await open({
      directory: true,
      title: i18n.t("library.selectDestination"),
    });
    if (typeof selected === "string" && selected.length > 0) {
      setGlobal((prev) => ({ ...prev, destinationFolder: selected }));
    }
  }

  function setNoiseWords(noiseWords: string[]) {
    setGlobal((prev) => ({ ...prev, noiseWords }));
  }

  function setTagRules(tagRules: TagRule[]) {
    setGlobal((prev) => ({ ...prev, tagRules }));
  }

  function setGenreMinVotes(genreMinVotes: number) {
    setGlobal((prev) => ({ ...prev, genreMinVotes }));
  }

  /** For another computer, so without folders and other things that only fit this one. */
  const settingsToExport: SettingsFile = {
    librarySettings: {
      actions: Object.fromEntries(
        global.plugins.map(({ name, enabled }) => [name, enabled])
      ),
    },
    repairSettings: {
      uniformNames: repairUniformNames,
      artistAlbumFolders: repairArtistAlbumFolders,
    },
    settings: {
      noiseWords: global.noiseWords,
      tagRules: global.tagRules,
      genreMinVotes: global.genreMinVotes,
    },
  };

  /** Replaces the settings that are in the file, the others stay as they are. */
  function importSettings(file: SettingsFile) {
    const actions = file.librarySettings?.actions ?? {};
    const { uniformNames, artistAlbumFolders } = file.repairSettings ?? {};
    setGlobal((prev) => ({
      ...prev,
      ...file.settings,
      plugins: prev.plugins.map((p) => ({
        ...p,
        enabled: actions[p.name] ?? p.enabled,
      })),
    }));
    if (uniformNames !== undefined) setRepairUniformNames(uniformNames);
    if (artistAlbumFolders !== undefined) {
      setRepairArtistAlbumFolders(artistAlbumFolders);
    }
  }

  function toggleGlobalPlugin(pluginName: string) {
    setGlobal((prev) => ({
      ...prev,
      plugins: prev.plugins.map((p) =>
        p.name === pluginName ? { ...p, enabled: !p.enabled } : p
      ),
    }));
  }

  function setSubfolderOverrideField(
    folderId: string,
    field: "album" | "artist",
    value: string
  ) {
    if (field === "album") lookups.skip("album", folderId);
    lookups.skip("cover", folderId);
    lookups.skip("genres", folderId);
    if (field === "artist") lookups.skip("lyrics", folderId);
    const isCoverChosen = Boolean(overrides[folderId]?.cover);
    setOverrides((prev) => {
      const current = prev[folderId] ?? createDefaultOverride();
      return {
        ...prev,
        [folderId]: {
          ...current,
          [field]: value,
          ...(field === "album" ? { pinnedAlbum: true } : { pinnedArtist: true }),
        },
      };
    });

    setPlan((prev) =>
      withSubfolder(prev, folderId, (sub) => {
        // Found with the old name
        const next = { ...sub, [field]: value, genres: [] };
        // A cover that was found online belongs to the name it was searched with
        if (next.cover?.state === "missing" && !isCoverChosen) {
          next.cover = { ...next.cover, options: [], chosen: null };
        }
        if (field === "artist") {
          next.tracks = next.tracks.map((t) => ({ ...t, lyrics: null }));
        }
        return { ...next, prompt: needsReview(next) ? sub.prompt : null };
      })
    );
  }

  function setSubfolderCover(
    folderId: string,
    choice: CoverChoice,
    option: CoverOption | null
  ) {
    lookups.skip("cover", folderId);
    setOverrides((prev) => ({
      ...prev,
      [folderId]: {
        ...(prev[folderId] ?? createDefaultOverride()),
        cover: choice,
      },
    }));
    setPlan((prev) =>
      withSubfolder(prev, folderId, (sub) =>
        withChosenCover(sub, choice, option)
      )
    );
  }

  /** Looks for the covers of folders that have none, once their names are known. */
  function findMissingCovers(subfolders: PlannedSubfolder[]) {
    if (!isPluginOn(global, "cover_art") || !isPluginOn(global, "cover_lookup")) {
      return;
    }
    lookups.findCovers(
      subfolders
        .filter((s) => s.cover?.state === "missing" && !s.cover.chosen)
        .filter((s) => s.artist.trim() && s.album.trim())
        .map(({ id, artist, album }) => ({ id, artist, album })),
      (id, option) =>
        setPlan((prev) =>
          withSubfolder(prev, id, (sub) => withFoundCover(sub, option))
        )
    );
  }

  /** Looks for the genres of albums, once their names are known. */
  function findMissingGenres(subfolders: PlannedSubfolder[]) {
    if (!isPluginOn(global, "genre_lookup")) return;
    lookups.findGenres(
      subfolders
        // Playlists have no artist of their own
        .filter((s) => s.artist.trim() && s.album.trim())
        .filter((s) => s.genres.length === 0)
        .map(({ id, artist, album }) => ({ id, artist, album })),
      global.genreMinVotes,
      (id, genres) => {
        const fill = (prev: Plan | null) =>
          withSubfolder(prev, id, (sub) => ({ ...sub, genres }));
        setPlan(fill);
        // Also there, as it isn't an edit of the user
        setBaseline(fill);
      }
    );
  }

  /** Looks for the lyrics of songs without timed ones, once their names are known. */
  function findMissingLyrics(subfolders: PlannedSubfolder[]) {
    if (!isPluginOn(global, "lyrics_lookup")) return;
    const folders = subfolders
      .filter((sub) => sub.artist.trim())
      .map((sub) => ({
        id: sub.id,
        name: sub.name,
        tracks: sub.tracks
          .filter((t) => t.lyricsState !== "timed" && t.title.trim())
          .map((t) => ({
            file: t.sourceFile,
            artist: sub.artist,
            title: t.title,
            album: sub.album.trim() || null,
          })),
      }))
      .filter(({ tracks }) => tracks.length > 0);
    lookups.findLyrics(sourceFolder, folders, (id, found) => {
      const searched = subfolders.find((s) => s.id === id);
      if (!searched) return;
      setPlan((prev) =>
        withSubfolder(prev, id, (sub) => withFoundLyrics(sub, searched, found))
      );
    });
  }

  /** Measures the albums whose songs don't all have the same volume tags. */
  function measureMissingVolumes(subfolders: PlannedSubfolder[]) {
    if (!isPluginOn(global, "volume_normalisation")) return;
    const folders = subfolders
      .filter((sub) => sub.needsVolume && !sub.measuredGain)
      .map(({ id, name }) => ({ id, name }));
    measuring.measureVolumes(
      MEASURING_OWNER,
      sourceFolder,
      folders,
      (id, measured) => {
        const fill = (prev: Plan | null) =>
          withSubfolder(prev, id, (sub) => withMeasuredGain(sub, measured));
        setPlan(fill);
        // Also there, as it isn't an edit of the user
        setBaseline(fill);
      }
    );
  }

  function setSubfolderDestinationOverride(
    folderId: string,
    destinationFolder: string | null
  ) {
    setOverrides((prev) => {
      const current = prev[folderId] ?? createDefaultOverride();
      return {
        ...prev,
        [folderId]: {
          ...current,
          destinationFolder,
        },
      };
    });
  }

  function updatePlannedTrack(
    folderId: string,
    trackId: string,
    patch: Partial<Pick<PlannedTrack, "trackNumber" | "title" | "included">>
  ) {
    setPlan((prev) => {
      if (!prev || !prev.subfolders[folderId]) return prev;
      const sub = prev.subfolders[folderId];
      return {
        ...prev,
        subfolders: {
          ...prev.subfolders,
          [folderId]: {
            ...sub,
            tracks: sub.tracks.map((t) =>
              t.id === trackId
                ? {
                    ...t,
                    ...patch,
                    titleEdited: t.titleEdited || patch.title !== undefined,
                    // They belong to the title they were searched with
                    lyrics: patch.title === undefined ? t.lyrics : null,
                  }
                : t
            ),
          },
        },
      };
    });
  }

  async function handleCalculateChanges() {
    if (!sourceFolder) {
      setErrorMessage(message("library.status.selectFolderFirst"));
      return;
    }

    setErrorMessage(null);
    lookups.reset();
    measuring.reset();
    setIsBusy(true);
    try {
      const nextPlan = withoutIgnored(
        await calculatePlan(sourceFolder, global, overrides, plan),
        ignoredFolders
      );
      setPlan(nextPlan);
      setBaseline(nextPlan);
      setReviewGroup(
        Object.fromEntries(
          Object.values(nextPlan.subfolders).map((s) => [s.id, s.needsReview])
        )
      );
      setReviewed({});
      setRenamedTracks({});
      setStatusMessage(
        message("library.status.calculated")
      );
      // Not awaited, so the plan can be reviewed in the meantime
      const subfolders = Object.values(nextPlan.subfolders).sort((a, b) =>
        a.name.localeCompare(b.name)
      );
      lookups.findAlbums(
        sourceFolder,
        subfolders.filter((s) => s.needsLookup),
        (id, album) => {
          const fill = (prev: Plan | null) =>
            withSubfolder(prev, id, (sub) => withFoundAlbum(sub, album));
          setPlan(fill);
          // Also there, as it isn't an edit of the user
          setBaseline(fill);
          const sub = latestPlan.current?.subfolders[id];
          if (!sub) return;
          const found = withFoundAlbum(sub, album);
          findMissingCovers([found]);
          findMissingGenres([found]);
          if (!needsReview(found)) findMissingLyrics([found]);
        }
      );
      findMissingCovers(subfolders);
      findMissingGenres(subfolders);
      // The others are looked up once their names are settled
      findMissingLyrics(subfolders.filter((s) => !s.needsReview));
      measureMissingVolumes(subfolders);
    } catch (err) {
      setErrorMessage(errorText(err));
      setStatusMessage(message("library.status.calculateFailed"));
    } finally {
      setIsBusy(false);
    }
  }

  async function handleExecutePlan() {
    if (!sourceFolder || !plan) return;

    setErrorMessage(null);
    setIsBusy(true);
    // Folders that are not measured yet get no volume tags
    measuring.cancel();
    try {
      const result = await executePlan(
        sourceFolder,
        global,
        overrides,
        plan,
        officialVideosFile
      );
      setStatusMessage(result);
    } catch (err) {
      setErrorMessage(errorText(err));
      setStatusMessage(message("library.status.executeFailed"));
    } finally {
      setIsBusy(false);
    }
  }

  /** Newly ignored folders leave the plan, and their lookups stop. */
  function changeIgnoredFolders(next: Record<string, boolean>) {
    for (const id of Object.keys(next)) {
      if (!next[id] || ignoredFolders[id]) continue;
      lookups.skip("album", id);
      lookups.skip("cover", id);
      lookups.skip("lyrics", id);
      lookups.skip("genres", id);
      measuring.skip("volume", id);
    }
    setIgnoredFolders(next);
    const drop = (prev: Plan | null) => prev && withoutIgnored(prev, next);
    setPlan(drop);
    setBaseline(drop);
  }

  function setFolderIgnored(folderId: string, isIgnored: boolean) {
    changeIgnoredFolders({ ...ignoredFolders, [folderId]: isIgnored });
  }

  function ignoreAllFoldersBut(folderId: string) {
    const ids = folderScan?.result.folders.map((f) => f.id) ?? [];
    changeIgnoredFolders(
      Object.fromEntries(ids.map((id) => [id, id !== folderId]))
    );
  }

  function ignoreOnlyFolder(folderId: string) {
    changeIgnoredFolders({ [folderId]: true });
  }

  function includeAllFolders() {
    changeIgnoredFolders({});
  }

  /** Swaps the names of tracks, unless the title was edited in the meantime. */
  function replaceTrackNames(
    folderId: string,
    changes: { from: PlannedTrack; to: PlannedTrack }[]
  ) {
    setPlan((prev) => {
      const sub = prev?.subfolders[folderId];
      if (!prev || !sub) return prev;
      const tracks = sub.tracks.map((track) => {
        const change = changes.find(({ from }) => from.id === track.id);
        if (!change) return track;
        const { from, to } = change;
        return {
          ...track,
          title: track.title === from.title ? to.title : track.title,
          targetName: to.targetName,
          targetRelativePath: to.targetRelativePath,
        };
      });
      return {
        ...prev,
        subfolders: { ...prev.subfolders, [folderId]: { ...sub, tracks } },
      };
    });
  }

  /** Marking as reviewed removes the chosen artist from the track names, undoing restores them. */
  async function toggleReviewed(folderId: string) {
    const sub = plan?.subfolders[folderId];
    if (!sub) return;
    setErrorMessage(null);

    if (reviewed[folderId]) {
      const renamed = renamedTracks[folderId] ?? [];
      replaceTrackNames(
        folderId,
        renamed.map(({ before, after }) => ({ from: after, to: before }))
      );
      setRenamedTracks((prev) => ({ ...prev, [folderId]: [] }));
      if (renamed.length > 0) {
        setStatusMessage(
          message("library.status.restored", {
            count: renamed.length,
            folder: sub.name,
          })
        );
      }
      setReviewed((prev) => ({ ...prev, [folderId]: false }));
      return;
    }

    try {
      const cleaned = await removeArtistFromTracks(
        sub.artist,
        sub.tracks,
        global
      );
      const renamed = sub.tracks
        .map((before, i) => ({ before, after: cleaned[i] }))
        .filter(
          ({ before, after }) =>
            before.title !== after.title || before.targetName !== after.targetName
        );
      replaceTrackNames(
        folderId,
        renamed.map(({ before, after }) => ({ from: before, to: after }))
      );
      setRenamedTracks((prev) => ({ ...prev, [folderId]: renamed }));
      setReviewed((prev) => ({ ...prev, [folderId]: true }));
      // The names are settled now
      findMissingCovers([sub]);
      findMissingGenres([sub]);
      const tracks = sub.tracks.map((track, i) => ({
        ...track,
        title: cleaned[i].title,
      }));
      findMissingLyrics([{ ...sub, tracks }]);
      if (renamed.length > 0) {
        setStatusMessage(
          message("library.status.artistRemoved", {
            count: renamed.length,
            artist: sub.artist,
            folder: sub.name,
          })
        );
      }
    } catch (err) {
      setErrorMessage(errorText(err));
    }
  }


  return {
    sourceFolder,
    folderScan,
    global,
    overrides,
    plan,
    isBusy,
    statusMessage,
    errorMessage,
    reviewed,
    reviewGroup,
    baseline,
    ignoredFolders,
    setFolderIgnored,
    ignoreAllFoldersBut,
    ignoreOnlyFolder,
    includeAllFolders,
    executeProgress,
    configPath,
    albumCacheFile,
    officialVideosFile,
    lookups,
    measuring,
    repairLibraryFolder,
    repairDestinationFolder,
    setRepairLibraryFolder,
    setRepairDestinationFolder,
    repairUniformNames,
    setRepairUniformNames,
    repairArtistAlbumFolders,
    setRepairArtistAlbumFolders,
    repairInPlace,
    setRepairInPlace,
    defaultNoiseWords,
    language,
    setLanguage,
    pickSourceFolder,
    pickDestinationFolder,
    toggleGlobalPlugin,
    setNoiseWords,
    setTagRules,
    setGenreMinVotes,
    settingsToExport,
    importSettings,
    setSubfolderOverrideField,
    setSubfolderDestinationOverride,
    setSubfolderCover,
    updatePlannedTrack,
    handleCalculateChanges,
    handleExecutePlan,
    toggleReviewed
  };
}
