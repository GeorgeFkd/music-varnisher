import { useMemo, type MouseEvent } from "react";
import type {
  LyricsState,
  CoverChoice,
  CoverOption,
  FolderOverride,
  FolderScan,
  Plan,
  PlannedTrack,
} from "../types/musicVarnisher.ts";
import {
  formatGain,
  lookupState,
  type LookupStates,
} from "../hooks/useAlbumLookups";
import { CoverChoices } from "./CoverChoices";
import { LookupNote } from "./LookupNote";
import { NameChoices } from "./NameChoices";
import styles from "./SubfoldersSection.module.css";

const LYRICS_LABELS: Record<LyricsState, string> = {
  none: "–",
  plain: "plain",
  timed: "timed",
};

/** What the copy will have. */
function lyricsLabel({ lyrics, lyricsState }: PlannedTrack): string {
  const isBetter =
    lyrics !== null &&
    (lyricsState === "none" ||
      (lyricsState === "plain" && lyrics.state === "timed"));
  return isBetter
    ? `${LYRICS_LABELS[lyrics.state]} (new)`
    : LYRICS_LABELS[lyricsState];
}

export interface SubfoldersSectionProps {
  folderScan: FolderScan | null;
  overrides: Record<string, FolderOverride>;
  plan: Plan | null;
  baseline: Plan | null;
  lookupStates: LookupStates;
  defaultDestination: string;
  onUpdateField: (
    folderId: string,
    field: "album" | "artist",
    value: string
  ) => void;
  onChooseCover: (
    folderId: string,
    choice: CoverChoice,
    option: CoverOption | null
  ) => void;
  onUpdateDestination: (
    folderId: string,
    destinationFolder: string | null
  ) => void;
  onUpdateTrack: (
    folderId: string,
    trackId: string,
    patch: Partial<Pick<PlannedTrack, "trackNumber" | "title" | "included">>
  ) => void;
  reviewGroup: Record<string, boolean>;
  reviewed: Record<string, boolean>;
  onToggleReviewed: (folderId: string) => void;
  ignoredFolders: Record<string, boolean>;
  onSetIgnored: (folderId: string, isIgnored: boolean) => void;
  onIgnoreAllBut: (folderId: string) => void;
  onIgnoreOnly: (folderId: string) => void;
  onIncludeAll: () => void;
}

/** A button inside a folder's summary, which doesn't open or close the folder. */
function summaryAction(action: () => void) {
  return (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    action();
  };
}

export function SubfoldersSection({
  folderScan,
  overrides,
  plan,
  baseline,
  lookupStates,
  defaultDestination,
  onUpdateField,
  onChooseCover,
  onUpdateDestination,
  onUpdateTrack,
  reviewGroup,
  reviewed,
  onToggleReviewed,
  ignoredFolders,
  onSetIgnored,
  onIgnoreAllBut,
  onIgnoreOnly,
  onIncludeAll,
}: SubfoldersSectionProps) {
  // Folders that needed review when the plan was calculated stay last,
  // even after they are fixed or marked as reviewed.
  const folders = useMemo(() => {
    const list = folderScan?.result.folders ?? [];
    return [...list].sort(
      (a, b) => Number(!!reviewGroup[a.id]) - Number(!!reviewGroup[b.id])
    );
  }, [folderScan, reviewGroup]);
  const ignoredCount = folders.filter((f) => ignoredFolders[f.id]).length;

  return (
    <section className={styles.section} aria-label="Subfolders and plan review">
      <h2 className={styles.heading}>Subfolders</h2>

      {!folderScan ? (
        <p className={styles.info}>Select a music folder to view its subfolders.</p>
      ) : (
        <>
          <p className={styles.info}>
            Scanned <strong>{folderScan.summary.sourceFolder}</strong> —{" "}
            {folderScan.summary.totalMp3s} MP3(s) across {folders.length}{" "}
            subfolder(s).
            {!plan && " Click Calculate Changes to generate an editable plan."}
          </p>

          {ignoredCount > 0 && (
            <p className={styles.ignoredInfo}>
              Ignoring {ignoredCount} of {folders.length} folder(s): they are
              not calculated, looked up or copied.{" "}
              <button
                type="button"
                className={styles.ignoreBtn}
                onClick={onIncludeAll}
              >
                Include all
              </button>
            </p>
          )}

          {folders.length === 0 && (
            <p className={styles.info}>No MP3 subfolders were found in this folder.</p>
          )}

          <div className={styles.list}>
            {folders.map((folder) => {
              const sub = plan?.subfolders[folder.id];
              const base = baseline?.subfolders[folder.id];
              const ovr = overrides[folder.id];

              const artist = sub?.artist ?? ovr?.artist ?? "";
              const album = sub?.album ?? ovr?.album ?? "";
              const customDest = ovr?.destinationFolder ?? "";
              const needsReview = sub?.needsReview ?? false;

              const showLyrics =
                sub?.tracks.some(
                  (t) => t.lyrics !== null || t.lyricsState !== "none"
                ) ?? false;

              const isIgnored = Boolean(ignoredFolders[folder.id]);
              const inReviewGroup = Boolean(reviewGroup[folder.id]);
              const isReviewed = Boolean(reviewed[folder.id]);

              // A field counts as edited only while it differs from the calculated value
              const artistEdited = !!sub && !!base && sub.artist !== base.artist;
              const albumEdited = !!sub && !!base && sub.album !== base.album;
              const destEdited = customDest.trim() !== "";
              const tracksEdited =
                sub?.tracks.some((t) => {
                  const b = base?.tracks.find((x) => x.id === t.id);
                  return (
                    !!b &&
                    (t.title !== b.title ||
                      t.trackNumber !== b.trackNumber ||
                      t.included !== b.included)
                  );
                }) ?? false;
              const isModified =
                artistEdited || albumEdited || destEdited || tracksEdited;

              const showReviewState = needsReview && !isReviewed;
              const folderClass = [
                styles.folder,
                showReviewState ? styles.folderReview : "",
                isReviewed ? styles.folderReviewed : "",
                isModified ? styles.folderModified : "",
                isIgnored ? styles.folderIgnored : "",
              ]
                .filter(Boolean)
                .join(" ");

              return (
                <details
                  key={folder.id}
                  className={folderClass}
                  open={(inReviewGroup && !isReviewed) || undefined}
                >
                  <summary className={styles.folderSummary}>
                    <span className={styles.folderName} title={folder.name}>
                      {folder.name}
                    </span>
                    <span className={styles.badge}>
                      {sub ? sub.tracks.length : folder.mp3Count} track(s)
                    </span>
                    {showReviewState && (
                      <span className={`${styles.badge} ${styles.badgeReview}`}>
                        needs review
                      </span>
                    )}
                    {isReviewed && (
                      <span className={`${styles.badge} ${styles.badgeReviewed}`}>
                        reviewed
                      </span>
                    )}
                    {isModified && (
                      <span className={`${styles.badge} ${styles.badgeEdited}`}>
                        edited
                      </span>
                    )}
                    {isIgnored && (
                      <span className={styles.badge}>ignored</span>
                    )}
                    <span className={styles.ignoreActions}>
                      <button
                        type="button"
                        className={styles.ignoreBtn}
                        onClick={summaryAction(() =>
                          onSetIgnored(folder.id, !isIgnored)
                        )}
                      >
                        {isIgnored ? "Include" : "Ignore"}
                      </button>
                      <button
                        type="button"
                        className={styles.ignoreBtn}
                        title="Include only this folder and ignore the others"
                        onClick={summaryAction(() => onIgnoreAllBut(folder.id))}
                      >
                        Only this
                      </button>
                      <button
                        type="button"
                        className={styles.ignoreBtn}
                        title="Ignore only this folder and include the others"
                        onClick={summaryAction(() => onIgnoreOnly(folder.id))}
                      >
                        All but this
                      </button>
                    </span>
                  </summary>

                  <div className={styles.folderBody}>
                    {isIgnored && (
                      <p className={styles.info}>
                        Ignored: this folder is not calculated, looked up or
                        copied.
                      </p>
                    )}
                    {!isIgnored && plan && !sub && (
                      <p className={styles.info}>
                        Click Calculate Changes again to include this folder.
                      </p>
                    )}
                    {sub?.conflicts.map(({ field, names }) => (
                      <NameChoices
                        key={field}
                        label={`Conflicting ${field} names, click one to use it:`}
                        names={names}
                        selected={sub[field]}
                        onPick={(name) => onUpdateField(folder.id, field, name)}
                      />
                    ))}

                    {sub?.needsLookup && !sub.album.trim() && (
                      <p className={styles.info}>
                        No album tag found in any file.
                      </p>
                    )}
                    <LookupNote
                      className={styles.info}
                      kind="album"
                      state={lookupState(lookupStates, "album", folder.id)}
                    />

                    {sub?.needsReview && sub.warnings.length > 0 && (
                      <ul className={styles.warnings} role="alert">
                        {sub.warnings.map((warn, idx) => (
                          <li key={`${folder.id}-warn-${idx}`}>{warn}</li>
                        ))}
                      </ul>
                    )}

                    <div className={styles.fields}>
                      <label className={styles.field}>
                        <span>
                          Artist{" "}
                          {artistEdited && (
                            <span className={styles.pinned}>(edited)</span>
                          )}
                        </span>
                        <input
                          className={`${styles.input} ${artistEdited ? styles.inputModified : ""
                            }`}
                          type="text"
                          value={artist}
                          onChange={(e) =>
                            onUpdateField(folder.id, "artist", e.target.value)
                          }
                          placeholder="Enter artist name"
                        />
                      </label>

                      <label className={styles.field}>
                        <span>
                          Album{" "}
                          {albumEdited && (
                            <span className={styles.pinned}>(edited)</span>
                          )}
                        </span>
                        <input
                          className={`${styles.input} ${albumEdited ? styles.inputModified : ""
                            }`}
                          type="text"
                          value={album}
                          onChange={(e) =>
                            onUpdateField(folder.id, "album", e.target.value)
                          }
                          placeholder="Enter album name"
                        />
                      </label>

                      <label className={styles.field}>
                        <span>Destination override</span>
                        <input
                          className={`${styles.input} ${destEdited ? styles.inputModified : ""
                            }`}
                          type="text"
                          value={customDest}
                          onChange={(e) =>
                            onUpdateDestination(
                              folder.id,
                              e.target.value.trim().length > 0
                                ? e.target.value
                                : null
                            )
                          }
                          placeholder={
                            sub?.effectiveDestination ||
                            defaultDestination ||
                            "Uses global destination"
                          }
                        />
                      </label>
                    </div>

                    {sub?.cover && sub.cover.state !== "same" && (
                      <div className={styles.cover}>
                        <span className={styles.coverTitle}>Cover</span>
                        <LookupNote
                          className={styles.info}
                          kind="cover"
                          state={lookupState(lookupStates, "cover", folder.id)}
                        />
                        <CoverChoices
                          parentFolder={plan?.sourceFolder ?? ""}
                          folder={folder.name}
                          report={sub.cover}
                          onChoose={(choice, option) =>
                            onChooseCover(folder.id, choice, option)
                          }
                        />
                      </div>
                    )}

                    <LookupNote
                      className={styles.info}
                      kind="lyrics"
                      state={lookupState(lookupStates, "lyrics", folder.id)}
                    />
                    {lookupState(lookupStates, "volume", folder.id) ? (
                      <LookupNote
                        className={styles.info}
                        kind="volume"
                        state={lookupState(lookupStates, "volume", folder.id)}
                      />
                    ) : (
                      sub?.measuredGain && (
                        <p className={styles.info}>
                          Volume of the album measured:{" "}
                          {formatGain(sub.measuredGain.gain.gainHundredths)}.
                        </p>
                      )
                    )}

                    {inReviewGroup && (
                      <div className={styles.reviewActions}>
                        <button
                          type="button"
                          className={isReviewed ? styles.reviewBtnDone : styles.reviewBtn}
                          onClick={() => onToggleReviewed(folder.id)}
                        >
                          {isReviewed ? "Reviewed ✓ (click to undo)" : "Mark as reviewed"}
                        </button>
                      </div>
                    )}

                    {sub && sub.tracks.length > 0 && (
                      <div className={styles.tableWrap}>
                        <table className={styles.table}>
                          <thead>
                            <tr>
                              <th>Include</th>
                              <th>#</th>
                              <th>Title</th>
                              {showLyrics && <th>Lyrics</th>}
                              <th>Source file</th>
                              <th>Target file</th>
                            </tr>
                          </thead>
                          <tbody>
                            {sub.tracks.map((track) => (
                              <tr key={track.id}>
                                <td>
                                  <input
                                    type="checkbox"
                                    checked={track.included}
                                    onChange={(e) =>
                                      onUpdateTrack(folder.id, track.id, {
                                        included: e.target.checked,
                                      })
                                    }
                                    aria-label={`Include ${track.sourceFile}`}
                                  />
                                </td>
                                <td>
                                  <input
                                    className={`${styles.input} ${styles.numberInput}`}
                                    type="number"
                                    min={1}
                                    value={track.trackNumber}
                                    onChange={(e) => {
                                      const parsed = Number.parseInt(e.target.value, 10);
                                      if (!Number.isNaN(parsed) && parsed > 0) {
                                        onUpdateTrack(folder.id, track.id, {
                                          trackNumber: parsed,
                                        });
                                      }
                                    }}
                                  />
                                </td>
                                <td>
                                  <input
                                    className={styles.input}
                                    type="text"
                                    value={track.title}
                                    onChange={(e) =>
                                      onUpdateTrack(folder.id, track.id, {
                                        title: e.target.value,
                                      })
                                    }
                                  />
                                </td>
                                {showLyrics && (
                                  <td className={styles.lyrics}>
                                    {lyricsLabel(track)}
                                  </td>
                                )}
                                <td className={styles.sourceFile}>{track.sourceFile}</td>
                                <td className={styles.sourceFile}>{track.targetRelativePath.split("/").pop()}</td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    )}
                  </div>
                </details>
              );
            })}
          </div>
        </>
      )}
    </section>
  );
}
