import { useState } from "react";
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
  if (count === 0) return null;
  return (
    <p>
      {count} track(s) were official videos and are listed in{" "}
      <strong>{listFile}</strong>.
    </p>
  );
}

export function RepairPage({ mv }: RepairPageProps) {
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
        Finds problems in a library you already have: folders that each contain
        the mp3s of an album or a playlist. Nothing is written until you click the
        button at the bottom.
      </p>

      <section className={styles.folders} aria-label="Folders">
        <button
          type="button"
          className={styles.btn}
          onClick={() => void repair.pickLibrary()}
          disabled={isBusy}
        >
          Select library
        </button>
        <span className={styles.path}>
          {mv.repairLibraryFolder || "Nothing selected"}
        </span>
        {!inPlace && (
          <>
            <button
              type="button"
              className={styles.btn}
              onClick={() => void repair.pickDestination()}
              disabled={isBusy}
            >
              Select where to put the copy
            </button>
            <span className={styles.path}>
              {mv.repairDestinationFolder || "Nothing selected"}
            </span>
          </>
        )}
      </section>

      <div className={styles.modes} role="radiogroup" aria-label="Where to repair">
        <label className={styles.option}>
          <input
            type="radio"
            name="repair-mode"
            checked={!inPlace}
            disabled={isBusy}
            onChange={() => mv.setRepairInPlace(false)}
          />
          Repair a copy
          <span className={styles.optionNote}>
            (needs space for the whole library, which is not changed)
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
          Repair in place
          <span className={styles.optionNote}>
            (changes your files directly, can&apos;t be undone)
          </span>
        </label>
      </div>

      <label className={styles.option}>
        <input
          type="checkbox"
          checked={mv.repairUniformNames}
          disabled={isBusy}
          onChange={(e) => void repair.setUniformNames(e.target.checked)}
        />
        Use T001- names in all folders
        <span className={styles.optionNote}>
          (01. Song.mp3 becomes T001-Song.mp3, as when importing)
        </span>
      </label>

      {check && (
        <section className={styles.results} aria-label="Problems found">
          <div className={styles.overview}>
            <p>
              <strong>{folders.length} folder(s):</strong> {count("fine")} fine
              · {count("ready")} ready · {count("choice")} need a choice
            </p>
            <label className={styles.showAll}>
              <input
                type="checkbox"
                checked={showAll}
                onChange={(e) => setShowAll(e.target.checked)}
              />
              Show folders without problems
            </label>
          </div>
          <IgnoredSummary
            count={ignoredCount}
            total={folders.length}
            effect="not looked up or repaired"
            disabled={isBusy}
            onIncludeAll={repair.includeAll}
          />
          {visible.map((folder) => (
            <RepairFolder key={folder.name} folder={folder} repair={repair} />
          ))}
          {visible.length === 0 && <p>No problems were found.</p>}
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
                {inPlaceResult.error}. The folders before it are repaired, and no
                track was lost. Check the library again to repair the rest.
              </p>
            )}
            <p>
              Repaired {inPlaceResult.repairedFolders} folder(s) and changed{" "}
              {inPlaceResult.changedFiles} file(s) in{" "}
              <strong>{inPlaceResult.path}</strong>.
            </p>
            <VideoNote
              count={inPlaceResult.officialVideos}
              listFile={mv.officialVideosFile}
            />
            {!inPlaceResult.error &&
              inPlaceResult.unrepairedFolders.length > 0 && (
                <p>
                  Still with problems:{" "}
                  {inPlaceResult.unrepairedFolders.join(", ")}
                </p>
              )}
          </div>
        )}

        {result && (
          <div className={styles.result} role="status">
            <p>
              Repaired {result.repairedFolders} folder(s) and copied{" "}
              {result.copiedFiles} file(s) to <strong>{result.path}</strong>.
              Your library was not changed.
            </p>
            <VideoNote
              count={result.officialVideos}
              listFile={mv.officialVideosFile}
            />
            {result.unrepairedFolders.length > 0 && (
              <p>
                Still with problems: {result.unrepairedFolders.join(", ")}
              </p>
            )}
            {result.skippedFiles.length > 0 && (
              <p>
                Links are not copied, so these are missing:{" "}
                {result.skippedFiles.join(", ")}
              </p>
            )}
          </div>
        )}

        <div className={styles.actions}>
          {check && !result && (
            <span className={styles.plan}>
              {inPlace
                ? `Repairs ${toRepair} folder(s) directly in your library.`
                : `Copies the whole library (${formatSize(check.totalBytes)}) to “${check.copyName}” and repairs ${toRepair} folder(s).`}
              {count("choice") > 0 &&
                " Problems that still need a choice stay as they are."}
              {ignoredCount > 0 &&
                ` ${ignoredCount} ignored folder(s) stay as they are.`}
            </span>
          )}
          <button
            type="button"
            className={styles.btn}
            onClick={() => void repair.runCheck()}
            disabled={isBusy || !mv.repairLibraryFolder}
          >
            Check library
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
            {inPlace ? "Repair in place" : "Create repaired copy"}
          </button>
        </div>
      </div>

      <Modal
        title="Change your library?"
        isOpen={isConfirming}
        onClose={() => setIsConfirming(false)}
        confirm={{
          label: `Repair ${toRepair} folder(s)`,
          onConfirm: () => {
            setIsConfirming(false);
            void repair.changeLibrary();
          },
        }}
      >
        <p>
          The ticked fixes are written directly to the files in{" "}
          <strong className={styles.path}>{check?.libraryFolder}</strong>. File
          names and tags change, and <strong>this can&apos;t be undone</strong>.
        </p>
      </Modal>
    </>
  );
}
