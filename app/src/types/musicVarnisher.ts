export interface ScannedFolder {
  id: string;
  name: string;
  mp3Count: number;
}

export interface FolderScanSummary {
  sourceFolder: string;
  totalMp3s: number;
  subfolderCount: number;
}

export interface FolderScanResult {
  folders: ScannedFolder[];
}

export interface FolderScan {
  summary: FolderScanSummary;
  result: FolderScanResult;
}

export interface PluginConfig {
  name: string;
  enabled: boolean;
  options: string[];
}

export interface GlobalSettings {
  destinationFolder: string;
  plugins: PluginConfig[];
  noiseWords: string[];
}

export interface AppConfig {
  sourceFolder: string;
  global: GlobalSettings;
}

export interface LoadedConfig {
  path: string;
  config: AppConfig | null;
  error: string | null;
  defaultNoiseWords: string[];
}

export interface FolderOverride {
  destinationFolder: string | null;
  plugins: PluginConfig[];
  album: string | null;
  artist: string | null;
  pinnedAlbum: boolean;
  pinnedArtist: boolean;
}

export interface PlannedTrack {
  id: string;
  sourceFile: string;
  trackNumber: number;
  title: string;
  titleEdited: boolean;
  targetRelativePath: string;
  targetName: string;
  included: boolean;
  needsReview: boolean;
  reviewPrompt: string | null;
}

export interface TagConflict {
  field: "album" | "artist";
  names: string[];
}

export interface PlannedSubfolder {
  id: string;
  name: string;
  album: string;
  artist: string;
  effectiveDestination: string;
  needsReview: boolean;
  prompt: string | null;
  tracks: PlannedTrack[];
  warnings: string[];
  conflicts: TagConflict[];
}

export interface Plan {
  sourceFolder: string;
  globalPrompt: string | null;
  highlightDestination: boolean;
  subfolders: Record<string, PlannedSubfolder>;
}

export type PlanState = Plan | null;

export interface CalculatePlanRequest {
  sourceFolder: string;
  global: GlobalSettings;
  overrides: Record<string, FolderOverride>;
  existingPlan: Plan | null;
}

export interface ExecutePlanRequest {
  sourceFolder: string;
  global: GlobalSettings;
  overrides: Record<string, FolderOverride>;
  plan: Plan;
}

// export interface ActionsEnabled {
//   albumTagging: boolean;
//   trackSorting: boolean;
//   volumeNormalisation: boolean;
//   coverArtHandling: boolean;
// }
//
// export interface SubfolderResult {
//   albumName: string;
//   artist: string;
//   sortedTrackNames: string[];
//   lyricsLink: string;
// }
//
// export interface SubfolderConfig {
//   id: string;
//   name: string;
//   mp3Count: number;
//   //these might need to be nullable
//   overrideEnabled: boolean;
//   customDestFolder: string;
//   customPattern: string;
//   calculatedResult: SubfolderResult | {}
// }
//
// export interface FolderScanSummary {
//   sourceFolder: string;
//   totalMp3s: number;
//   subfolderCount: number;
// }
//
// export interface FolderScanResult {
//   folders: SubfolderConfig[]
// }
//
// export interface FolderScan {
//   summary: FolderScanSummary,
//   result: FolderScanResult
// }
//
// export interface PluginConfig {
//   name: string;
//   enabled: boolean;
//   options: string[];
// }
//
// export interface GlobalSettings {
//   destinationFolder: string;
//   plugins: PluginConfig[];
// }
//
// export interface FolderOverride {
//   destinationFolder: string | null;
//   plugins: PluginConfig[];
//   album: string | null;
//   artist: string | null;
//   pinnedAlbum: boolean;
//   pinnedArtist: boolean;
// }
//
// export interface PlannedTrack {
//   id: string;
//   sourceFile: string;
//   trackNumber: number;
//   title: string;
//   targetRelativePath: string;
//   included: boolean;
//   needsReview: boolean;
//   reviewPrompt: string | null;
// }
//
// export interface PlannedSubfolder {
//   id: string;
//   name: string;
//   album: string;
//   artist: string;
//   effectiveDestination: string;
//   needsReview: boolean;
//   prompt: string | null;
//   tracks: PlannedTrack[];
//   warnings: string[];
// }
//
// export interface Plan {
//   sourceFolder: string;
//   globalPrompt: string | null;
//   highlightDestination: boolean;
//   subfolders: Record<string, PlannedSubfolder>;
// }
//
// export type PlanState = Plan | null;
//
// export interface CalculatePlanRequest {
//   sourceFolder: string;
//   global: GlobalSettings;
//   overrides: Record<string, FolderOverride>;
//   existingPlan: Plan | null;
// }
//
// export interface ExecutePlanRequest {
//   sourceFolder: string;
//   global: GlobalSettings;
//   overrides: Record<string, FolderOverride>;
//   plan: Plan;
// }


// export interface PlannedTrack {
//   id: string;
//   sourcePath: string;
//   trackNumber: number;
//   title: string;
//   artist: string;
//   album: string;
//   targetPath: string;
//   included: boolean;
// }
//
// export interface PlannedGroup {
//   id: string;
//   subfolderName: string;
//   album: string;
//   artist: string;
//   destinationFolder: string;
//   tracks: PlannedTrack[];
// }
//
// export interface ExecutionPlan {
//   sourceFolder: string;
//   groups: PlannedGroup[];
// }
