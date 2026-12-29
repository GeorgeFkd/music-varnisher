import { useTranslation } from "react-i18next";
import { useCopy } from "../hooks/useCopy.ts";
import styles from "./CopyablePath.module.css";

export interface CopyablePathProps {
  /** Null or empty if it isn't known */
  path: string | null;
  /** For screen readers, as in "Copy the path of the settings file" */
  copyLabel: string;
}

/** A path with a button that copies it to the clipboard. */
export function CopyablePath({ path, copyLabel }: CopyablePathProps) {
  const { t } = useTranslation();
  const { state, copy } = useCopy();

  return (
    <div className={styles.row}>
      <span className={styles.path}>{path || t("path.notAvailable")}</span>
      {path && (
        <button
          type="button"
          className={styles.copyBtn}
          onClick={() => void copy(path)}
          aria-label={copyLabel}
          title={t("path.copyPath")}
        >
          <svg
            viewBox="0 0 24 24"
            width="14"
            height="14"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
            strokeLinejoin="round"
            aria-hidden="true"
          >
            {state === "copied" ? (
              <path d="M5 13l4 4L19 7" />
            ) : (
              <>
                <rect x="5" y="4" width="14" height="17" rx="2" />
                <path d="M9 4V2.5h6V4M9 10h6M9 14h6" />
              </>
            )}
          </svg>
          <span role="status">{t(`path.${state}`)}</span>
        </button>
      )}
    </div>
  );
}
