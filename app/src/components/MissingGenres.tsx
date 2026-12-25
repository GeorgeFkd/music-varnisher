import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { translate } from "../i18n/message.ts";
import type { MissingItem } from "../types/musicVarnisher.ts";
import styles from "./Missing.module.css";

export interface MissingGenresProps {
  item: MissingItem;
  title: string;
  disabled: boolean;
  onSave: (genres: string) => void;
  onNotNeeded: () => void;
  onRemove: () => void;
}

/** The genres of an album, which all of its songs get. */
export function MissingGenres({
  item,
  title,
  disabled,
  onSave,
  onNotNeeded,
  onRemove,
}: MissingGenresProps) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<string | null>(null);
  const text = draft ?? item.genres.join(", ");

  function save(event: FormEvent) {
    event.preventDefault();
    onSave(text);
  }

  return (
    <form className={styles.item} onSubmit={save}>
      <div className={styles.head}>
        <strong>{title}</strong>
        <span className={styles.note}>
          {t("repair.songs", { count: item.songs })}
        </span>
      </div>
      <span className={styles.path}>{item.folder}</span>
      {item.problem ? (
        <p className={styles.problem}>{translate(t, item.problem)}</p>
      ) : (
        <input
          className={styles.input}
          type="text"
          value={text}
          placeholder={t("repair.genresPlaceholder")}
          aria-label={t("repair.genresOf", { name: title })}
          onChange={(e) => setDraft(e.target.value)}
        />
      )}
      <div className={styles.actions}>
        {item.problem ? (
          <button
            type="button"
            className={styles.btn}
            disabled={disabled}
            onClick={onRemove}
          >
            {t("repair.remove")}
          </button>
        ) : (
          <button
            type="submit"
            className={styles.btn}
            disabled={disabled || !text.trim()}
          >
            {t("repair.saveGenres", { count: item.songs })}
          </button>
        )}
        <button
          type="button"
          className={styles.linkBtn}
          disabled={disabled}
          onClick={onNotNeeded}
        >
          {t("repair.notNeeded")}
        </button>
      </div>
    </form>
  );
}
