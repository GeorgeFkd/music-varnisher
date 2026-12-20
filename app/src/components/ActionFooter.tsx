import styles from "./ActionFooter.module.css";

interface ActionFooterProps {
  statusMessage: string;
  errorMessage: string | null;
  isBusy: boolean;
  hasPlan: boolean;
  onCalculateChanges: () => void;
  onExecutePlan: () => void;
}

export function ActionFooter({
  statusMessage,
  errorMessage,
  isBusy,
  hasPlan,
  onCalculateChanges,
  onExecutePlan,
}: ActionFooterProps) {
  return (
    <div className={styles.footer}>
      <div className={styles.statusBar} aria-live="polite">
        {isBusy ? "Working..." : statusMessage}
      </div>

      {errorMessage && (
        <div className={styles.errorBar} role="alert">
          {errorMessage}
        </div>
      )}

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
          disabled={isBusy || !hasPlan}
          title={hasPlan ? undefined : "Calculate changes first"}
        >
          Execute
        </button>
      </div>
    </div>
  );
}
