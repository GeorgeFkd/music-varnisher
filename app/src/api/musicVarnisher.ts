import { invoke } from "@tauri-apps/api/core";
import type {
  SearchAnswer,
  Replaced,
  ReplacementPreview,
  VideoItem,
  FolderSearch,
  MissingItem,
  MissingKind,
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
  searches: Record<string, FolderSearch>,
  officialVideosFile: string
): Promise<RepairResult> {
  return invoke<RepairResult>("copy_to_destination", {
    req: { settings, destinationFolder, decisions, searches, officialVideosFile },
  });
}

/** Changes the library itself. */
export function repairInPlace(
  settings: CheckSettings,
  decisions: Record<string, RepairDecisions>,
  searches: Record<string, FolderSearch>,
  officialVideosFile: string
): Promise<RepairResult> {
  return invoke<RepairResult>("repair_in_place", {
    req: { settings, destinationFolder: "", decisions, searches, officialVideosFile },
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
  minVotes: number,
  parentFolder: string,
  folder: string
): Promise<GenreLookup> {
  return invoke<GenreLookup>("look_up_genres", {
    req: { artist, album, cacheFile, minVotes, parentFolder, folder },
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

/** What wasn't found online. Songs that were moved are looked for in the library. */
export function listMissing(libraryFolder: string): Promise<MissingItem[]> {
  return invoke<MissingItem[]>("list_missing", { libraryFolder });
}

/** For songs that stay where they are, as soon as they were searched. */
export function recordMissing(
  libraryFolder: string,
  folder: string,
  search: FolderSearch
): Promise<void> {
  return invoke<void>("record_missing", {
    req: { libraryFolder, folder, search },
  });
}

/** Written to all songs of the folder. */
export function saveMissingGenres(path: string, genres: string): Promise<void> {
  return invoke<void>("save_missing_genres", { path, genres });
}

export function saveMissingLyrics(path: string, text: string): Promise<void> {
  return invoke<void>("save_missing_lyrics", { path, text });
}

export function currentLyrics(path: string): Promise<string> {
  return invoke<string>("current_lyrics", { path });
}

export function loadLyricsText(path: string): Promise<string> {
  return invoke<string>("load_lyrics_text", { path });
}

export function setMissingState(
  kind: MissingKind,
  paths: string[],
  state: "open" | "notNeeded"
): Promise<void> {
  return invoke<void>("set_missing_state", { kind, paths, state });
}

/** In the tags of the songs. False removes the mark and lists them again. */
export function markInstrumental(
  paths: string[],
  isInstrumental: boolean
): Promise<void> {
  return invoke<void>("mark_instrumental", { paths, isInstrumental });
}

/** Only from the list, the files stay as they are. */
export function removeMissing(kind: MissingKind, path: string): Promise<void> {
  return invoke<void>("remove_missing", { kind, path });
}

/** Songs that were moved are looked for in the library, by artist, album and title. */
export function listVideos(
  listFile: string,
  libraryFolder: string
): Promise<VideoItem[]> {
  return invoke<VideoItem[]>("list_videos", { listFile, libraryFolder });
}

/** Only from the list, the file stays as it is. */
export function removeVideo(listFile: string, file: string): Promise<void> {
  return invoke<void>("remove_video", { listFile, file });
}

export function previewReplacement(
  listFile: string,
  file: string,
  newFile: string
): Promise<ReplacementPreview> {
  return invoke<ReplacementPreview>("preview_replacement", {
    listFile,
    file,
    newFile,
  });
}

/** The new file takes the place of the video and gets its tags. */
export function replaceVideo(req: {
  listFile: string;
  file: string;
  newFile: string;
  findLyrics: boolean;
  cacheFile: string;
}): Promise<Replaced> {
  return invoke<Replaced>("replace_video", { req });
}

/** Writes the lyrics if they are better than what the song has. */
export function searchLyricsAgain(
  path: string,
  cacheFile: string
): Promise<SearchAnswer> {
  return invoke<SearchAnswer>("search_lyrics_again", { path, cacheFile });
}
