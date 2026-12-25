import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { translate } from "../i18n/message.ts";
import type { Fix, FolderKind } from "../types/musicVarnisher.ts";
import {
  folderState,
  problemCount,
  type Library,
  type LibraryFolder,
} from "../hooks/useLibrary";
import { lookupState } from "../hooks/useAlbumLookups";
import { CoverChoices } from "./CoverChoices";
import { IgnoreButtons } from "./IgnoreButtons";
import ignoreStyles from "./IgnoreButtons.module.css";
import { LookupNote } from "./LookupNote";
import { NameChoices } from "./NameChoices";
import { SongTable } from "./SongTable";
import styles from "./FolderCard.module.css";

export interface FolderCardProps {
  folder: LibraryFolder;
  library: Library;
  inPlace: boolean;
  destination: string;
}

/** Searches the Cover Art Archive for this folder, when the user asks for it. */
function CoverSearch({
  folder,
  library,
}: {
  folder: string;
  library: Library;
}) {
  const { t } = useTranslation();
  const report = library.folders.find((f) => f.name === folder)?.report;
  const state = lookupState(library.lookups.states, "cover", folder);
  const hasCoverFix = report?.fixes.some((fix) => fix.kind === "cover");
  const query = report?.coverSearch;
  return (
    <div className={styles.coverSearch}>
      <button
        type="button"
        className={styles.searchBtn}
        disabled={!query || library.isBusy || state?.status === "pending"}
        title={
          query
            ? t("library.searchesFor", query)
            : t("library.needsNamesHint")
        }
        onClick={() => library.searchCover(folder)}
      >
        {t("library.searchCover")}
      </button>
      {!query && (
        <span className={styles.note}>
          {t("library.needsNames")}
        </span>
      )}
      {/* Otherwise the cover fix shows it */}
      {!hasCoverFix && (
        <LookupNote className={styles.note} kind="cover" state={state} />
      )}
    </div>
  );
}

export function FolderCard({
  folder,
  library,
  inPlace,
  destination,
}: FolderCardProps) {
  const { t } = useTranslation();
  const { name, report, initialState } = folder;
  const state = folderState(report);
  const isIgnored = Boolean(library.ignored[name]);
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
        <span className={styles.badge}>{t("library.tracks", { count: report.trackCount })}</span>
        {report.unreadable.length > 0 && (
          <span className={`${styles.badge} ${styles.unreadable}`}>
            {t("library.unreadableSongs", { count: report.unreadable.length })}
          </span>
        )}
        {(state !== "ready" || problemCount(report) > 0) && (
          <span className={`${styles.badge} ${styles[state]}`}>
            {state === "choice" && t("library.needsChoice")}
            {state === "ready" &&
              t("library.problems", { count: problemCount(report) })}
            {state === "fine" && t("library.fine")}
          </span>
        )}
        <IgnoreButtons
          isIgnored={isIgnored}
          disabled={library.isBusy}
          onToggle={() => library.setFolderIgnored(name, !isIgnored)}
          onOnlyThis={() => library.ignoreAllBut(name)}
          onAllButThis={() => library.ignoreOnly(name)}
        />
      </summary>

      {isIgnored ? (
        <div className={styles.body}>
          <p className={styles.note}>
            {t("library.ignored")}
          </p>
        </div>
      ) : (
        <div className={styles.body}>
          <label className={styles.kind}>
            {t("library.kindLabel")}
            <select
              className={styles.select}
              value={report.kind}
              disabled={library.isBusy}
              onChange={(e) =>
                library.decide(name, { kind: e.target.value as FolderKind })
              }
            >
              <option value="album">{t("library.kind.album")}</option>
              <option value="playlist">{t("library.kind.playlist")}</option>
            </select>
            {report.kind === "playlist" && (
              <span className={styles.note}>
                {t("library.playlistNote")}
              </span>
            )}
          </label>

          {report.kind === "album" && library.isActionOn("cover_art") && (
            <CoverSearch folder={name} library={library} />
          )}

          {report.unreadable.length > 0 && (
            <p className={styles.warning}>
              {t("library.unreadable", { files: report.unreadable.join(", ") })}
            </p>
          )}

          <LookupNote
            className={styles.note}
            kind="lyrics"
            state={lookupState(library.lookups.states, "lyrics", name)}
          />
          <LookupNote
            className={styles.note}
            kind="genres"
            state={lookupState(library.lookups.states, "genres", name)}
          />
          <LookupNote
            className={styles.note}
            kind="volume"
            state={lookupState(library.measuring.states, "volume", name)}
          />
          {report.volumeProblem && (
            <p className={styles.warning}>
              {t("library.volumeProblem", {
                reason: translate(t, report.volumeProblem),
              })}
            </p>
          )}

          {report.fixes.map((fix) => (
            <FixRow key={fix.kind} folder={name} fix={fix} library={library} />
          ))}
          {report.fixes.length === 0 && (
            <p className={styles.note}>{t("library.noProblemsHere")}</p>
          )}

          <SongTable
            folder={folder}
            library={library}
            inPlace={inPlace}
            destination={destination}
          />
        </div>
      )}
    </details>
  );
}

interface FixRowProps {
  folder: string;
  fix: Fix;
  library: Library;
}

function FixRow({ folder, fix, library }: FixRowProps) {
  const { t } = useTranslation();
  const [typedName, setTypedName] = useState<string>("");
  const { kind } = fix;
  const isTag = kind === "artist" || kind === "album";
  const typeLabel =
    kind === "artist" ? t("library.typeArtist") : t("library.typeAlbum");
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
      library.choose(folder, kind, { [kind]: value });
      setTypedName("");
    }
  }

  return (
    <div className={styles.fix}>
      <label className={styles.fixLabel}>
        <input
          type="checkbox"
          checked={fix.enabled}
          disabled={fix.needsChoice || fix.cover?.isKept || library.isBusy}
          onChange={() => library.toggleFix(folder, kind)}
        />
        <strong>{t(`library.fix.${kind}`)}</strong>
        <span className={styles.note}>{translate(t, fix.problem)}</span>
      </label>

      {(kind === "album" || kind === "cover") && (
        <LookupNote
          className={styles.note}
          kind={kind}
          state={lookupState(library.lookups.states, kind, folder)}
        />
      )}

      {fix.cover && library.check && (
        <CoverChoices
          parentFolder={library.check.libraryFolder}
          folder={folder}
          report={fix.cover}
          disabled={library.isBusy}
          onChoose={(cover) => library.choose(folder, kind, { cover })}
        />
      )}

      {isTag && fix.canChoose && choices.length > 0 && (
        <NameChoices
          label={t("library.clickToUse")}
          names={choices}
          selected={fix.chosenName}
          onPick={(picked) => library.choose(folder, kind, { [kind]: picked })}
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
            disabled={!typedName.trim() || library.isBusy}
          >
            {t("library.use")}
          </button>
        </form>
      )}

      {fix.numberSources.length > 0 && (
        <NameChoices
          label={t("library.clickToUse")}
          names={fix.numberSources}
          selected={fix.chosenNumberSource}
          labelOf={(source) => t(`library.numbering.${source}`)}
          onPick={(numbering) => library.choose(folder, kind, { numbering })}
        />
      )}

      {fix.changes.length > 0 && (
        <ul
          className={`${styles.changes} ${fix.enabled ? "" : styles.disabled}`}
        >
          {changes.map((change) => (
            <li key={`${change.before}→${change.after}`}>
              <span className={styles.before}>{change.before}</span>
              <span className={styles.arrow} aria-label={t("library.becomes")}>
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
