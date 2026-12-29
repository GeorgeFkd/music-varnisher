import { useRef, useState } from "react";
import { searchLyricsAgain } from "../api/musicVarnisher.ts";
import { errorText, type Text } from "../i18n/message.ts";
import type { MissingItem, SearchAnswer } from "../types/musicVarnisher.ts";
import type { Missing } from "./useMissing.ts";

export interface LyricsSearch {
  album: string;
  isRunning: boolean;
  total: number;
  counts: Record<SearchAnswer, number>;
  /** Why it stopped early */
  error: Text | null;
}

export function searchedCount({ counts }: LyricsSearch): number {
  return counts.timed + counts.plain + counts.instrumental + counts.notFound;
}

/** Looks online for the lyrics of an album again, one song after the other. */
export function useLyricsSearch(
  missing: Missing,
  cacheFile: string,
  onFolderChanged: (folder: string) => void
) {
  const [search, setSearch] = useState<LyricsSearch | null>(null);
  const shouldStop = useRef<boolean>(false);

  async function start(album: string, songs: MissingItem[]) {
    shouldStop.current = false;
    let current: LyricsSearch = {
      album,
      isRunning: true,
      total: songs.length,
      counts: { timed: 0, plain: 0, instrumental: 0, notFound: 0 },
      error: null,
    };
    setSearch(current);
    await missing.change(async () => {
      for (const song of songs) {
        if (shouldStop.current) break;
        try {
          const answer = await searchLyricsAgain(song.path, cacheFile);
          const { counts } = current;
          current = {
            ...current,
            counts: { ...counts, [answer]: counts[answer] + 1 },
          };
          setSearch(current);
        } catch (err) {
          // The other songs would most likely fail as well
          current = { ...current, error: errorText(err) };
          break;
        }
      }
    });
    setSearch({ ...current, isRunning: false });
    if (current.counts.timed + current.counts.plain > 0) {
      onFolderChanged(songs[0].folder);
    }
  }

  return {
    search,
    start,
    stop: () => {
      shouldStop.current = true;
    },
    close: () => setSearch(null),
  };
}
