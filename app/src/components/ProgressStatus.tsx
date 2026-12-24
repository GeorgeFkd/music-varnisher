import { useTranslation } from "react-i18next";
import { translate } from "../i18n/message.ts";
import type { ExecuteProgress } from "../types/musicVarnisher.ts";

export interface ProgressStatusProps {
  progress: ExecuteProgress | null;
}

export function ProgressStatus({ progress }: ProgressStatusProps) {
  const { t } = useTranslation();
  if (!progress) return null;
  return (
    <div aria-live="polite">
      <progress value={progress.current} max={Math.max(progress.total, 1)} />{" "}
      <span>
        {progress.current}/{progress.total} — {translate(t, progress.message)}
      </span>
    </div>
  );
}
