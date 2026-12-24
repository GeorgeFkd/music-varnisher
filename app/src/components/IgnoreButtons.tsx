import type { MouseEvent } from "react";
import { useTranslation } from "react-i18next";
import styles from "./IgnoreButtons.module.css";

/** A button inside a folder's summary, which doesn't open or close the folder. */
function summaryAction(action: () => void) {
  return (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    action();
  };
}

export interface IgnoreButtonsProps {
  isIgnored: boolean;
  disabled?: boolean;
  onToggle: () => void;
  /** Include only this folder */
  onOnlyThis: () => void;
  /** Ignore only this folder */
  onAllButThis: () => void;
}

/** For working on a single folder, or on all but one. */
export function IgnoreButtons({
  isIgnored,
  disabled = false,
  onToggle,
  onOnlyThis,
  onAllButThis,
}: IgnoreButtonsProps) {
  const { t } = useTranslation();
  return (
    <span className={styles.actions}>
      {isIgnored && <span className={styles.badge}>{t("ignore.badge")}</span>}
      <button
        type="button"
        className={styles.btn}
        disabled={disabled}
        onClick={summaryAction(onToggle)}
      >
        {isIgnored ? t("ignore.include") : t("ignore.ignore")}
      </button>
      <button
        type="button"
        className={styles.btn}
        disabled={disabled}
        title={t("ignore.onlyThisHint")}
        onClick={summaryAction(onOnlyThis)}
      >
        {t("ignore.onlyThis")}
      </button>
      <button
        type="button"
        className={styles.btn}
        disabled={disabled}
        title={t("ignore.allButThisHint")}
        onClick={summaryAction(onAllButThis)}
      >
        {t("ignore.allButThis")}
      </button>
    </span>
  );
}

export interface IgnoredSummaryProps {
  count: number;
  /** How many are ignored, and what that means */
  text: string;
  disabled?: boolean;
  onIncludeAll: () => void;
}

export function IgnoredSummary({
  count,
  text,
  disabled = false,
  onIncludeAll,
}: IgnoredSummaryProps) {
  const { t } = useTranslation();
  if (count === 0) return null;
  return (
    <p className={styles.summary}>
      {text}{" "}
      <button
        type="button"
        className={styles.btn}
        disabled={disabled}
        onClick={onIncludeAll}
      >
        {t("ignore.includeAll")}
      </button>
    </p>
  );
}
