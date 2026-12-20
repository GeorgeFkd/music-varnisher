import { useState, useEffect } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  scanMusicFolder,
  calculatePlan,
  executePlan,
  loadConfig,
  saveConfig,
  type FolderScan,
} from "../api/musicVarnisher.ts";
import type {
  FolderOverride,
  GlobalSettings,
  Plan,
  PlannedTrack,
} from "../types/musicVarnisher.ts";

export interface ExecuteProgress {
  current: number;
  total: number;
  message: string;
}

const INITIAL_GLOBAL: GlobalSettings = {
  destinationFolder: "~/Music/Organized",
  plugins: [
    { name: "album_tagging", enabled: true, options: [] },
    { name: "album_lookup", enabled: false, options: [] },
    { name: "track_sorting", enabled: true, options: [] },
    { name: "volume_normalisation", enabled: false, options: [] },
    { name: "cover_art", enabled: true, options: ["cover.jpg", "unify_tracks"] },
    { name: "name_shortening", enabled: true, options: [] }
  ],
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

function createDefaultOverride(): FolderOverride {
  return {
    destinationFolder: null,
    plugins: [],
    album: null,
    artist: null,
    pinnedAlbum: false,
    pinnedArtist: false,
  };
}

export function useMusicVarnisher() {
  const [sourceFolder, setSourceFolder] = useState<string>("");
  const [folderScan, setFolderScan] = useState<FolderScan | null>(null);
  const [global, setGlobal] = useState<GlobalSettings>(INITIAL_GLOBAL);
  const [overrides, setOverrides] = useState<Record<string, FolderOverride>>({});
  const [plan, setPlan] = useState<Plan | null>(null);
  const [isBusy, setIsBusy] = useState<boolean>(false);
  const [statusMessage, setStatusMessage] = useState<string>(
    "Select a music folder and click Calculate Changes to generate a plan."
  );
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [reviewGroup, setReviewGroup] = useState<Record<string, boolean>>({});
  const [reviewed, setReviewed] = useState<Record<string, boolean>>({});
  const [baseline, setBaseline] = useState<Plan | null>(null);

  const [configPath, setConfigPath] = useState<string | null>(null);
  // Stays false if the config file is broken, so it doesn't get overwritten
  const [canSaveConfig, setCanSaveConfig] = useState<boolean>(false);

  const [executeProgress, setExecuteProgress] = useState<ExecuteProgress | null>(null);

  async function scanFolder(folder: string) {
    setIsBusy(true);
    try {
      const scanResult = await scanMusicFolder(folder);
      setFolderScan(scanResult);
      setStatusMessage(
        `Scanned ${folder}: ${scanResult.summary.totalMp3s} MP3(s) across ${scanResult.summary.subfolderCount} subfolder(s).`
      );
    } catch (err) {
      setFolderScan(null);
      setErrorMessage(String(err));
      setStatusMessage("Folder scan failed.");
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
        const { path, config, error } = await loadConfig();
        if (cancelled) return;
        setConfigPath(path);
        if (error) {
          setErrorMessage(
            `${error}. Using the default settings. Changes won't be remembered until the file is fixed or deleted and the app is restarted.`
          );
          return;
        }
        if (config) {
          setGlobal(withDefaults(config.global));
          setSourceFolder(config.sourceFolder);
        }
        setCanSaveConfig(true);
        if (config?.sourceFolder) {
          await scanFolder(config.sourceFolder);
        }
      } catch (err) {
        if (!cancelled) setErrorMessage(String(err));
      }
    }

    void restoreConfig();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!canSaveConfig) return;
    saveConfig({ sourceFolder, global }).catch((err) =>
      setErrorMessage(String(err))
    );
  }, [canSaveConfig, sourceFolder, global]);

  async function pickSourceFolder() {
    setErrorMessage(null);
    console.log("Going to open file dialog")
    const selected = await open({ directory: true, title: "Select music folder" });
    if (typeof selected !== "string" || selected.length === 0) {
      console.log("Selected is: ", selected);
      return;
    };
    console.log("Selected finally is: ", selected)

    setSourceFolder(selected);
    setOverrides({});
    setPlan(null);
    setBaseline(null);
    setReviewGroup({});
    setReviewed({});
    await scanFolder(selected);
  }

  async function pickDestinationFolder() {
    setErrorMessage(null);
    const selected = await open({
      directory: true,
      title: "Select Destination Folder",
    });
    if (typeof selected === "string" && selected.length > 0) {
      setGlobal((prev) => ({ ...prev, destinationFolder: selected }));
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

    setPlan((prev) => {
      if (!prev || !prev.subfolders[folderId]) return prev;
      const sub = prev.subfolders[folderId];
      const nextAlbum = field === "album" ? value : sub.album;
      const nextArtist = field === "artist" ? value : sub.artist;
      const stillNeedsReview =
        nextAlbum.trim().length === 0 || nextArtist.trim().length === 0;

      return {
        ...prev,
        subfolders: {
          ...prev.subfolders,
          [folderId]: {
            ...sub,
            [field]: value,
            needsReview: stillNeedsReview,
            prompt: stillNeedsReview ? sub.prompt : null,
          },
        },
      };
    });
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
              t.id === trackId ? { ...t, ...patch } : t
            ),
          },
        },
      };
    });
  }

  async function handleCalculateChanges() {
    if (!sourceFolder) {
      setErrorMessage("Please select a source music folder first.");
      return;
    }

    setErrorMessage(null);
    setIsBusy(true);
    try {
      const nextPlan = await calculatePlan(sourceFolder, global, overrides, plan);
      setPlan(nextPlan);
      setBaseline(nextPlan);
      setReviewGroup(
        Object.fromEntries(
          Object.values(nextPlan.subfolders).map((s) => [s.id, s.needsReview])
        )
      );
      setReviewed({});
      setStatusMessage(
        "Plan calculated. Review or edit fields inline before clicking Execute."
      );
    } catch (err) {
      setErrorMessage(String(err));
      setStatusMessage("Failed to calculate plan.");
    } finally {
      setIsBusy(false);
    }
  }

  async function handleExecutePlan() {
    if (!sourceFolder || !plan) return;

    setErrorMessage(null);
    setIsBusy(true);
    try {
      const result = await executePlan(sourceFolder, global, overrides, plan);
      setStatusMessage(result);
    } catch (err) {
      setErrorMessage(String(err));
      setStatusMessage("Failed to execute plan.");
    } finally {
      setIsBusy(false);
    }
  }

  function toggleReviewed(folderId: string) {
    setReviewed((prev) => ({ ...prev, [folderId]: !prev[folderId] }));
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
    executeProgress,
    configPath,
    pickSourceFolder,
    pickDestinationFolder,
    toggleGlobalPlugin,
    setSubfolderOverrideField,
    setSubfolderDestinationOverride,
    updatePlannedTrack,
    handleCalculateChanges,
    handleExecutePlan,
    toggleReviewed
  };
}
