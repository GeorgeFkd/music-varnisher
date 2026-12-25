import { useCallback, useEffect, useRef, useState } from "react";
import { listMissing, listVideos } from "../api/musicVarnisher.ts";
import { errorText, type Text } from "../i18n/message.ts";
import type { MissingItem, VideoItem } from "../types/musicVarnisher.ts";

/** Lookups finish about once per second, and every refresh reads the files of the list. */
const REFRESH_DELAY_MS = 3000;

/**
 * What the Repair page lists: what wasn't found online, and the official videos.
 * `videosFile` is empty until the settings are loaded. The songs are in `libraryFolder`.
 */
export function useMissing(videosFile: string, libraryFolder: string) {
  const [videos, setVideos] = useState<VideoItem[]>([]);
  const [items, setItems] = useState<MissingItem[]>([]);
  const [errorMessage, setErrorMessage] = useState<Text | null>(null);
  const [isSaving, setIsSaving] = useState<boolean>(false);
  const timer = useRef<number | undefined>(undefined);
  // Only the last answer counts
  const latestRequest = useRef<number>(0);

  const refresh = useCallback(async () => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    latestRequest.current += 1;
    const request = latestRequest.current;
    try {
      const found = await listMissing(libraryFolder);
      if (latestRequest.current === request) setItems(found);
      if (!videosFile) return;
      const foundVideos = await listVideos(videosFile, libraryFolder);
      if (latestRequest.current === request) setVideos(foundVideos);
    } catch (err) {
      if (latestRequest.current === request) setErrorMessage(errorText(err));
    }
  }, [videosFile, libraryFolder]);

  /** Several changes in a short time are one refresh. */
  const refreshSoon = useCallback(() => {
    timer.current ??= window.setTimeout(() => void refresh(), REFRESH_DELAY_MS);
  }, [refresh]);

  useEffect(() => {
    timer.current = window.setTimeout(() => void refresh(), 0);
    return () => {
      window.clearTimeout(timer.current);
      timer.current = undefined;
    };
  }, [refresh]);

  /** False if it failed, then the error is shown. */
  async function change(task: () => Promise<void>): Promise<boolean> {
    setErrorMessage(null);
    setIsSaving(true);
    try {
      await task();
      await refresh();
      return true;
    } catch (err) {
      setErrorMessage(errorText(err));
      return false;
    } finally {
      setIsSaving(false);
    }
  }

  const open = items.filter((item) => item.state === "open");
  return {
    genres: open.filter((item) => item.kind === "genres"),
    withoutLyrics: open.filter(
      (item) => item.kind === "lyrics" && item.lyrics === "none"
    ),
    plainLyrics: open.filter(
      (item) => item.kind === "lyrics" && item.lyrics === "plain"
    ),
    /** Also the songs that were marked as instrumental */
    notNeeded: items.filter((item) => item.state !== "open"),
    videos,
    videosFile,
    errorMessage,
    isSaving,
    refresh,
    refreshSoon,
    change,
  };
}

export type Missing = ReturnType<typeof useMissing>;
