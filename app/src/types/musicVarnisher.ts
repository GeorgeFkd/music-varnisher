import type { Message, Text } from "../i18n/message.ts";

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
  /** Tags the user doesn't want */
  tagRules: TagRule[];
  /** Genres found online with fewer votes are left out */
  genreMinVotes: number;
}

/** A tag, as in COMM, TXXX:purl or ID3v1, and a regular expression for its text */
export interface TagRule {
  frame: string;
  pattern: string;
}

export interface AppConfig {
  sourceFolder: string;
  repairLibraryFolder: string;
  repairDestinationFolder: string;
  repairUniformNames: boolean;
  repairArtistAlbumFolders: boolean;
  repairInPlace: boolean;
  albumCacheFile: string;
  officialVideosFile: string;
  /** As in the names of the files in `locales`, empty for the one of the system */
  language: string;
  global: GlobalSettings;
}

/** Exported settings. Parts that are missing stay as they are when importing. */
export interface SettingsFile {
  librarySettings?: {
    /** Whether each action is enabled, by the name of its plugin */
    actions?: Record<string, boolean>;
  };
  repairSettings?: {
    uniformNames?: boolean;
    artistAlbumFolders?: boolean;
  };
  settings?: {
    noiseWords?: string[];
    tagRules?: TagRule[];
    genreMinVotes?: number;
  };
}

export interface LoadedConfig {
  path: string;
  config: AppConfig | null;
  error: Message | null;
  defaultNoiseWords: string[];
  albumCacheFile: string;
  officialVideosFile: string;
}

export interface ExecuteProgress {
  current: number;
  total: number;
  message: Message;
}

/** What a library is checked and repaired with */
export interface CheckSettings {
  libraryFolder: string;
  noiseWords: string[];
  /** Use the "T001-" form for all file names */
  uniformNames: boolean;
  /** Move albums to "Artist/Album" folders */
  artistAlbumFolders: boolean;
  /** Also the volume tags of each song */
  trackVolume: boolean;
  tagRules: TagRule[];
}

export type FolderKind = "album" | "playlist";
export type FixKind =
  | "artist"
  | "album"
  | "cover"
  | "titles"
  | "fileNames"
  | "numbers"
  | "lyrics"
  | "volume"
  | "tags"
  | "genres"
  | "folder";
export type NumberSource = "tags" | "fileNames" | "alphabetical";

export type CoverSource =
  | { kind: "track"; file: string }
  | { kind: "folder"; file: string }
  | { kind: "image"; path: string }
  | { kind: "download"; path: string };

export interface CoverRef {
  id: string;
  source: CoverSource;
}

export type CoverChoice = { kind: "keep" } | ({ kind: "use" } & CoverRef);

export interface CoverOption extends CoverRef {
  trackCount: number;
  width: number;
  height: number;
}

export interface CoverReport {
  state: "same" | "incomplete" | "different" | "playlist" | "missing";
  options: CoverOption[];
  chosen: CoverRef | null;
  isKept: boolean;
  needsChoice: boolean;
  problem: Message | null;
}

export interface GenreLookup {
  /** The most voted first, empty if none were found */
  genres: string[];
  /** The album had none with enough votes */
  fromArtist: boolean;
  message: Message | null;
  serviceFailed: boolean;
}

export interface CoverLookup {
  cover: CoverOption | null;
  message: Message | null;
  serviceFailed: boolean;
}

export type LyricsState = "none" | "plain" | "timed";

export interface LyricsRef {
  id: string;
  path: string;
  state: LyricsState;
}

export interface LyricsQuery {
  file: string;
  artist: string;
  title: string;
  album: string | null;
}

export interface LyricsLookup {
  found: Record<string, LyricsRef>;
  message: Message;
  serviceFailed: boolean;
}

/** Whole numbers, so values can be compared exactly */
export interface ReplayGain {
  gainHundredths: number;
  peakMillionths: number;
}

export interface MeasuredFile {
  name: string;
  size: number;
  modifiedSecs: number;
  modifiedNanos: number;
}

/** The album gain of all songs of a folder, with the files as they were measured */
export interface MeasuredGain {
  gain: ReplayGain;
  files: MeasuredFile[];
  /** Of each song on its own, in the order of the files. Null for a silent song. */
  tracks: (ReplayGain | null)[];
}

export interface RepairDecisions {
  kind: FolderKind | null;
  artist: string | null;
  album: string | null;
  numbering: NumberSource | null;
  onlineAlbum: string | null;
  cover: CoverChoice | null;
  onlineCover: CoverOption | null;
  onlineLyrics: Record<string, LyricsRef>;
  /** Found online, for albums only */
  onlineGenres: string[] | null;
  measuredGain: MeasuredGain | null;
  skipped: FixKind[];
}

export interface Fix {
  kind: FixKind;
  problem: Message;
  canChoose: boolean;
  needsChoice: boolean;
  enabled: boolean;
  names: string[];
  chosenName: string | null;
  numberSources: NumberSource[];
  chosenNumberSource: NumberSource | null;
  cover: CoverReport | null;
  changes: { before: Text; after: Text }[];
}

export interface FolderReport {
  kind: FolderKind;
  trackCount: number;
  isAlbumMissing: boolean;
  coverQuery: { artist: string; album: string } | null;
  /** What to search for when the user asks for a cover, only for albums with known names */
  coverSearch: { artist: string; album: string } | null;
  lyricsQueries: LyricsQuery[];
  needsVolume: boolean;
  volumeProblem: Message | null;
  unreadable: string[];
  fixes: Fix[];
}

export interface AlbumLookup {
  album: string | null;
  message: Message | null;
  serviceFailed: boolean;
  cacheProblem: Message | null;
}

export interface LibraryCheck {
  copyName: string;
  totalBytes: number;
  folders: { name: string; report: FolderReport }[];
}

export interface RepairResult {
  path: string;
  repairedFolders: number;
  unrepairedFolders: string[];
  copiedFiles: number;
  officialVideos: number;
  skippedFiles: string[];
}

export interface InPlaceResult {
  path: string;
  repairedFolders: number;
  unrepairedFolders: string[];
  changedFiles: number;
  officialVideos: number;
  error: Message | null;
}

export interface FolderOverride {
  destinationFolder: string | null;
  plugins: PluginConfig[];
  album: string | null;
  artist: string | null;
  pinnedAlbum: boolean;
  pinnedArtist: boolean;
  cover: CoverChoice | null;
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
  reviewPrompt: Message | null;
  lyricsState: LyricsState;
  lyrics: LyricsRef | null;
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
  prompt: Message | null;
  tracks: PlannedTrack[];
  warnings: Message[];
  conflicts: TagConflict[];
  needsLookup: boolean;
  cover: CoverReport | null;
  /** The songs don't all have the same album volume tags */
  needsVolume: boolean;
  measuredGain: MeasuredGain | null;
  /** Tags that the rules remove, and how many songs have each */
  unwantedTags: { tag: string; songs: number }[];
  /** Found online. Written to all songs, replacing their genres. */
  genres: string[];
}

export interface Plan {
  sourceFolder: string;
  globalPrompt: Message | null;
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
  officialVideosFile: string;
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
