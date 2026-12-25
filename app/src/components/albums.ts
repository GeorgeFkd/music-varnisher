export interface InAlbum {
  artist: string | null;
  album: string | null;
  folder: string;
}

/** The last part of a path */
export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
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

export function byFolder<T extends InAlbum>(items: T[]): [string, T[]][] {
  const groups = new Map<string, T[]>();
  for (const item of items) {
    groups.set(item.folder, [...(groups.get(item.folder) ?? []), item]);
  }
  return [...groups].sort(([a], [b]) => a.localeCompare(b));
}
