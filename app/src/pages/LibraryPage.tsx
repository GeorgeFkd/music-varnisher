import { useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import type { MusicVarnisher } from "../hooks/useMusicVarnisher";
import {
  folderState,
  hasChanges,
  type FolderState,
  type Library,
  type WriteResult,
} from "../hooks/useLibrary";
import { ErrorMessage } from "../components/ErrorMessage";
import { FolderCard } from "../components/FolderCard";
import { GlobalSettingsSection } from "../components/GlobalSettingsSection";
import { IgnoredSummary } from "../components/IgnoreButtons";
import { InfoButton } from "../components/InfoButton";
import { InfoModal } from "../components/InfoModal";
import { LookupProgress } from "../components/LookupProgress";
import { Modal } from "../components/Modal";
import { ProgressStatus } from "../components/ProgressStatus";
import { translate } from "../i18n/message";
import styles from "./LibraryPage.module.css";

export interface LibraryPageProps {
  mv: MusicVarnisher;
  library: Library;
  /** The Repair page is saving songs */
  isLocked: boolean;
}

const STRONG = { strong: <strong /> };

function ResultNote({
  result,
  videosFile,
}: {
  result: WriteResult;
  videosFile: string;
}) {
  const { t } = useTranslation();
  const { inPlace, error, unrepairedFolders, skippedFiles } = result;
  const reason = error && translate(t, error);
  return (
    <div
      className={`${styles.result} ${error ? styles.stopped : ""}`}
      role="status"
    >
      {error && (
        <p>
          {inPlace
            ? t("library.stoppedInPlace", { reason })
            : t("library.stoppedCopy", { reason })}
        </p>
      )}
      <p>
        <Trans
          t={t}
          i18nKey={inPlace ? "library.repairedInPlace" : "library.copied"}
          values={{
            folders: t("library.folderCount", { count: result.folders }),
            files: t("library.fileCount", { count: result.files }),
            path: result.path,
          }}
          components={STRONG}
        />
      </p>
      {result.officialVideos > 0 && (
        <p>
          <Trans
            t={t}
            i18nKey="library.videos"
            count={result.officialVideos}
            values={{ path: videosFile }}
            components={STRONG}
          />
        </p>
      )}
      {!error && unrepairedFolders.length > 0 && (
        <p>
          {t("library.stillProblems", { folders: unrepairedFolders.join(", ") })}
        </p>
      )}
      {result.listProblem && (
        <p>
          {t("library.listProblem", { reason: translate(t, result.listProblem) })}
        </p>
      )}
      {skippedFiles.length > 0 && (
        <p>{t("library.linksMissing", { files: skippedFiles.join(", ") })}</p>
      )}
    </div>
  );
}

export function LibraryPage({ mv, library, isLocked }: LibraryPageProps) {
  const { t } = useTranslation();
  const [isInfoOpen, setIsInfoOpen] = useState<boolean>(false);
  const [isConfirming, setIsConfirming] = useState<boolean>(false);
  const [showAll, setShowAll] = useState<boolean>(false);
  const { check, folders, foldersToWrite, result, isBusy } = library;
  const { inPlace } = mv;
  const { destinationFolder } = mv.global;

  const included = folders.filter((f) => !library.ignored[f.name]);
  const ignoredCount = folders.length - included.length;
  const countOf = (state: FolderState) =>
    included.filter((f) => folderState(f.report) === state).length;
  const writeCount = inPlace
    ? foldersToWrite.filter(hasChanges).length
    : foldersToWrite.length;
  // All folders are copied, so all are shown. Folders that had problems stay visible once they
  // are solved.
  const visible = folders.filter(
    (f) =>
      !inPlace ||
      showAll ||
      f.initialState !== "fine" ||
      folderState(f.report) !== "fine" ||
      hasChanges(f)
  );
  // What they find would be missing, and a folder can't be copied twice
  const isLookingUp =
    library.lookups.progress !== null || library.measuring.progress !== null;
  const hasDestination =
    inPlace ||
    destinationFolder.trim() !== "" ||
    foldersToWrite.every((f) => f.decisions.destination);

  return (
    <>
      <section className={styles.folders} aria-label={t("library.folders")}>
        <button
          type="button"
          className={styles.btn}
          onClick={() => void library.pickSource()}
          disabled={isBusy}
        >
          {t("library.selectSource")}
        </button>
        <span className={styles.path}>
          {mv.sourceFolder || t("common.nothingSelected")}
        </span>
        <InfoButton
          label={t("about.title")}
          onClick={() => setIsInfoOpen(true)}
        />
      </section>

      <div
        className={styles.modes}
        role="radiogroup"
        aria-label={t("library.output.title")}
      >
        <label className={styles.option}>
          <input
            type="radio"
            name="output"
            checked={!inPlace}
            disabled={isBusy}
            onChange={() => library.setInPlace(false)}
          />
          {t("library.output.copy")}
          <span className={styles.optionNote}>{t("library.output.copyNote")}</span>
        </label>
        {!inPlace && (
          <div className={styles.destination}>
            <button
              type="button"
              className={styles.btn}
              onClick={() => void library.pickDestination()}
              disabled={isBusy}
            >
              {t("library.selectDestination")}
            </button>
            <span className={styles.path}>
              {destinationFolder || t("common.nothingSelected")}
            </span>
          </div>
        )}
        <label className={styles.option}>
          <input
            type="radio"
            name="output"
            checked={inPlace}
            disabled={isBusy}
            onChange={() => library.setInPlace(true)}
          />
          {t("library.output.inPlace")}
          <span className={styles.optionNote}>
            {t("library.output.inPlaceNote")}
          </span>
        </label>
      </div>

      <GlobalSettingsSection
        global={mv.global}
        configPath={mv.configPath}
        albumCacheFile={mv.albumCacheFile}
        officialVideosFile={mv.officialVideosFile}
        disabled={isBusy}
        onTogglePlugin={library.toggleAction}
      />

      {check && (
        <section className={styles.results} aria-label={t("library.found")}>
          <div className={styles.overview}>
            <p>
              <Trans
                t={t}
                i18nKey="library.overview"
                count={included.length}
                values={{
                  fine: countOf("fine"),
                  ready: countOf("ready"),
                  choice: countOf("choice"),
                }}
                components={STRONG}
              />
            </p>
            {inPlace && (
              <label className={styles.showAll}>
                <input
                  type="checkbox"
                  checked={showAll}
                  onChange={(e) => setShowAll(e.target.checked)}
                />
                {t("library.showAll")}
              </label>
            )}
          </div>
          <IgnoredSummary
            count={ignoredCount}
            text={t("library.ignoring", {
              ignored: ignoredCount,
              count: folders.length,
            })}
            disabled={isBusy}
            onIncludeAll={library.includeAll}
          />
          {visible.map((folder) => (
            <FolderCard
              key={folder.name}
              folder={folder}
              library={library}
              inPlace={inPlace}
              destination={destinationFolder}
            />
          ))}
          {visible.length === 0 && (
            <p>
              {folders.length === 0
                ? t("library.noFolders")
                : t("library.noProblems")}
            </p>
          )}
        </section>
      )}

      <div className={styles.footer}>
        <ProgressStatus progress={library.progress} />
        <LookupProgress lookups={library.lookups} />
        <LookupProgress lookups={library.measuring} />
        <ErrorMessage message={mv.errorMessage} />
        <ErrorMessage message={library.errorMessage} />
        {result && (
          <ResultNote result={result} videosFile={mv.officialVideosFile} />
        )}

        <div className={styles.actions}>
          {check && !result && (
            <span className={styles.plan}>
              {isLookingUp
                ? t("library.waitForLookup")
                : inPlace
                  ? t("library.planInPlace", { count: writeCount })
                  : t("library.planCopy", { count: writeCount })}
              {countOf("choice") > 0 && ` ${t("library.choicesStay")}`}
            </span>
          )}
          <button
            type="button"
            className={styles.btn}
            onClick={() => void library.runCheck()}
            disabled={isBusy || !mv.sourceFolder}
          >
            {t("library.check")}
          </button>
          <button
            type="button"
            className={styles.primaryBtn}
            onClick={() =>
              inPlace ? setIsConfirming(true) : void library.write()
            }
            disabled={
              isBusy ||
              isLocked ||
              library.isUpdating ||
              isLookingUp ||
              writeCount === 0 ||
              !hasDestination
            }
          >
            {inPlace
              ? t("library.repairInPlace")
              : writeCount === 0
                ? t("library.copyFolders")
                : t("library.copy", { count: writeCount })}
          </button>
        </div>
      </div>

      <Modal
        title={t("library.confirmTitle")}
        isOpen={isConfirming}
        onClose={() => setIsConfirming(false)}
        confirm={{
          label: t("library.confirm", { count: writeCount }),
          onConfirm: () => {
            setIsConfirming(false);
            void library.write();
          },
        }}
      >
        <p>
          <Trans
            t={t}
            i18nKey="library.confirmText"
            values={{ path: check?.libraryFolder ?? "" }}
            components={{ strong: <strong className={styles.path} /> }}
          />
        </p>
      </Modal>

      <InfoModal isOpen={isInfoOpen} onClose={() => setIsInfoOpen(false)} />
    </>
  );
}
