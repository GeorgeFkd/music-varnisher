import { useId, useState, type FormEvent, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import styles from "./WordListSetting.module.css";

export interface WordListSettingProps {
  title: string;
  description: ReactNode;
  words: string[];
  defaultWords: string[];
  onChange: (words: string[]) => void;
}

export function WordListSetting({
  title,
  description,
  words,
  defaultWords,
  onChange,
}: WordListSettingProps) {
  const { t } = useTranslation();
  const headingId = useId();
  const [newWord, setNewWord] = useState<string>("");

  const word = newWord.trim().toLowerCase();
  const isDuplicate = words.some((w) => w.toLowerCase() === word);
  // Only letters and digits are compared, so a word without any would do nothing
  const canAdd = /[\p{L}\p{N}]/u.test(word) && !isDuplicate;
  const isDefault =
    words.length === defaultWords.length &&
    defaultWords.every((w) => words.includes(w));

  function handleAdd(event: FormEvent) {
    event.preventDefault();
    if (!canAdd) return;
    onChange([...words, word]);
    setNewWord("");
  }

  return (
    <section className={styles.section} aria-labelledby={headingId}>
      <h2 id={headingId} className={styles.heading}>
        {title}
      </h2>
      <p className={styles.description}>{description}</p>

      {words.length > 0 ? (
        <ul className={styles.words}>
          {words.map((w) => (
            <li key={w} className={styles.word}>
              {w}
              <button
                type="button"
                className={styles.removeBtn}
                onClick={() => onChange(words.filter((other) => other !== w))}
                aria-label={t("common.remove", { name: w })}
                title={t("common.remove", { name: w })}
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className={styles.description}>{t("settings.words.empty")}</p>
      )}

      <form className={styles.actions} onSubmit={handleAdd}>
        <input
          className={styles.input}
          type="text"
          value={newWord}
          onChange={(e) => setNewWord(e.target.value)}
          placeholder={t("settings.words.placeholder")}
          aria-label={t("settings.words.addTo", { list: title })}
        />
        <button type="submit" className={styles.btn} disabled={!canAdd}>
          {t("settings.words.add")}
        </button>
        <button
          type="button"
          className={styles.btn}
          onClick={() => onChange(defaultWords)}
          disabled={isDefault}
        >
          {t("settings.words.reset")}
        </button>
        {isDuplicate && (
          <span className={styles.description}>{t("settings.words.duplicate")}</span>
        )}
      </form>
    </section>
  );
}
