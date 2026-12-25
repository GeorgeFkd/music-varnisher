import { useEffect, useState } from "react";
import { loadConfig, saveConfig } from "../api/musicVarnisher.ts";
import { applyLanguage } from "../i18n/index.ts";
import { errorText, message, type Text } from "../i18n/message.ts";
import type {
  GlobalSettings,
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

/** The settings, which are saved whenever they change. */
export function useMusicVarnisher() {
  const [sourceFolder, setSourceFolder] = useState<string>("");
  const [inPlace, setInPlace] = useState<boolean>(false);
  const [global, setGlobal] = useState<GlobalSettings>(INITIAL_GLOBAL);
  const [errorMessage, setErrorMessage] = useState<Text | null>(null);
  const [albumCacheFile, setAlbumCacheFile] = useState<string>("");
  const [officialVideosFile, setOfficialVideosFile] = useState<string>("");
  // Empty for the one of the system
  const [language, setLanguage] = useState<string>("");
  useEffect(() => applyLanguage(language), [language]);

  const [configPath, setConfigPath] = useState<string | null>(null);
  const [defaultNoiseWords, setDefaultNoiseWords] = useState<string[]>([]);
  // Stays false if the config file is broken, so it doesn't get overwritten
  const [canSaveConfig, setCanSaveConfig] = useState<boolean>(false);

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
          setErrorMessage(message("settings.configError", { reason: error }));
          return;
        }
        if (config) {
          setGlobal(withDefaults(config.global));
          setSourceFolder(config.sourceFolder);
          setInPlace(config.inPlace);
          setLanguage(config.language);
        }
        setCanSaveConfig(true);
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
      inPlace,
      albumCacheFile,
      officialVideosFile,
      language,
      global,
    }).catch((err) => setErrorMessage(errorText(err)));
  }, [
    canSaveConfig,
    sourceFolder,
    inPlace,
    albumCacheFile,
    officialVideosFile,
    language,
    global,
  ]);

  function setNoiseWords(noiseWords: string[]) {
    setGlobal((prev) => ({ ...prev, noiseWords }));
  }

  function setTagRules(tagRules: TagRule[]) {
    setGlobal((prev) => ({ ...prev, tagRules }));
  }

  function setGenreMinVotes(genreMinVotes: number) {
    setGlobal((prev) => ({ ...prev, genreMinVotes }));
  }

  function setDestinationFolder(destinationFolder: string) {
    setGlobal((prev) => ({ ...prev, destinationFolder }));
  }

  /** For another computer, so without folders and other things that only fit this one. */
  const settingsToExport: SettingsFile = {
    librarySettings: {
      actions: Object.fromEntries(
        global.plugins.map(({ name, enabled }) => [name, enabled])
      ),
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
    setGlobal((prev) => ({
      ...prev,
      ...file.settings,
      plugins: prev.plugins.map((p) => ({
        ...p,
        enabled: actions[p.name] ?? p.enabled,
      })),
    }));
  }

  function toggleGlobalPlugin(pluginName: string) {
    setGlobal((prev) => ({
      ...prev,
      plugins: prev.plugins.map((p) =>
        p.name === pluginName ? { ...p, enabled: !p.enabled } : p
      ),
    }));
  }

  return {
    sourceFolder,
    setSourceFolder,
    inPlace,
    setInPlace,
    global,
    setDestinationFolder,
    toggleGlobalPlugin,
    setNoiseWords,
    setTagRules,
    setGenreMinVotes,
    settingsToExport,
    importSettings,
    configPath,
    albumCacheFile,
    officialVideosFile,
    defaultNoiseWords,
    language,
    setLanguage,
    errorMessage,
  };
}

export type MusicVarnisher = ReturnType<typeof useMusicVarnisher>;
