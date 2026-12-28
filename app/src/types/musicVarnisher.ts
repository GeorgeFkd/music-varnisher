import type { Message, Text } from "../i18n/message.ts";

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
  /** Change the library itself instead of copying to the destination */
  inPlace: boolean;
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
  /** The library itself is changed, instead of copying to a destination */
  inPlace: boolean;
  /** Names of the enabled plugins */
  actions: string[];
  noiseWords: string[];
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
export type NumberSource = "tags" | "fileNames" | "modified";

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
  /** Not searched, as the user filled them in */
  isOwn: boolean;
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

export interface SearchedSong extends LyricsQuery {
  outcome: "found" | "plain" | "missing";
}

/** The answers of the online lookups for a folder */
export interface FolderSearch {
  artist: string | null;
  album: string | null;
  /** Null if they weren't searched */
  genresMissing: boolean | null;
  songs: SearchedSong[];
}

export type MissingKind = "genres" | "lyrics";

/** Something that wasn't found online, with what the files have now */
export interface MissingItem {
  kind: MissingKind;
  /** Of the folder for genres, of the song for lyrics */
  path: string;
  artist: string | null;
  album: string | null;
  title: string | null;
  state: "open" | "saved" | "notNeeded" | "instrumental";
  /** When it was last searched for again without success, in seconds since 1970 */
  searchedAt?: number;
  folder: string;
  lyrics: LyricsState;
  genres: string[];
  songs: number;
  /** Why it can't be changed now */
  problem: Message | null;
}

export interface LyricsLookup {
  found: Record<string, LyricsRef>;
  /** Every song that was searched, without the ones after a failure */
  songs: SearchedSong[];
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

/** What the user typed in for a song */
export interface TrackEdit {
  title: string | null;
  number: number | null;
  /** Not copied, or not changed in place */
  leftOut: boolean;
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
  /** By file name */
  tracks: Record<string, TrackEdit>;
  /** Where this folder is copied to, instead of the destination of all */
  destination: string | null;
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

/** A song as it will be */
export interface Song {
  file: string;
  targetName: string;
  title: string | null;
  number: number | null;
  lyrics: LyricsState;
  leftOut: boolean;
}

export interface FolderReport {
  kind: FolderKind;
  trackCount: number;
  /** The names of an album as they will be, if they are known */
  artist: string | null;
  album: string | null;
  isAlbumMissing: boolean;
  coverQuery: { artist: string; album: string } | null;
  /** What to search for when the user asks for a cover, only for albums with known names */
  coverSearch: { artist: string; album: string } | null;
  lyricsQueries: LyricsQuery[];
  needsVolume: boolean;
  volumeProblem: Message | null;
  unreadable: string[];
  fixes: Fix[];
  /** By file name, without the unreadable ones */
  songs: Song[];
}

export interface AlbumLookup {
  album: string | null;
  message: Message | null;
  serviceFailed: boolean;
  cacheProblem: Message | null;
}

export interface LibraryCheck {
  folders: { name: string; report: FolderReport }[];
}

export interface RepairResult {
  /** The library or the destination */
  path: string;
  /** Copied, or changed in place */
  folders: number;
  files: number;
  unrepairedFolders: string[];
  officialVideos: number;
  /** Links, which are not copied */
  skippedFiles: string[];
  /** Set if it stopped before everything was done */
  error: Message | null;
  /** The files are fine, but the list of the Repair page could not be saved */
  listProblem: Message | null;
}

/** A song that was an official video before its name was cleaned */
export interface VideoItem {
  artist: string | null;
  title: string;
  album: string | null;
  file: string;
  folder: string;
  /** The file isn't there right now */
  isGone: boolean;
}

export interface ReplacementPreview {
  oldSeconds: number | null;
  newSeconds: number;
}

export interface Replaced {
  /** Where the video version is now */
  backup: string;
  /** Things that didn't work, although the song was replaced */
  notes: Message[];
}

/** What another search for the lyrics of a song has changed */
export type SearchAnswer = "timed" | "plain" | "instrumental" | "notFound";
