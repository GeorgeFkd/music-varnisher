import type { ExecuteProgress } from "../types/musicVarnisher.ts";

export interface ProgressStatusProps {
  progress: ExecuteProgress | null;
}

export function ProgressStatus({ progress }: ProgressStatusProps) {
  if (!progress) return null;
  return (
    <div aria-live="polite">
      <progress value={progress.current} max={Math.max(progress.total, 1)} />{" "}
      <span>
        {progress.current}/{progress.total} — {progress.message}
      </span>
    </div>
  );
}
