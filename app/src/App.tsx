import { useState } from "react";
import { useMusicVarnisher } from "./hooks/useMusicVarnisher";
import { GlobalSettingsSection } from "./components/GlobalSettingsSection";
import { SubfoldersSection } from "./components/SubfoldersSection";
import { InfoModal } from "./components/InfoModal";
import { ActionFooter } from "./components/ActionFooter";
import styles from "./App.module.css";

export function App() {
  const [isInfoModalOpen, setIsInfoModalOpen] = useState<boolean>(false);
  const mv = useMusicVarnisher();

  return (
    <div className={styles.page}>
      <main className={styles.card}>
        <header className={styles.header}>
          <h1 className={styles.title}>Music Varnisher</h1>
        </header>

        <section className={styles.folderRow} aria-label="Source music folder">
          <button
            type="button"
            className={styles.selectFolderBtn}
            onClick={() => void mv.pickSourceFolder()}
            disabled={mv.isBusy}
          >
            Select music folder
          </button>
          <button
            type="button"
            className={styles.infoBtn}
            onClick={() => setIsInfoModalOpen(true)}
            aria-label="Music Varnisher info"
            title="More info"
          >
            i
          </button>
        </section>

        <GlobalSettingsSection
          global={mv.global}
          highlightDestination={mv.plan?.highlightDestination ?? false}
          globalPrompt={mv.plan?.globalPrompt ?? null}
          onTogglePlugin={mv.toggleGlobalPlugin}
          onDestinationChange={mv.setDestinationFolder}
          onPickDestination={() => mv.pickDestinationFolder()}
        />

        <SubfoldersSection
          folderScan={mv.folderScan}
          overrides={mv.overrides}
          plan={mv.plan}
          defaultDestination={mv.global.destinationFolder}
          onUpdateField={mv.setSubfolderOverrideField}
          onUpdateDestination={mv.setSubfolderDestinationOverride}
          onUpdateTrack={mv.updatePlannedTrack}
          baseline={mv.baseline}
          reviewGroup={mv.reviewGroup}
          reviewed={mv.reviewed}
          onToggleReviewed={mv.toggleReviewed}
        />

        {mv.executeProgress && (
          <div aria-live="polite">
            <progress
              value={mv.executeProgress.current}
              max={Math.max(mv.executeProgress.total, 1)}
            />
            <span>
              {mv.executeProgress.current}/{mv.executeProgress.total} — {mv.executeProgress.message}
            </span>
          </div>
        )}

        <ActionFooter
          statusMessage={mv.statusMessage}
          errorMessage={mv.errorMessage}
          isBusy={mv.isBusy}
          hasPlan={mv.plan !== null}
          onCalculateChanges={() => void mv.handleCalculateChanges()}
          onExecutePlan={() => void mv.handleExecutePlan()}
        />
      </main>

      <InfoModal
        isOpen={isInfoModalOpen}
        onClose={() => setIsInfoModalOpen(false)}
      />
    </div>
  );
}

export default App;
