import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { MusicVarnisher } from "../hooks/useMusicVarnisher";
import { GlobalSettingsSection } from "../components/GlobalSettingsSection";
import { SubfoldersSection } from "../components/SubfoldersSection";
import { InfoButton } from "../components/InfoButton";
import { InfoModal } from "../components/InfoModal";
import { ProgressStatus } from "../components/ProgressStatus";
import { ActionFooter } from "../components/ActionFooter";
import styles from "./LibraryPage.module.css";

export interface LibraryPageProps {
  mv: MusicVarnisher;
}

export function LibraryPage({ mv }: LibraryPageProps) {
  const { t } = useTranslation();
  const [isInfoModalOpen, setIsInfoModalOpen] = useState<boolean>(false);

  return (
    <>
      <section className={styles.folderRow} aria-label={t("library.source")}>
        <button
          type="button"
          className={styles.selectFolderBtn}
          onClick={() => void mv.pickSourceFolder()}
          disabled={mv.isBusy}
        >
          {t("library.selectSource")}
        </button>
        <span className={styles.folderPath}>{mv.sourceFolder}</span>
        <InfoButton
          label={t("about.title")}
          onClick={() => setIsInfoModalOpen(true)}
        />
      </section>

      <GlobalSettingsSection
        global={mv.global}
        configPath={mv.configPath}
        albumCacheFile={mv.albumCacheFile}
        officialVideosFile={mv.officialVideosFile}
        highlightDestination={mv.plan?.highlightDestination ?? false}
        globalPrompt={mv.plan?.globalPrompt ?? null}
        onTogglePlugin={mv.toggleGlobalPlugin}
        onPickDestination={() => void mv.pickDestinationFolder()}
      />

      <SubfoldersSection
        folderScan={mv.folderScan}
        overrides={mv.overrides}
        plan={mv.plan}
        defaultDestination={mv.global.destinationFolder}
        onUpdateField={mv.setSubfolderOverrideField}
        onChooseCover={mv.setSubfolderCover}
        onUpdateDestination={mv.setSubfolderDestinationOverride}
        onUpdateTrack={mv.updatePlannedTrack}
        baseline={mv.baseline}
        lookupStates={{ ...mv.lookups.states, ...mv.measuring.states }}
        reviewGroup={mv.reviewGroup}
        reviewed={mv.reviewed}
        ignoredFolders={mv.ignoredFolders}
        onSetIgnored={mv.setFolderIgnored}
        onIgnoreAllBut={mv.ignoreAllFoldersBut}
        onIgnoreOnly={mv.ignoreOnlyFolder}
        onIncludeAll={mv.includeAllFolders}
        onToggleReviewed={(folderId) => void mv.toggleReviewed(folderId)}
      />

      <ProgressStatus progress={mv.executeProgress} />

      <ActionFooter
        statusMessage={mv.statusMessage}
        errorMessage={mv.errorMessage}
        isBusy={mv.isBusy}
        hasPlan={mv.plan !== null}
        lookups={mv.lookups}
        measuring={mv.measuring}
        onCalculateChanges={() => void mv.handleCalculateChanges()}
        onExecutePlan={() => void mv.handleExecutePlan()}
      />

      <InfoModal
        isOpen={isInfoModalOpen}
        onClose={() => setIsInfoModalOpen(false)}
      />
    </>
  );
}
