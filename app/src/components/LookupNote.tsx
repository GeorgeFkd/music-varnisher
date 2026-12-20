import type { LookupKind, LookupState } from "../hooks/useAlbumLookups";

export interface LookupNoteProps {
  className?: string;
  kind: LookupKind;
  state: LookupState | undefined;
}

const FOUND: Record<LookupKind, string> = {
  album: "Album found online",
  cover: "Cover found online",
  lyrics: "Lyrics found online",
};

/** What the online lookup of one folder is doing. */
export function LookupNote({ className, kind, state }: LookupNoteProps) {
  if (!state) return null;
  return (
    <p className={className}>
      {state.status === "pending" && `Looking up the ${kind} online…`}
      {state.status === "found" &&
        `${FOUND[kind]}${state.message ? `: ${state.message}` : ""}.`}
      {state.status === "failed" &&
        `No ${kind === "lyrics" ? kind : `${kind} was`} found online: ${state.message ?? "unknown reason"}.`}
    </p>
  );
}
