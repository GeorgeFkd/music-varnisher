import { useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import type { MusicVarnisher } from "../hooks/useMusicVarnisher";
import {
  folderState,
  useLibraryRepair,
  type FolderState,
} from "../hooks/useLibraryRepair";
import { ErrorMessage } from "../components/ErrorMessage";
import { IgnoredSummary } from "../components/IgnoreButtons";
import { LookupProgress } from "../components/LookupProgress";
import { Modal } from "../components/Modal";
import { ProgressStatus } from "../components/ProgressStatus";
import { RepairFolder } from "../components/RepairFolder";
import { translate } from "../i18n/message";
import styles from "./RepairPage.module.css";

export interface RepairPageProps {
  mv: MusicVarnisher;
}

function formatSize(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${value.toFixed(unit === 0 || value >= 10 ? 0 : 1)} ${units[unit]}`;
}

function VideoNote({ count, listFile }: { count: number; listFile: string }) {
  const { t } = useTranslation();
  if (count === 0) return null;
  return (
    <p>
      <Trans
        t={t}
        i18nKey="repair.videos"
        count={count}
        values={{ path: listFile }}
        components={{ strong: <strong /> }}
      />
    </p>
  );
}

export function RepairPage({ mv }: RepairPageProps) {
  const { t } = useTranslation();
  const repair = useLibraryRepair(mv);
  const [isConfirming, setIsConfirming] = useState<boolean>(false);
  const [showAll, setShowAll] = useState<boolean>(false);
  const { check, folders, result, inPlaceResult, isBusy } = repair;
  const inPlace = mv.repairInPlace;

  const count = (state: FolderState) =>
    folders.filter((f) => folderState(f.report) === state).length;
  const isIgnored = (name: string) => Boolean(repair.ignored[name]);
  const toRepair = folders.filter(
    (f) => !isIgnored(f.name) && f.report.fixes.some((fix) => fix.enabled)
  ).length;
  const ignoredCount = folders.filter((f) => isIgnored(f.name)).length;
  // Folders that had problems stay visible once they are solved
  const visible = folders.filter(
    (f) =>
      showAll || f.initialState !== "fine" || folderState(f.report) !== "fine"
  );

  return (
    <>
      <p className={styles.intro}>
        {t("repair.intro")}
      </p>

      <section className={styles.folders} aria-label={t("repair.folders")}>
        <button
          type="button"
          className={styles.btn}
          onClick={() => void repair.pickLibrary()}
          disabled={isBusy}
        >
          {t("repair.selectLibrary")}
        </button>
        <span className={styles.path}>
          {mv.repairLibraryFolder || t("common.nothingSelected")}
        </span>
        {!inPlace && (
          <>
            <button
              type="button"
              className={styles.btn}
              onClick={() => void repair.pickDestination()}
              disabled={isBusy}
            >
              {t("repair.selectCopyFolder")}
            </button>
            <span className={styles.path}>
              {mv.repairDestinationFolder || t("common.nothingSelected")}
            </span>
          </>
        )}
      </section>

      <div className={styles.modes} role="radiogroup" aria-label={t("repair.where")}>
        <label className={styles.option}>
          <input
            type="radio"
            name="repair-mode"
            checked={!inPlace}
            disabled={isBusy}
            onChange={() => mv.setRepairInPlace(false)}
          />
          {t("repair.copy")}
          <span className={styles.optionNote}>
            {t("repair.copyNote")}
          </span>
        </label>
        <label className={styles.option}>
          <input
            type="radio"
            name="repair-mode"
            checked={inPlace}
            disabled={isBusy}
            onChange={() => mv.setRepairInPlace(true)}
          />
          {t("repair.inPlace")}
          <span className={styles.optionNote}>
            {t("repair.inPlaceNote")}
          </span>
        </label>
      </div>

      <label className={styles.option}>
        <input
          type="checkbox"
          checked={check?.settings.uniformNames ?? mv.repairUniformNames}
          disabled={isBusy}
          onChange={(e) => repair.setUniformNames(e.target.checked)}
        />
        {t("repair.uniformNames")}
        <span className={styles.optionNote}>
          {t("repair.uniformNamesNote")}
        </span>
      </label>
      <label className={styles.option}>
        <input
          type="checkbox"
          checked={
            check?.settings.artistAlbumFolders ?? mv.repairArtistAlbumFolders
          }
          disabled={isBusy}
          onChange={(e) => repair.setArtistAlbumFolders(e.target.checked)}
        />
        {t("repair.artistAlbum")}
        <span className={styles.optionNote}>
          {t("repair.artistAlbumNote")}
        </span>
      </label>

      {check && (
        <section className={styles.results} aria-label={t("repair.problemsFound")}>
          <div className={styles.overview}>
            <p>
              <Trans
                t={t}
                i18nKey="repair.overview"
                count={folders.length}
                values={{
                  fine: count("fine"),
                  ready: count("ready"),
                  choice: count("choice"),
                }}
                components={{ strong: <strong /> }}
              />
            </p>
            <label className={styles.showAll}>
              <input
                type="checkbox"
                checked={showAll}
                onChange={(e) => setShowAll(e.target.checked)}
              />
              {t("repair.showAll")}
            </label>
          </div>
          <IgnoredSummary
            count={ignoredCount}
            text={t("repair.ignoring", {
              ignored: ignoredCount,
              count: folders.length,
            })}
            disabled={isBusy}
            onIncludeAll={repair.includeAll}
          />
          {visible.map((folder) => (
            <RepairFolder key={folder.name} folder={folder} repair={repair} />
          ))}
          {visible.length === 0 && <p>{t("repair.noProblems")}</p>}
        </section>
      )}

      <div className={styles.footer}>
        <ProgressStatus progress={repair.progress} />
        <LookupProgress lookups={repair.lookups} />
        <LookupProgress lookups={repair.measuring} />
        <ErrorMessage message={repair.errorMessage} />

        {inPlaceResult && (
          <div
            className={`${styles.result} ${inPlaceResult.error ? styles.stopped : ""}`}
            role="status"
          >
            {inPlaceResult.error && (
              <p>
                {t("repair.stopped", {
                  reason: translate(t, inPlaceResult.error),
                })}
              </p>
            )}
            <p>
              <Trans
                t={t}
                i18nKey="repair.repairedInPlace"
                values={{
                  folders: t("repair.repairedFolders", {
                    count: inPlaceResult.repairedFolders,
                  }),
                  files: t("repair.repairedFiles", {
                    count: inPlaceResult.changedFiles,
                  }),
                  path: inPlaceResult.path,
                }}
                components={{ strong: <strong /> }}
              />
            </p>
            <VideoNote
              count={inPlaceResult.officialVideos}
              listFile={mv.officialVideosFile}
            />
            {!inPlaceResult.error &&
              inPlaceResult.unrepairedFolders.length > 0 && (
                <p>
                  {t("repair.stillProblems", {
                    folders: inPlaceResult.unrepairedFolders.join(", "),
                  })}
                </p>
              )}
          </div>
        )}

        {result && (
          <div className={styles.result} role="status">
            <p>
              <Trans
                t={t}
                i18nKey="repair.repairedCopy"
                values={{
                  folders: t("repair.repairedFolders", {
                    count: result.repairedFolders,
                  }),
                  files: t("repair.repairedFiles", {
                    count: result.copiedFiles,
                  }),
                  path: result.path,
                }}
                components={{ strong: <strong /> }}
              />
            </p>
            <VideoNote
              count={result.officialVideos}
              listFile={mv.officialVideosFile}
            />
            {result.unrepairedFolders.length > 0 && (
              <p>
                {t("repair.stillProblems", {
                  folders: result.unrepairedFolders.join(", "),
                })}
              </p>
            )}
            {result.skippedFiles.length > 0 && (
              <p>
                {t("repair.linksMissing", {
                  files: result.skippedFiles.join(", "),
                })}
              </p>
            )}
          </div>
        )}

        <div className={styles.actions}>
          {check && !result && (
            <span className={styles.plan}>
              {inPlace
                ? t("repair.planInPlace", { count: toRepair })
                : t("repair.planCopy", {
                    size: formatSize(check.totalBytes),
                    name: check.copyName,
                    count: toRepair,
                  })}
              {count("choice") > 0 &&
                ` ${t("repair.choicesStay")}`}
              {ignoredCount > 0 &&
                ` ${t("repair.ignoredStay", { count: ignoredCount })}`}
            </span>
          )}
          <button
            type="button"
            className={styles.btn}
            onClick={() => void repair.runCheck()}
            disabled={isBusy || !mv.repairLibraryFolder}
          >
            {t("repair.check")}
          </button>
          <button
            type="button"
            className={styles.primaryBtn}
            onClick={() =>
              inPlace ? setIsConfirming(true) : void repair.createCopy()
            }
            disabled={
              isBusy ||
              repair.isUpdating ||
              toRepair === 0 ||
              (!inPlace && !mv.repairDestinationFolder)
            }
          >
            {inPlace ? t("repair.inPlace") : t("repair.createCopy")}
          </button>
        </div>
      </div>

      <Modal
        title={t("repair.confirmTitle")}
        isOpen={isConfirming}
        onClose={() => setIsConfirming(false)}
        confirm={{
          label: t("repair.confirm", { count: toRepair }),
          onConfirm: () => {
            setIsConfirming(false);
            void repair.changeLibrary();
          },
        }}
      >
        <p>
          <Trans
            t={t}
            i18nKey="repair.confirmText"
            values={{ path: check?.libraryFolder ?? "" }}
            components={{ strong: <strong className={styles.path} /> }}
          />
        </p>
      </Modal>
    </>
  );
}
