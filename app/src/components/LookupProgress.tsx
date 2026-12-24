import { useTranslation } from "react-i18next";
import type { AlbumLookups } from "../hooks/useAlbumLookups";
import { translate } from "../i18n/message";
import styles from "./LookupProgress.module.css";

export interface LookupProgressProps {
  lookups: AlbumLookups;
}

export function LookupProgress({ lookups }: LookupProgressProps) {
  const { t } = useTranslation();
  const { progress, problem } = lookups;
  return (
    <>
      {progress && (
        <div className={styles.row} role="status">
          <progress value={progress.done} max={progress.total} />
          <span className={styles.text}>
            {t(`lookup.${progress.kind}.progress`, {
              current: progress.done + 1,
              total: progress.total,
              name: progress.folder,
            })}
          </span>
          <button
            type="button"
            className={styles.cancelBtn}
            onClick={lookups.cancel}
          >
            {progress.kind === "volume"
              ? t("lookup.cancelMeasuring")
              : t("lookup.cancel")}
          </button>
        </div>
      )}
      {problem && (
        <p className={styles.problem} role="alert">
          {translate(t, problem)}
        </p>
      )}
    </>
  );
}
