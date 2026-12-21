import { ErrorMessage } from "./ErrorMessage";
import { LookupProgress } from "./LookupProgress";
import type { AlbumLookups } from "../hooks/useAlbumLookups";
import styles from "./ActionFooter.module.css";

interface ActionFooterProps {
  statusMessage: string;
  errorMessage: string | null;
  isBusy: boolean;
  hasPlan: boolean;
  lookups: AlbumLookups;
  measuring: AlbumLookups;
  onCalculateChanges: () => void;
  onExecutePlan: () => void;
}

export function ActionFooter({
  statusMessage,
  errorMessage,
  isBusy,
  hasPlan,
  lookups,
  measuring,
  onCalculateChanges,
  onExecutePlan,
}: ActionFooterProps) {
  // Albums that are about to be found would end up in "Unknown Album"
  const isLookingUp = lookups.progress !== null;
  const executeHint = isLookingUp
    ? "Wait for the online lookup or cancel it first"
    : "Calculate changes first";

  return (
    <div className={styles.footer}>
      <LookupProgress lookups={lookups} />
      <LookupProgress lookups={measuring} />
      <div className={styles.statusBar} aria-live="polite">
        {isBusy ? "Working..." : statusMessage}
      </div>

      <ErrorMessage message={errorMessage} />

      <div className={styles.footerActions}>
        <button
          type="button"
          className={styles.secondaryBtn}
          onClick={onCalculateChanges}
          disabled={isBusy}
        >
          Calculate Changes
        </button>
        <button
          type="button"
          className={styles.primaryBtn}
          onClick={onExecutePlan}
          disabled={isBusy || !hasPlan || isLookingUp}
          title={hasPlan && !isLookingUp ? undefined : executeHint}
        >
          Execute
        </button>
      </div>
    </div>
  );
}
