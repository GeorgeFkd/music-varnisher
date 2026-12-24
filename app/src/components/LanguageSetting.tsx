import { useId } from "react";
import { useTranslation } from "react-i18next";
import { LANGUAGES, languageName } from "../i18n/index.ts";
import listStyles from "./WordListSetting.module.css";

export interface LanguageSettingProps {
  /** Empty for the one of the system */
  language: string;
  onChange: (language: string) => void;
}

/** Only shown once there is more than one language to choose from. */
export function LanguageSetting({ language, onChange }: LanguageSettingProps) {
  const { t } = useTranslation();
  const headingId = useId();
  if (LANGUAGES.length < 2) return null;
  return (
    <section className={listStyles.section} aria-labelledby={headingId}>
      <h2 id={headingId} className={listStyles.heading}>
        {t("settings.language.title")}
      </h2>
      <div className={listStyles.actions}>
        <select
          className={listStyles.input}
          value={LANGUAGES.includes(language) ? language : ""}
          onChange={(e) => onChange(e.target.value)}
          aria-label={t("settings.language.label")}
        >
          <option value="">{t("settings.language.system")}</option>
          {LANGUAGES.map((code) => (
            <option key={code} value={code} lang={code}>
              {languageName(code)}
            </option>
          ))}
        </select>
      </div>
    </section>
  );
}
