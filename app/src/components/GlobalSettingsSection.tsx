import { open } from "@tauri-apps/plugin-dialog";
import type { GlobalSettings } from "../types/musicVarnisher.ts";
import styles from "./GlobalSettingsSection.module.css";

export interface GlobalSettingsSectionProps {
  global: GlobalSettings;
  highlightDestination?: boolean;
  globalPrompt?: string | null;
  onTogglePlugin: (pluginName: string) => void;
  onDestinationChange: (value: string) => void;
  onPickDestination: () => void;
}

export function GlobalSettingsSection({
  global,
  highlightDestination = false,
  globalPrompt = null,
  onTogglePlugin,
  onDestinationChange,
  onPickDestination
}: GlobalSettingsSectionProps) {
  function isPluginEnabled(name: string, fallback = false): boolean {
    return global.plugins.find((p) => p.name === name)?.enabled ?? fallback;
  }

  async function handleSelectDestinationFolder() {
    const selectedPath = await open({
      directory: true,
      title: "Select Destination Folder",
    });
    if (typeof selectedPath === "string" && selectedPath.length > 0) {
      onDestinationChange(selectedPath);
    }
  }

  return (
    <section className={styles.section} aria-labelledby="global-settings-heading">
      <h2 id="global-settings-heading" className={styles.sectionHeading}>
        Global Settings
      </h2>

      {globalPrompt && (
        <div role="status">
          <p>{globalPrompt}</p>
        </div>
      )}

      <div className={styles.settingsGroup}>
        <div className={styles.subGroup}>
          <h3 className={styles.subHeading}>Actions Enabled</h3>

          <div className={styles.actionList}>
            <label className={styles.checkboxLabel}>
              <input
                type="checkbox"
                checked={isPluginEnabled("album_tagging", true)}
                onChange={() => onTogglePlugin("album_tagging")}
              />
              <span>Album Tagging</span>
            </label>

            <label className={styles.checkboxLabel}>
              <input
                type="checkbox"
                checked={isPluginEnabled("track_sorting", true)}
                onChange={() => onTogglePlugin("track_sorting")}
              />
              <span>Track Sorting</span>
            </label>

            <label className={styles.checkboxLabel}>
              <input
                type="checkbox"
                checked={isPluginEnabled("volume_normalisation", false)}
                onChange={() => onTogglePlugin("volume_normalisation")}
              />
              <span>Volume Normalisation</span>
            </label>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("cover_art", true)}
                  onChange={() => onTogglePlugin("cover_art")}
                />
                <span>Cover art handling</span>
              </label>
              <span className={styles.helperNote}>
                (cover.jpg and all tracks having the same img)
              </span>
            </div>
          </div>
        </div>

        <div className={styles.otherSettingsBlock}>
          <h3 className={styles.otherSettingsHeading}>Other settings</h3>

          <div
            className={styles.fieldRow}
            data-highlight-destination={highlightDestination ? "true" : "false"}
          >
            <button
              type="button"
              className={styles.selectFolderBtn}
              onClick={() => void handleSelectDestinationFolder()}
            >
              Select destination folder
            </button>
            <span>{global.destinationFolder}</span>
          </div>
        </div>
      </div>
    </section>
  );
}
