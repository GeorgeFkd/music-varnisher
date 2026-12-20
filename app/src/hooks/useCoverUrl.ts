import { useEffect, useRef, useState } from "react";
import { loadCover } from "../api/musicVarnisher.ts";
import type { CoverOption } from "../types/musicVarnisher.ts";

/** Loads an image once it is needed, for the `src` of an `img`. */
export function useCoverUrl(
  parentFolder: string,
  folder: string,
  option: CoverOption,
  isNeeded: boolean
) {
  const [url, setUrl] = useState<string | null>(null);
  const [hasFailed, setHasFailed] = useState<boolean>(false);
  // The same image can come from another object after an update
  const latestOption = useRef<CoverOption>(option);

  useEffect(() => {
    latestOption.current = option;
  }, [option]);

  useEffect(() => {
    if (!isNeeded) return;
    let objectUrl: string | null = null;
    let isOutdated = false;
    const { id, source } = latestOption.current;
    loadCover(parentFolder, folder, { id, source })
      .then((data) => {
        if (isOutdated) return;
        objectUrl = URL.createObjectURL(new Blob([data]));
        setUrl(objectUrl);
      })
      .catch(() => {
        if (!isOutdated) setHasFailed(true);
      });
    return () => {
      isOutdated = true;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [isNeeded, parentFolder, folder, option.id]);

  return { url, hasFailed, onError: () => setHasFailed(true) };
}
