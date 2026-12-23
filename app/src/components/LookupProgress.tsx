import type { AlbumLookups, LookupKind } from "../hooks/useAlbumLookups";
import styles from "./LookupProgress.module.css";

const PLURALS: Record<LookupKind, string> = {
  album: "albums",
  cover: "covers",
  lyrics: "lyrics",
  volume: "volume",
  genres: "genres",
};

export interface LookupProgressProps {
  lookups: AlbumLookups;
}

export function LookupProgress({ lookups }: LookupProgressProps) {
  const { progress, problem } = lookups;
  return (
    <>
      {progress && (
        <div className={styles.row} role="status">
          <progress value={progress.done} max={progress.total} />
          <span className={styles.text}>
            {progress.kind === "volume"
              ? "Measuring the volume of the albums"
              : `Looking up ${PLURALS[progress.kind]} online`}
            , {progress.done + 1} of {progress.total}: {progress.folder}
          </span>
          <button
            type="button"
            className={styles.cancelBtn}
            onClick={lookups.cancel}
          >
            {progress.kind === "volume" ? "Cancel measuring" : "Cancel lookup"}
          </button>
        </div>
      )}
      {problem && (
        <p className={styles.problem} role="alert">
          {problem}
        </p>
      )}
    </>
  );
}
