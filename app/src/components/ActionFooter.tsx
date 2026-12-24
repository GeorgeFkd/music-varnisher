import { useTranslation } from "react-i18next";
import { ErrorMessage } from "./ErrorMessage";
import { LookupProgress } from "./LookupProgress";
import type { AlbumLookups } from "../hooks/useAlbumLookups";
import { translate, type Text } from "../i18n/message";
import styles from "./ActionFooter.module.css";

interface ActionFooterProps {
  statusMessage: Text;
  errorMessage: Text | null;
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
  const { t } = useTranslation();
  // Albums that are about to be found would end up in "Unknown Album"
  const isLookingUp = lookups.progress !== null;
  const executeHint = isLookingUp
    ? t("library.waitForLookup")
    : t("library.calculateFirst");

  return (
    <div className={styles.footer}>
      <LookupProgress lookups={lookups} />
      <LookupProgress lookups={measuring} />
      <div className={styles.statusBar} aria-live="polite">
        {isBusy ? t("common.working") : translate(t, statusMessage)}
      </div>

      <ErrorMessage message={errorMessage} />

      <div className={styles.footerActions}>
        <button
          type="button"
          className={styles.secondaryBtn}
          onClick={onCalculateChanges}
          disabled={isBusy}
        >
          {t("library.calculate")}
        </button>
        <button
          type="button"
          className={styles.primaryBtn}
          onClick={onExecutePlan}
          disabled={isBusy || !hasPlan || isLookingUp}
          title={hasPlan && !isLookingUp ? undefined : executeHint}
        >
          {t("library.execute")}
        </button>
      </div>
    </div>
  );
}
