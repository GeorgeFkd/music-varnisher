import { useId, useState, type FormEvent } from "react";
import { Trans, useTranslation } from "react-i18next";
import { checkTagRule } from "../api/musicVarnisher.ts";
import type { TagRule } from "../types/musicVarnisher.ts";
import { errorText, translate, type Text } from "../i18n/message.ts";
import listStyles from "./WordListSetting.module.css";
import styles from "./TagRulesSetting.module.css";

export interface TagRulesSettingProps {
  rules: TagRule[];
  onChange: (rules: TagRule[]) => void;
}

const EXAMPLE = String.raw`https?://(?!musicbrainz\.org)`;

function sameRule(a: TagRule, b: TagRule): boolean {
  return (
    a.frame.toUpperCase() === b.frame.toUpperCase() && a.pattern === b.pattern
  );
}

/** Rules for tags the user doesn't want in their songs. */
export function TagRulesSetting({ rules, onChange }: TagRulesSettingProps) {
  const { t } = useTranslation();
  const components = { code: <code /> };
  const headingId = useId();
  const [frame, setFrame] = useState<string>("");
  const [pattern, setPattern] = useState<string>("");
  const [error, setError] = useState<Text | null>(null);
  const [isChecking, setIsChecking] = useState<boolean>(false);

  const rule = { frame: frame.trim(), pattern };
  const isDuplicate = rules.some((r) => sameRule(r, rule));
  const canAdd = rule.frame.length > 0 && !isDuplicate && !isChecking;

  async function handleAdd(event: FormEvent) {
    event.preventDefault();
    if (!canAdd) return;
    setIsChecking(true);
    try {
      await checkTagRule(rule);
      onChange([...rules, rule]);
      setFrame("");
      setPattern("");
      setError(null);
    } catch (err) {
      setError(errorText(err));
    } finally {
      setIsChecking(false);
    }
  }

  return (
    <section className={listStyles.section} aria-labelledby={headingId}>
      <h2 id={headingId} className={listStyles.heading}>
        {t("settings.tagRules.title")}
      </h2>
      <div className={listStyles.description}>
        <p>{t("settings.tagRules.description")}</p>
        <p>
          <Trans
            t={t}
            i18nKey="settings.tagRules.tags"
            values={{ description: t("settings.tagRules.descriptionPart") }}
            components={components}
          />
        </p>
        <p>
          <Trans
            t={t}
            i18nKey="settings.tagRules.expression"
            values={{ example: EXAMPLE }}
            components={components}
          />
        </p>
        <p className={styles.warning}>
          <Trans
            t={t}
            i18nKey="settings.tagRules.ownTags"
            components={components}
          />
        </p>
      </div>

      {rules.length > 0 ? (
        <ul className={styles.rules}>
          {rules.map((r) => (
            <li key={`${r.frame}\0${r.pattern}`} className={styles.rule}>
              <code className={styles.frame}>{r.frame}</code>
              <code className={styles.pattern}>
                {r.pattern || t("settings.tagRules.always")}
              </code>
              <button
                type="button"
                className={listStyles.removeBtn}
                onClick={() => onChange(rules.filter((o) => !sameRule(o, r)))}
                aria-label={t("settings.tagRules.removeRuleNamed", {
                  tag: r.frame,
                  pattern: r.pattern,
                })}
                title={t("settings.tagRules.removeRule")}
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className={listStyles.description}>
          {t("settings.tagRules.empty")}
        </p>
      )}

      <form className={listStyles.actions} onSubmit={(e) => void handleAdd(e)}>
        <input
          className={`${listStyles.input} ${styles.frameInput}`}
          type="text"
          value={frame}
          onChange={(e) => {
            setFrame(e.target.value);
            setError(null);
          }}
          placeholder={t("settings.tagRules.tagPlaceholder")}
          aria-label={t("settings.tagRules.tagLabel")}
        />
        <input
          className={`${listStyles.input} ${styles.patternInput}`}
          type="text"
          value={pattern}
          onChange={(e) => {
            setPattern(e.target.value);
            setError(null);
          }}
          placeholder={t("settings.tagRules.patternPlaceholder")}
          aria-label={t("settings.tagRules.patternLabel")}
          spellCheck={false}
        />
        <button type="submit" className={listStyles.btn} disabled={!canAdd}>
          {t("settings.tagRules.add")}
        </button>
        {isDuplicate && <span>{t("settings.tagRules.duplicate")}</span>}
      </form>
      {error && (
        <p className={styles.error} role="alert">
          {translate(t, error)}
        </p>
      )}
    </section>
  );
}
