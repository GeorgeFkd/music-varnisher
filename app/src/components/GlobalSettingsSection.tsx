import { useState } from "react";
import type { GlobalSettings } from "../types/musicVarnisher.ts";
import { CopyablePath } from "./CopyablePath";
import { InfoButton } from "./InfoButton";
import { Modal } from "./Modal";
import styles from "./GlobalSettingsSection.module.css";

export interface GlobalSettingsSectionProps {
  global: GlobalSettings;
  configPath: string | null;
  albumCacheFile: string;
  officialVideosFile: string;
  highlightDestination?: boolean;
  globalPrompt?: string | null;
  onTogglePlugin: (pluginName: string) => void;
  onPickDestination: () => void;
}

export function GlobalSettingsSection({
  global,
  configPath,
  albumCacheFile,
  officialVideosFile,
  highlightDestination = false,
  globalPrompt = null,
  onTogglePlugin,
  onPickDestination,
}: GlobalSettingsSectionProps) {
  const [isConfigInfoOpen, setIsConfigInfoOpen] = useState<boolean>(false);

  function isPluginEnabled(name: string, fallback = false): boolean {
    return global.plugins.find((p) => p.name === name)?.enabled ?? fallback;
  }

  return (
    <section className={styles.section} aria-labelledby="global-settings-heading">
      <div className={styles.headingRow}>
        <h2 id="global-settings-heading" className={styles.sectionHeading}>
          Global Settings
        </h2>
        <InfoButton
          label="Where settings are saved"
          onClick={() => setIsConfigInfoOpen(true)}
        />
      </div>

      <Modal
        title="Saved settings"
        isOpen={isConfigInfoOpen}
        onClose={() => setIsConfigInfoOpen(false)}
      >
        <p>
          The global settings, the noise words and the folders you selected are
          remembered in this file:
        </p>
        <CopyablePath path={configPath} name="settings file" />
        <p className={styles.modalNote}>
          Albums that were looked up online are remembered here. The location can
          be changed in the file above (<em>albumCacheFile</em>), and the cache can
          be deleted at any time:
        </p>
        <CopyablePath path={albumCacheFile} name="album cache" />
        <p className={styles.modalNote}>
          Tracks that were official videos before their names were cleaned are
          listed here, in case you want to replace them with the audio version (
          <em>officialVideosFile</em>):
        </p>
        <CopyablePath
          path={officialVideosFile}
          name="list of official videos"
        />
      </Modal>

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

            <div className={`${styles.actionWithNote} ${styles.nestedAction}`}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("album_lookup", false)}
                  disabled={!isPluginEnabled("album_tagging", true)}
                  onChange={() => onTogglePlugin("album_lookup")}
                />
                <span>Look up missing albums online</span>
              </label>
              <span className={styles.helperNote}>
                (sends track titles and artists to MusicBrainz, in the
                background, a few seconds per album)
              </span>
            </div>

            <label className={styles.checkboxLabel}>
              <input
                type="checkbox"
                checked={isPluginEnabled("track_sorting", true)}
                onChange={() => onTogglePlugin("track_sorting")}
              />
              <span>Track Sorting</span>
            </label>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("volume_normalisation", false)}
                  onChange={() => onTogglePlugin("volume_normalisation")}
                />
                <span>Even out volume (ReplayGain)</span>
              </label>
              <span className={styles.helperNote}>
                (adds album volume tags that players like foobar2000, mpv, VLC
                and Strawberry use; the audio is not changed)
              </span>
            </div>

            <div className={`${styles.actionWithNote} ${styles.nestedAction}`}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("track_volume", true)}
                  disabled={!isPluginEnabled("volume_normalisation", false)}
                  onChange={() => onTogglePlugin("track_volume")}
                />
                <span>Also add track volume tags</span>
              </label>
              <span className={styles.helperNote}>
                (for the player&apos;s track mode, which makes every song
                equally loud; album mode keeps quiet songs quiet)
              </span>
            </div>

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
                (all tracks of an album get the same cover)
              </span>
            </div>

            <div className={`${styles.actionWithNote} ${styles.nestedAction}`}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("cover_lookup", false)}
                  disabled={!isPluginEnabled("cover_art", true)}
                  onChange={() => onTogglePlugin("cover_lookup")}
                />
                <span>Download missing covers</span>
              </label>
              <span className={styles.helperNote}>
                (sends artist and album names to MusicBrainz, in the background)
              </span>
            </div>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("lyrics_lookup", false)}
                  onChange={() => onTogglePlugin("lyrics_lookup")}
                />
                <span>Download missing lyrics</span>
              </label>
              <span className={styles.helperNote}>
                (sends artist, title, album and length of songs to LRCLIB, in
                the background)
              </span>
            </div>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("genre_lookup", false)}
                  onChange={() => onTogglePlugin("genre_lookup")}
                />
                <span>Download genres of albums</span>
              </label>
              <span className={styles.helperNote}>
                (sends artist and album names to MusicBrainz, in the
                background; replaces the genres of the songs; not for
                playlists)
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
              onClick={onPickDestination}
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
