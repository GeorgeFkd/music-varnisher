import { useMemo } from "react";
import type { TFunction } from "i18next";
import { Trans, useTranslation } from "react-i18next";
import type {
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
import { translate } from "../i18n/message";
import { CoverChoices } from "./CoverChoices";
import { IgnoreButtons, IgnoredSummary } from "./IgnoreButtons";
import ignoreStyles from "./IgnoreButtons.module.css";
import { LookupNote } from "./LookupNote";
import { NameChoices } from "./NameChoices";
import styles from "./SubfoldersSection.module.css";

const NONE = "–";

/** What the copy will have. */
function lyricsLabel(
  t: TFunction,
  { lyrics, lyricsState }: PlannedTrack
): string {
  const isBetter =
    lyrics !== null &&
    (lyricsState === "none" ||
      (lyricsState === "plain" && lyrics.state === "timed"));
  if (isBetter && lyrics.state !== "none") {
    return lyrics.state === "timed"
      ? t("library.lyrics.timedNew")
      : t("library.lyrics.plainNew");
  }
  return lyricsState === "none" ? NONE : t(`library.lyrics.${lyricsState}`);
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
  const { t } = useTranslation();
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
    <section className={styles.section} aria-label={t("library.section")}>
      <h2 className={styles.heading}>{t("library.subfolders")}</h2>

      {!folderScan ? (
        <p className={styles.info}>{t("library.selectFirst")}</p>
      ) : (
        <>
          <p className={styles.info}>
            <Trans
              t={t}
              i18nKey="library.scanned"
              values={{
                folder: folderScan.summary.sourceFolder,
                files: t("library.scannedFiles", {
                  count: folderScan.summary.totalMp3s,
                }),
                folders: t("library.scannedFolders", {
                  count: folders.length,
                }),
              }}
              components={{ strong: <strong /> }}
            />
            {!plan && ` ${t("library.clickCalculate")}`}
          </p>

          <IgnoredSummary
            count={ignoredCount}
            text={t("library.ignoring", {
              ignored: ignoredCount,
              count: folders.length,
            })}
            onIncludeAll={onIncludeAll}
          />

          {folders.length === 0 && (
            <p className={styles.info}>{t("library.noSubfolders")}</p>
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
                isIgnored ? ignoreStyles.ignoredFolder : "",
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
                      {t("library.tracks", {
                        count: sub ? sub.tracks.length : folder.mp3Count,
                      })}
                    </span>
                    {showReviewState && (
                      <span className={`${styles.badge} ${styles.badgeReview}`}>
                        {t("library.needsReview")}
                      </span>
                    )}
                    {isReviewed && (
                      <span className={`${styles.badge} ${styles.badgeReviewed}`}>
                        {t("library.reviewed")}
                      </span>
                    )}
                    {isModified && (
                      <span className={`${styles.badge} ${styles.badgeEdited}`}>
                        {t("library.edited")}
                      </span>
                    )}
                    <IgnoreButtons
                      isIgnored={isIgnored}
                      onToggle={() => onSetIgnored(folder.id, !isIgnored)}
                      onOnlyThis={() => onIgnoreAllBut(folder.id)}
                      onAllButThis={() => onIgnoreOnly(folder.id)}
                    />
                  </summary>

                  <div className={styles.folderBody}>
                    {isIgnored && (
                      <p className={styles.info}>
                        {t("library.ignored")}
                      </p>
                    )}
                    {!isIgnored && plan && !sub && (
                      <p className={styles.info}>
                        {t("library.includeAgain")}
                      </p>
                    )}
                    {sub?.conflicts.map(({ field, names }) => (
                      <NameChoices
                        key={field}
                        label={t(`library.${field}Conflict`)}
                        names={names}
                        selected={sub[field]}
                        onPick={(name) => onUpdateField(folder.id, field, name)}
                      />
                    ))}

                    {sub?.needsLookup && !sub.album.trim() && (
                      <p className={styles.info}>
                        {t("library.noAlbumTag")}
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
                          <li key={`${folder.id}-warn-${idx}`}>{translate(t, warn)}</li>
                        ))}
                      </ul>
                    )}

                    <div className={styles.fields}>
                      <label className={styles.field}>
                        <span>
                          {t("library.artist")}{" "}
                          {artistEdited && (
                            <span className={styles.pinned}>{t("library.editedNote")}</span>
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
                          placeholder={t("library.enterArtist")}
                        />
                      </label>

                      <label className={styles.field}>
                        <span>
                          {t("library.album")}{" "}
                          {albumEdited && (
                            <span className={styles.pinned}>{t("library.editedNote")}</span>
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
                          placeholder={t("library.enterAlbum")}
                        />
                      </label>

                      <label className={styles.field}>
                        <span>{t("library.destinationOverride")}</span>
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
                            t("library.usesGlobalDestination")
                          }
                        />
                      </label>
                    </div>

                    {sub?.cover && sub.cover.state !== "same" && (
                      <div className={styles.cover}>
                        <span className={styles.coverTitle}>{t("library.cover")}</span>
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
                    <LookupNote
                      className={styles.info}
                      kind="genres"
                      state={lookupState(lookupStates, "genres", folder.id)}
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
                          {t("library.volumeMeasured", {
                            gain: formatGain(
                              sub.measuredGain.gain.gainHundredths
                            ),
                          })}
                        </p>
                      )
                    )}

                    {sub && sub.unwantedTags.length > 0 && (
                      <p className={styles.info}>
                        {t("library.unwantedTags", {
                          tags: sub.unwantedTags
                            .map(({ tag, songs }) =>
                              t("library.unwantedTag", { tag, count: songs })
                            )
                            .join(", "),
                        })}
                      </p>
                    )}

                    {inReviewGroup && (
                      <div className={styles.reviewActions}>
                        <button
                          type="button"
                          className={isReviewed ? styles.reviewBtnDone : styles.reviewBtn}
                          onClick={() => onToggleReviewed(folder.id)}
                        >
                          {isReviewed ? t("library.undoReviewed") : t("library.markReviewed")}
                        </button>
                      </div>
                    )}

                    {sub && sub.tracks.length > 0 && (
                      <div className={styles.tableWrap}>
                        <table className={styles.table}>
                          <thead>
                            <tr>
                              <th>{t("library.column.include")}</th>
                              <th>{t("library.column.number")}</th>
                              <th>{t("library.column.title")}</th>
                              {showLyrics && <th>{t("library.column.lyrics")}</th>}
                              <th>{t("library.column.source")}</th>
                              <th>{t("library.column.target")}</th>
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
                                    aria-label={t("library.includeTrack", {
                                      file: track.sourceFile,
                                    })}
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
                                    {lyricsLabel(t, track)}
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
