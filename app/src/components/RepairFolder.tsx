import { useState, type FormEvent } from "react";
import type { Fix, FolderKind, NumberSource } from "../types/musicVarnisher.ts";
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

const FIX_LABELS: Record<Fix["kind"], string> = {
  artist: "Artist",
  album: "Album",
  cover: "Cover",
  titles: "Titles",
  fileNames: "File names",
  numbers: "Track numbers",
  lyrics: "Lyrics",
  volume: "Volume",
  tags: "Unwanted tags",
  genres: "Genres",
};

const SOURCE_LABELS: Record<NumberSource, string> = {
  tags: "Use tags",
  fileNames: "Use file names",
  alphabetical: "Number alphabetically",
};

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
            ? `Searches for “${query.album}” by ${query.artist}`
            : "Needs the artist and album names of the folder first"
        }
        onClick={() => repair.searchCover(folder)}
      >
        Search Cover Art Archive
      </button>
      {!query && (
        <span className={styles.note}>
          Needs the artist and album names first.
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
        <span className={styles.badge}>{report.trackCount} track(s)</span>
        <span className={`${styles.badge} ${styles[state]}`}>
          {state === "choice" && "needs a choice"}
          {state === "ready" && `${problemCount(report)} problem(s)`}
          {state === "fine" && "fine"}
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
            Ignored: this folder is not looked up or repaired.
          </p>
        </div>
      ) : (
        <div className={styles.body}>
          <label className={styles.kind}>
            This folder is
            <select
              className={styles.select}
              value={report.kind}
              disabled={repair.isBusy}
              onChange={(e) =>
                repair.decide(name, { kind: e.target.value as FolderKind })
              }
            >
              <option value="album">an album</option>
              <option value="playlist">a playlist</option>
            </select>
            {report.kind === "playlist" && (
              <span className={styles.note}>
                Its tracks keep their own artists and albums.
              </span>
            )}
          </label>

          {report.kind === "album" && (
            <CoverSearch folder={name} repair={repair} />
          )}

          {report.unreadable.length > 0 && (
            <p className={styles.warning}>
              The tags can't be read, so these stay as they are:{" "}
              {report.unreadable.join(", ")}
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
              The measured volume can&apos;t be used, as {report.volumeProblem}.
              Check the library again.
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
  const [typedName, setTypedName] = useState<string>("");
  const { kind } = fix;
  const isTag = kind === "artist" || kind === "album";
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
        <strong>{FIX_LABELS[kind]}</strong>
        <span className={styles.note}>{fix.problem}</span>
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
          label="Click one to use it:"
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
            placeholder={`Type another ${kind}`}
            aria-label={`Type another ${kind}`}
          />
          <button
            type="submit"
            className={styles.useBtn}
            disabled={!typedName.trim() || repair.isBusy}
          >
            Use
          </button>
        </form>
      )}

      {fix.numberSources.length > 0 && (
        <NameChoices
          label="Click one to use it:"
          names={fix.numberSources}
          selected={fix.chosenNumberSource}
          labelOf={(source) => SOURCE_LABELS[source]}
          onPick={(numbering) => repair.choose(folder, kind, { numbering })}
        />
      )}

      {fix.changes.length > 0 && (
        <ul
          className={`${styles.changes} ${fix.enabled ? "" : styles.disabled}`}
        >
          {fix.changes.map((change) => (
            <li key={`${change.before}→${change.after}`}>
              <span className={styles.before}>{change.before}</span>
              <span className={styles.arrow} aria-label="becomes">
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
