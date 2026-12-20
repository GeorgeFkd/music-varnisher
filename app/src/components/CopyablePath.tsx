import { useEffect, useState } from "react";
import styles from "./CopyablePath.module.css";

export interface CopyablePathProps {
  /** Null or empty if it isn't known */
  path: string | null;
  /** What the path is for, e.g. "settings file" */
  name: string;
}

type CopyState = "idle" | "copied" | "failed";

const LABELS: Record<CopyState, string> = {
  idle: "Copy",
  copied: "Copied",
  failed: "Can't copy",
};

const RESET_AFTER_MS = 2000;

/** A path with a button that copies it to the clipboard. */
export function CopyablePath({ path, name }: CopyablePathProps) {
  const [state, setState] = useState<CopyState>("idle");

  useEffect(() => {
    if (state === "idle") return;
    const timer = setTimeout(() => setState("idle"), RESET_AFTER_MS);
    return () => clearTimeout(timer);
  }, [state]);

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setState("copied");
    } catch {
      setState("failed");
    }
  }

  return (
    <div className={styles.row}>
      <span className={styles.path}>{path || "Not available"}</span>
      {path && (
        <button
          type="button"
          className={styles.copyBtn}
          onClick={() => void copy(path)}
          aria-label={`Copy the path of the ${name}`}
          title="Copy the path"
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
          <span role="status">{LABELS[state]}</span>
        </button>
      )}
    </div>
  );
}
