import { Trans, useTranslation } from "react-i18next";
import type { MusicVarnisher } from "../hooks/useMusicVarnisher";
import type { SettingsFile } from "../types/musicVarnisher";
import { ErrorMessage } from "../components/ErrorMessage";
import { GenreVotesSetting } from "../components/GenreVotesSetting";
import { LanguageSetting } from "../components/LanguageSetting";
import { SavedFilesSetting } from "../components/SavedFiles";
import { TagRulesSetting } from "../components/TagRulesSetting";
import { TransferSetting } from "../components/TransferSetting";
import { WordListSetting } from "../components/WordListSetting";

export interface SettingsPageProps {
  mv: MusicVarnisher;
  onImport: (file: SettingsFile) => void;
}

export function SettingsPage({ mv, onImport }: SettingsPageProps) {
  const { t } = useTranslation();
  return (
    <>
      <ErrorMessage message={mv.errorMessage} />

      <LanguageSetting language={mv.language} onChange={mv.setLanguage} />

      <WordListSetting
        title={t("settings.words.title")}
        description={
          <Trans
            t={t}
            i18nKey="settings.words.description"
            components={{ em: <em /> }}
          />
        }
        words={mv.global.noiseWords}
        defaultWords={mv.defaultNoiseWords}
        onChange={mv.setNoiseWords}
      />

      <TagRulesSetting rules={mv.global.tagRules} onChange={mv.setTagRules} />

      <GenreVotesSetting
        minVotes={mv.global.genreMinVotes}
        onChange={mv.setGenreMinVotes}
      />

      <TransferSetting
        settings={mv.settingsToExport}
        onImport={onImport}
      />

      <SavedFilesSetting
        configPath={mv.configPath}
        albumCacheFile={mv.albumCacheFile}
        officialVideosFile={mv.officialVideosFile}
      />
    </>
  );
}
