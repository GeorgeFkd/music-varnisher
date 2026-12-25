import { invoke } from "@tauri-apps/api/core";
import type {
  CheckSettings,
  LyricsLookup,
  LyricsQuery,
  MeasuredGain,
  CoverLookup,
  CoverOption,
  CoverRef,
  AlbumLookup,
  AppConfig,
  FolderReport,
  LibraryCheck,
  LoadedConfig,
  RepairDecisions,
  RepairResult,
  SettingsFile,
  TagRule,
  GenreLookup,
} from "../types/musicVarnisher.ts";

// Everything here fails with a `Message`

export function loadConfig(): Promise<LoadedConfig> {
  return invoke<LoadedConfig>("load_config");
}

export function saveConfig(config: AppConfig): Promise<void> {
  return invoke<void>("save_config", { config });
}

export function exportSettings(
  path: string,
  settings: SettingsFile
): Promise<void> {
  return invoke<void>("export_settings", { path, settings });
}

/** Reads and checks a file with exported settings, without applying it. */
export function readSettingsFile(path: string): Promise<SettingsFile> {
  return invoke<SettingsFile>("read_settings_file", { path });
}

export function checkLibrary(
  settings: CheckSettings,
  decisions: Record<string, RepairDecisions>
): Promise<LibraryCheck> {
  return invoke<LibraryCheck>("check_library", {
    req: { settings, decisions },
  });
}

export function checkLibraryFolder(
  settings: CheckSettings,
  folder: string,
  decisions: RepairDecisions
): Promise<FolderReport> {
  return invoke<FolderReport>("check_library_folder", {
    req: { settings, folder, decisions },
  });
}

export function lookUpAlbum(
  parentFolder: string,
  folder: string,
  cacheFile: string
): Promise<AlbumLookup> {
  return invoke<AlbumLookup>("look_up_album", {
    req: { parentFolder, folder, cacheFile },
  });
}

/** Copies the folders of the decisions, with the enabled fixes. The library stays as it is. */
export function copyToDestination(
  settings: CheckSettings,
  destinationFolder: string,
  decisions: Record<string, RepairDecisions>,
  officialVideosFile: string
): Promise<RepairResult> {
  return invoke<RepairResult>("copy_to_destination", {
    req: { settings, destinationFolder, decisions, officialVideosFile },
  });
}

/** Changes the library itself. */
export function repairInPlace(
  settings: CheckSettings,
  decisions: Record<string, RepairDecisions>,
  officialVideosFile: string
): Promise<RepairResult> {
  return invoke<RepairResult>("repair_in_place", {
    req: { settings, destinationFolder: "", decisions, officialVideosFile },
  });
}

export function lookUpCover(
  artist: string,
  album: string,
  cacheFile: string,
  /** Asked for by the user, so a recent "none found" is not trusted */
  retry = false
): Promise<CoverLookup> {
  return invoke<CoverLookup>("look_up_cover", {
    req: { artist, album, cacheFile, retry },
  });
}

export function lookUpGenres(
  artist: string,
  album: string,
  cacheFile: string,
  minVotes: number
): Promise<GenreLookup> {
  return invoke<GenreLookup>("look_up_genres", {
    req: { artist, album, cacheFile, minVotes },
  });
}

/** The bytes of one image. */
export function loadCover(
  parentFolder: string,
  folder: string,
  cover: CoverRef
): Promise<ArrayBuffer> {
  return invoke<ArrayBuffer>("load_cover", {
    req: { parentFolder, folder, cover },
  });
}

export function inspectImage(path: string): Promise<CoverOption> {
  return invoke<CoverOption>("inspect_image", { path });
}

/** `owner` is the page, so it can stop its own measuring. Null if it was stopped. */
export function measureVolume(
  owner: string,
  parentFolder: string,
  folder: string
): Promise<MeasuredGain | null> {
  return invoke<MeasuredGain | null>("measure_volume", {
    owner,
    parentFolder,
    folder,
  });
}

export function stopMeasuringVolume(owner: string): Promise<void> {
  return invoke<void>("stop_measuring_volume", { owner });
}

export function lookUpLyrics(
  parentFolder: string,
  folder: string,
  tracks: LyricsQuery[],
  cacheFile: string
): Promise<LyricsLookup> {
  return invoke<LyricsLookup>("look_up_lyrics", {
    req: { parentFolder, folder, tracks, cacheFile },
  });
}

/** Fails with an explanation if the rule can't be used. */
export function checkTagRule(rule: TagRule): Promise<void> {
  return invoke<void>("check_tag_rule", { rule });
}
