import type { MissingItem } from "../types/musicVarnisher.ts";

export interface InAlbum {
  artist: string | null;
  album: string | null;
  folder: string;
}

/** The last part of a path */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** "Artist Title" in one line, to search for it. The name of the file if it has no title. */
export function searchText(
  artist: string | null,
  title: string | null,
  path: string
): string {
  const name = title?.trim() || fileName(path).replace(/\.[^.]+$/, "");
  // Several artists in one tag are separated by a zero byte
  return `${artist ?? ""} ${name}`.replaceAll("\0", " ").replace(/\s+/g, " ").trim();
}

/** "Artist – Album", or the name of the folder if they aren't known. */
export function albumName({ artist, album, folder }: InAlbum): string {
  if (!album) return fileName(folder);
  // Several artists in one tag are separated by a zero byte
  return [artist, album]
    .filter((name) => name)
    .join(" – ")
    .replaceAll("\0", " / ");
}

/** Not before the oldest search of its songs. `null` if a song wasn't searched again yet. */
export function searchedAt(songs: MissingItem[]): number | null {
  const times = songs.map((song) => song.searchedAt ?? null);
  return times.includes(null) ? null : Math.min(...times.map(Number));
}

/** The ones that were searched again without success are at the end, in their albums as well. */
export function searchedLast(
  albums: [string, MissingItem[]][]
): [string, MissingItem[]][] {
  const isSearched = (songs: MissingItem[]) => Number(searchedAt(songs) !== null);
  return albums
    .map(([folder, songs]): [string, MissingItem[]] => [
      folder,
      songs.toSorted((a, b) => isSearched([a]) - isSearched([b])),
    ])
    .sort(([, a], [, b]) => isSearched(a) - isSearched(b));
}

/** In the format of the system */
export function formatTime(seconds: number): string {
  return new Date(seconds * 1000).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

export function byFolder<T extends InAlbum>(items: T[]): [string, T[]][] {
  const groups = new Map<string, T[]>();
  for (const item of items) {
    groups.set(item.folder, [...(groups.get(item.folder) ?? []), item]);
  }
  return [...groups].sort(([a], [b]) => a.localeCompare(b));
}
