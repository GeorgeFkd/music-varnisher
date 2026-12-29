import { useTranslation } from "react-i18next";
import { searchedCount, type LyricsSearch } from "../hooks/useLyricsSearch.ts";
import { ErrorMessage } from "./ErrorMessage.tsx";
import styles from "./Missing.module.css";

export interface LyricsSearchStatusProps {
  search: LyricsSearch;
  onStop: () => void;
  onClose: () => void;
}

/** Stays visible while scrolling, as an album leaves its section when lyrics were found. */
export function LyricsSearchStatus({
  search,
  onStop,
  onClose,
}: LyricsSearchStatusProps) {
  const { t } = useTranslation();
  const { album, isRunning, total, counts, error } = search;
  return (
    <div className={styles.searchStatus} role="status">
      <div className={styles.head}>
        <strong>{album}</strong>
        <span className={styles.track}>
          {isRunning
            ? t("repair.search.progress", { done: searchedCount(search), total })
            : t("repair.search.result", { ...counts })}
        </span>
        <button
          type="button"
          className={styles.btn}
          onClick={isRunning ? onStop : onClose}
        >
          {isRunning ? t("repair.search.stop") : t("repair.search.close")}
        </button>
      </div>
      <ErrorMessage message={error} />
    </div>
  );
}
