import { useId } from "react";
import { Trans, useTranslation } from "react-i18next";
import { CopyablePath } from "./CopyablePath";
import styles from "./SavedFiles.module.css";
import listStyles from "./WordListSetting.module.css";

export interface SavedFilesProps {
  configPath: string | null;
  albumCacheFile: string;
  officialVideosFile: string;
}

/** Where the app keeps its files. */
export function SavedFiles({
  configPath,
  albumCacheFile,
  officialVideosFile,
}: SavedFilesProps) {
  const { t } = useTranslation();
  return (
    <div className={styles.files}>
      <div>
        <p className={listStyles.description}>{t("options.savedIntro")}</p>
        <CopyablePath path={configPath} copyLabel={t("options.copySettingsPath")} />
      </div>
      <div>
        <p className={listStyles.description}>
          <Trans t={t} i18nKey="options.cacheNote" components={{ em: <em /> }} />
        </p>
        <CopyablePath path={albumCacheFile} copyLabel={t("options.copyCachePath")} />
      </div>
      <div>
        <p className={listStyles.description}>
          <Trans t={t} i18nKey="options.videosNote" components={{ em: <em /> }} />
        </p>
        <CopyablePath
          path={officialVideosFile}
          copyLabel={t("options.copyVideosPath")}
        />
      </div>
    </div>
  );
}

/** The same as a section of the Settings page. */
export function SavedFilesSetting(props: SavedFilesProps) {
  const { t } = useTranslation();
  const headingId = useId();
  return (
    <section className={listStyles.section} aria-labelledby={headingId}>
      <h2 id={headingId} className={listStyles.heading}>
        {t("options.savedTitle")}
      </h2>
      <SavedFiles {...props} />
    </section>
  );
}
