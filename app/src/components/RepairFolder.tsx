import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { translate } from "../i18n/message.ts";
import type { Fix, FolderKind } from "../types/musicVarnisher.ts";
import {
  folderState,
  problemCount,
  type LibraryRepair,
  type RepairFolderEntry,
} from "../hooks/useLibraryRepair";
import { lookupState } from "../hooks/useAlbumLookups";
import { CoverChoices } from "./CoverChoices";
import { IgnoreButtons } from "./IgnoreButtons";
import ignoreStyles from "./IgnoreButtons.module.css";
import { LookupNote } from "./LookupNote";
import { NameChoices } from "./NameChoices";
import styles from "./RepairFolder.module.css";

export interface RepairFolderProps {
  folder: RepairFolderEntry;
  repair: LibraryRepair;
}

/** Searches the Cover Art Archive for this folder, when the user asks for it. */
function CoverSearch({
  folder,
  repair,
}: {
  folder: string;
  repair: LibraryRepair;
}) {
  const { t } = useTranslation();
  const report = repair.folders.find((f) => f.name === folder)?.report;
  const state = lookupState(repair.lookups.states, "cover", folder);
  const hasCoverFix = report?.fixes.some((fix) => fix.kind === "cover");
  const query = report?.coverSearch;
  return (
    <div className={styles.coverSearch}>
      <button
        type="button"
        className={styles.searchBtn}
        disabled={!query || repair.isBusy || state?.status === "pending"}
        title={
          query
            ? t("repair.searchesFor", query)
            : t("repair.needsNamesHint")
        }
        onClick={() => repair.searchCover(folder)}
      >
        {t("repair.searchCover")}
      </button>
      {!query && (
        <span className={styles.note}>
          {t("repair.needsNames")}
        </span>
      )}
      {/* Otherwise the cover fix shows it */}
      {!hasCoverFix && (
        <LookupNote className={styles.note} kind="cover" state={state} />
      )}
    </div>
  );
}

export function RepairFolder({ folder, repair }: RepairFolderProps) {
  const { t } = useTranslation();
  const { name, report, initialState } = folder;
  const state = folderState(report);
  const isIgnored = Boolean(repair.ignored[name]);
  const folderClass = [
    styles.folder,
    state === "choice" && !isIgnored ? styles.needsChoice : "",
    isIgnored ? ignoreStyles.ignoredFolder : "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <details
      className={folderClass}
      open={(initialState === "choice" && !isIgnored) || undefined}
    >
      <summary className={styles.summary}>
        <span className={styles.name} title={name}>
          {name}
        </span>
        <span className={styles.badge}>{t("repair.tracks", { count: report.trackCount })}</span>
        <span className={`${styles.badge} ${styles[state]}`}>
          {state === "choice" && t("repair.needsChoice")}
          {state === "ready" && 
            t("repair.problems", { count: problemCount(report) })}
          {state === "fine" && t("repair.fine")}
        </span>
        <IgnoreButtons
          isIgnored={isIgnored}
          disabled={repair.isBusy}
          onToggle={() => repair.setFolderIgnored(name, !isIgnored)}
          onOnlyThis={() => repair.ignoreAllBut(name)}
          onAllButThis={() => repair.ignoreOnly(name)}
        />
      </summary>

      {isIgnored ? (
        <div className={styles.body}>
          <p className={styles.note}>
            {t("repair.ignored")}
          </p>
        </div>
      ) : (
        <div className={styles.body}>
          <label className={styles.kind}>
            {t("repair.kindLabel")}
            <select
              className={styles.select}
              value={report.kind}
              disabled={repair.isBusy}
              onChange={(e) =>
                repair.decide(name, { kind: e.target.value as FolderKind })
              }
            >
              <option value="album">{t("repair.kind.album")}</option>
              <option value="playlist">{t("repair.kind.playlist")}</option>
            </select>
            {report.kind === "playlist" && (
              <span className={styles.note}>
                {t("repair.playlistNote")}
              </span>
            )}
          </label>

          {report.kind === "album" && (
            <CoverSearch folder={name} repair={repair} />
          )}

          {report.unreadable.length > 0 && (
            <p className={styles.warning}>
              {t("repair.unreadable", { files: report.unreadable.join(", ") })}
            </p>
          )}

          <LookupNote
            className={styles.note}
            kind="lyrics"
            state={lookupState(repair.lookups.states, "lyrics", name)}
          />
          <LookupNote
            className={styles.note}
            kind="genres"
            state={lookupState(repair.lookups.states, "genres", name)}
          />
          <LookupNote
            className={styles.note}
            kind="volume"
            state={lookupState(repair.measuring.states, "volume", name)}
          />
          {report.volumeProblem && (
            <p className={styles.warning}>
              {t("repair.volumeProblem", {
                reason: translate(t, report.volumeProblem),
              })}
            </p>
          )}

          {report.fixes.map((fix) => (
            <FixRow key={fix.kind} folder={name} fix={fix} repair={repair} />
          ))}
        </div>
      )}
    </details>
  );
}

interface FixRowProps {
  folder: string;
  fix: Fix;
  repair: LibraryRepair;
}

function FixRow({ folder, fix, repair }: FixRowProps) {
  const { t } = useTranslation();
  const [typedName, setTypedName] = useState<string>("");
  const { kind } = fix;
  const isTag = kind === "artist" || kind === "album";
  const typeLabel =
    kind === "artist" ? t("repair.typeArtist") : t("repair.typeAlbum");
  const changes = fix.changes.map(({ before, after }) => ({
    before: translate(t, before),
    after: translate(t, after),
  }));
  const choices =
    fix.chosenName !== null && !fix.names.includes(fix.chosenName)
      ? [...fix.names, fix.chosenName]
      : fix.names;

  function handleTyped(event: FormEvent) {
    event.preventDefault();
    const value = typedName.trim();
    if (isTag && value) {
      repair.choose(folder, kind, { [kind]: value });
      setTypedName("");
    }
  }

  return (
    <div className={styles.fix}>
      <label className={styles.fixLabel}>
        <input
          type="checkbox"
          checked={fix.enabled}
          disabled={fix.needsChoice || fix.cover?.isKept || repair.isBusy}
          onChange={() => repair.toggleFix(folder, kind)}
        />
        <strong>{t(`repair.fix.${kind}`)}</strong>
        <span className={styles.note}>{translate(t, fix.problem)}</span>
      </label>

      {(kind === "album" || kind === "cover") && (
        <LookupNote
          className={styles.note}
          kind={kind}
          state={lookupState(repair.lookups.states, kind, folder)}
        />
      )}

      {fix.cover && repair.check && (
        <CoverChoices
          parentFolder={repair.check.libraryFolder}
          folder={folder}
          report={fix.cover}
          disabled={repair.isBusy}
          onChoose={(cover) => repair.choose(folder, kind, { cover })}
        />
      )}

      {isTag && fix.canChoose && choices.length > 0 && (
        <NameChoices
          label={t("repair.clickToUse")}
          names={choices}
          selected={fix.chosenName}
          onPick={(picked) => repair.choose(folder, kind, { [kind]: picked })}
        />
      )}

      {isTag && fix.canChoose && (
        <form className={styles.typed} onSubmit={handleTyped}>
          <input
            className={styles.input}
            type="text"
            value={typedName}
            onChange={(e) => setTypedName(e.target.value)}
            placeholder={typeLabel}
            aria-label={typeLabel}
          />
          <button
            type="submit"
            className={styles.useBtn}
            disabled={!typedName.trim() || repair.isBusy}
          >
            {t("repair.use")}
          </button>
        </form>
      )}

      {fix.numberSources.length > 0 && (
        <NameChoices
          label={t("repair.clickToUse")}
          names={fix.numberSources}
          selected={fix.chosenNumberSource}
          labelOf={(source) => t(`repair.numbering.${source}`)}
          onPick={(numbering) => repair.choose(folder, kind, { numbering })}
        />
      )}

      {fix.changes.length > 0 && (
        <ul
          className={`${styles.changes} ${fix.enabled ? "" : styles.disabled}`}
        >
          {changes.map((change) => (
            <li key={`${change.before}→${change.after}`}>
              <span className={styles.before}>{change.before}</span>
              <span className={styles.arrow} aria-label={t("repair.becomes")}>
                →
              </span>
              <span className={styles.after}>{change.after}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
