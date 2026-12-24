import { invoke } from "@tauri-apps/api/core";
import type {
  LyricsLookup,
  LyricsQuery,
  MeasuredGain,
  CoverLookup,
  CoverOption,
  CoverRef,
  InPlaceResult,
  AlbumLookup,
  AppConfig,
  CalculatePlanRequest,
  ExecutePlanRequest,
  FolderOverride,
  FolderReport,
  FolderScan,
  GlobalSettings,
  LibraryCheck,
  LoadedConfig,
  Plan,
  PlannedTrack,
  RepairDecisions,
  RepairResult,
  TagRule,
  GenreLookup,
} from "../types/musicVarnisher.ts";
import type { Message } from "../i18n/message.ts";

export type { FolderScan };

// Everything here fails with a `Message`

export function loadConfig(): Promise<LoadedConfig> {
  return invoke<LoadedConfig>("load_config");
}

export function saveConfig(config: AppConfig): Promise<void> {
  return invoke<void>("save_config", { config });
}

export function scanMusicFolder(folderPath: string): Promise<FolderScan> {
  return invoke<FolderScan>("scan_music_folder", { folderPath });
}

export async function calculatePlan(
  sourceFolder: string,
  global: GlobalSettings,
  overrides: Record<string, FolderOverride>,
  existingPlan: Plan | null
): Promise<Plan> {
  const req: CalculatePlanRequest = {
    sourceFolder,
    global,
    overrides,
    existingPlan,
  };
  return invoke<Plan>("calculate_plan", { req });
}

export function removeArtistFromTracks(
  artist: string,
  tracks: PlannedTrack[],
  global: GlobalSettings
): Promise<PlannedTrack[]> {
  return invoke<PlannedTrack[]>("remove_artist_from_tracks", {
    artist,
    tracks,
    global,
  });
}

export async function executePlan(
  sourceFolder: string,
  global: GlobalSettings,
  overrides: Record<string, FolderOverride>,
  plan: Plan,
  officialVideosFile: string
): Promise<Message> {
  const req: ExecutePlanRequest = {
    sourceFolder,
    global,
    overrides,
    plan,
    officialVideosFile,
  };
  return invoke<Message>("execute_plan", { req });
}

export function checkLibrary(
  libraryFolder: string,
  noiseWords: string[],
  uniformNames: boolean,
  trackVolume: boolean,
  tagRules: TagRule[],
  decisions: Record<string, RepairDecisions>
): Promise<LibraryCheck> {
  return invoke<LibraryCheck>("check_library", {
    req: { libraryFolder, noiseWords, uniformNames, trackVolume, tagRules, decisions },
  });
}

export function checkLibraryFolder(
  libraryFolder: string,
  folder: string,
  noiseWords: string[],
  uniformNames: boolean,
  trackVolume: boolean,
  tagRules: TagRule[],
  decisions: RepairDecisions
): Promise<FolderReport> {
  return invoke<FolderReport>("check_library_folder", {
    req: { libraryFolder, folder, noiseWords, uniformNames, trackVolume, tagRules, decisions },
  });
}

export function createRepairedCopy(
  libraryFolder: string,
  destinationFolder: string,
  noiseWords: string[],
  uniformNames: boolean,
  trackVolume: boolean,
  tagRules: TagRule[],
  decisions: Record<string, RepairDecisions>,
  officialVideosFile: string
): Promise<RepairResult> {
  return invoke<RepairResult>("create_repaired_copy", {
    req: {
      libraryFolder,
      destinationFolder,
      noiseWords,
      uniformNames,
      trackVolume,
      tagRules,
      decisions,
      officialVideosFile,
    },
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

/** Changes the library itself. */
export function repairInPlace(
  libraryFolder: string,
  noiseWords: string[],
  uniformNames: boolean,
  trackVolume: boolean,
  tagRules: TagRule[],
  decisions: Record<string, RepairDecisions>,
  officialVideosFile: string
): Promise<InPlaceResult> {
  return invoke<InPlaceResult>("repair_in_place", {
    req: {
      libraryFolder,
      destinationFolder: "",
      noiseWords,
      uniformNames,
      trackVolume,
      tagRules,
      decisions,
      officialVideosFile,
    },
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
