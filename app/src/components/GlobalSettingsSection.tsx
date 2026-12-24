import { useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { translate, type Text } from "../i18n/message.ts";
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
  globalPrompt?: Text | null;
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
  const { t } = useTranslation();
  const [isConfigInfoOpen, setIsConfigInfoOpen] = useState<boolean>(false);

  function isPluginEnabled(name: string, fallback = false): boolean {
    return global.plugins.find((p) => p.name === name)?.enabled ?? fallback;
  }

  return (
    <section className={styles.section} aria-labelledby="global-settings-heading">
      <div className={styles.headingRow}>
        <h2 id="global-settings-heading" className={styles.sectionHeading}>
          {t("options.title")}
        </h2>
        <InfoButton
          label={t("options.whereSaved")}
          onClick={() => setIsConfigInfoOpen(true)}
        />
      </div>

      <Modal
        title={t("options.savedTitle")}
        isOpen={isConfigInfoOpen}
        onClose={() => setIsConfigInfoOpen(false)}
      >
        <p>
          {t("options.savedIntro")}
        </p>
        <CopyablePath path={configPath} copyLabel={t("options.copySettingsPath")} />
        <p className={styles.modalNote}>
          <Trans
            t={t}
            i18nKey="options.cacheNote"
            components={{ em: <em /> }}
          />
        </p>
        <CopyablePath path={albumCacheFile} copyLabel={t("options.copyCachePath")} />
        <p className={styles.modalNote}>
          <Trans
            t={t}
            i18nKey="options.videosNote"
            components={{ em: <em /> }}
          />
        </p>
        <CopyablePath
          path={officialVideosFile}
          copyLabel={t("options.copyVideosPath")}
        />
      </Modal>

      {globalPrompt && (
        <div role="status">
          <p>{translate(t, globalPrompt)}</p>
        </div>
      )}

      <div className={styles.settingsGroup}>
        <div className={styles.subGroup}>
          <h3 className={styles.subHeading}>{t("options.actions")}</h3>

          <div className={styles.actionList}>
            <label className={styles.checkboxLabel}>
              <input
                type="checkbox"
                checked={isPluginEnabled("album_tagging", true)}
                onChange={() => onTogglePlugin("album_tagging")}
              />
              <span>{t("options.albumTagging")}</span>
            </label>

            <div className={`${styles.actionWithNote} ${styles.nestedAction}`}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("album_lookup", false)}
                  disabled={!isPluginEnabled("album_tagging", true)}
                  onChange={() => onTogglePlugin("album_lookup")}
                />
                <span>{t("options.albumLookup")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.albumLookupNote")}
              </span>
            </div>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("track_sorting", true)}
                  onChange={() => onTogglePlugin("track_sorting")}
                />
                <span>{t("options.trackSorting")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.trackSortingNote")}
              </span>
            </div>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("artist_album_folders", false)}
                  onChange={() => onTogglePlugin("artist_album_folders")}
                />
                <span>{t("options.artistAlbum")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.artistAlbumNote")}
              </span>
            </div>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("volume_normalisation", false)}
                  onChange={() => onTogglePlugin("volume_normalisation")}
                />
                <span>{t("options.volume")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.volumeNote")}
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
                <span>{t("options.trackVolume")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.trackVolumeNote")}
              </span>
            </div>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("cover_art", true)}
                  onChange={() => onTogglePlugin("cover_art")}
                />
                <span>{t("options.coverArt")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.coverArtNote")}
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
                <span>{t("options.coverLookup")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.coverLookupNote")}
              </span>
            </div>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("lyrics_lookup", false)}
                  onChange={() => onTogglePlugin("lyrics_lookup")}
                />
                <span>{t("options.lyricsLookup")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.lyricsLookupNote")}
              </span>
            </div>

            <div className={styles.actionWithNote}>
              <label className={styles.checkboxLabel}>
                <input
                  type="checkbox"
                  checked={isPluginEnabled("genre_lookup", false)}
                  onChange={() => onTogglePlugin("genre_lookup")}
                />
                <span>{t("options.genreLookup")}</span>
              </label>
              <span className={styles.helperNote}>
                {t("options.genreLookupNote")}
              </span>
            </div>
          </div>
        </div>

        <div className={styles.otherSettingsBlock}>
          <h3 className={styles.otherSettingsHeading}>{t("options.other")}</h3>

          <div
            className={styles.fieldRow}
            data-highlight-destination={highlightDestination ? "true" : "false"}
          >
            <button
              type="button"
              className={styles.selectFolderBtn}
              onClick={onPickDestination}
            >
              {t("library.selectDestination")}
            </button>
            <span>{global.destinationFolder}</span>
          </div>
        </div>
      </div>
    </section>
  );
}
