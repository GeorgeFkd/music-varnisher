import { useTranslation } from "react-i18next";
import type { LookupKind, LookupState } from "../hooks/useAlbumLookups";
import { translate } from "../i18n/message";

export interface LookupNoteProps {
  className?: string;
  kind: LookupKind;
  state: LookupState | undefined;
}

/** What the online lookup of one folder is doing. */
export function LookupNote({ className, kind, state }: LookupNoteProps) {
  const { t } = useTranslation();
  if (!state) return null;
  const details = state.message && translate(t, state.message);
  return (
    <p className={className}>
      {state.status === "pending" && t(`lookup.${kind}.pending`)}
      {state.status === "found" &&
        (details
          ? t(`lookup.${kind}.foundDetails`, { details })
          : t(`lookup.${kind}.found`))}
      {state.status === "failed" &&
        t(`lookup.${kind}.failed`, {
          reason: details ?? t("lookup.unknownReason"),
        })}
    </p>
  );
}
