import type { LookupState } from "../hooks/useAlbumLookups";

export interface LookupNoteProps {
  className?: string;
  state: LookupState | undefined;
}

/** What the online lookup of one folder is doing. */
export function LookupNote({ className, state }: LookupNoteProps) {
  if (!state) return null;
  return (
    <p className={className}>
      {state.status === "pending" && "Looking up the album online…"}
      {state.status === "found" && "Album found online."}
      {state.status === "failed" &&
        `Nothing was found online: ${state.message ?? "unknown reason"}.`}
    </p>
  );
}
