import type { MouseEvent } from "react";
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
  return (
    <span className={styles.actions}>
      {isIgnored && <span className={styles.badge}>ignored</span>}
      <button
        type="button"
        className={styles.btn}
        disabled={disabled}
        onClick={summaryAction(onToggle)}
      >
        {isIgnored ? "Include" : "Ignore"}
      </button>
      <button
        type="button"
        className={styles.btn}
        disabled={disabled}
        title="Include only this folder and ignore the others"
        onClick={summaryAction(onOnlyThis)}
      >
        Only this
      </button>
      <button
        type="button"
        className={styles.btn}
        disabled={disabled}
        title="Ignore only this folder and include the others"
        onClick={summaryAction(onAllButThis)}
      >
        All but this
      </button>
    </span>
  );
}

export interface IgnoredSummaryProps {
  count: number;
  total: number;
  /** What happens to them, as in "not repaired" */
  effect: string;
  disabled?: boolean;
  onIncludeAll: () => void;
}

export function IgnoredSummary({
  count,
  total,
  effect,
  disabled = false,
  onIncludeAll,
}: IgnoredSummaryProps) {
  if (count === 0) return null;
  return (
    <p className={styles.summary}>
      Ignoring {count} of {total} folder(s): they are {effect}.{" "}
      <button
        type="button"
        className={styles.btn}
        disabled={disabled}
        onClick={onIncludeAll}
      >
        Include all
      </button>
    </p>
  );
}
