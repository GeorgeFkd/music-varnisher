import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { currentLyrics, loadLyricsText } from "../api/musicVarnisher.ts";
import { errorText, translate, type Text } from "../i18n/message.ts";
import type { MissingItem } from "../types/musicVarnisher.ts";
import { fileName, formatTime } from "./albums.ts";
import { ErrorMessage } from "./ErrorMessage.tsx";
import styles from "./Missing.module.css";

export interface MissingLyricsProps {
  item: MissingItem;
  disabled: boolean;
  onSave: (text: string) => void;
  onNotNeeded: () => void;
  /** Null if it has lyrics */
  onInstrumental: (() => void) | null;
  onRemove: () => void;
}

/** A line that starts like "[01:02.34]". Saving decides it with the same rule. */
const TIMED_LINE = /^\s*\[\s*\d+:\d{1,2}([.:]\d+)?\s*\]/m;

/** One song, with a text box for its lyrics that opens when it is clicked. */
export function MissingLyrics({
  item,
  disabled,
  onSave,
  onNotNeeded,
  onInstrumental,
  onRemove,
}: MissingLyricsProps) {
  const { t } = useTranslation();
  const editorId = useId();
  const [isOpen, setIsOpen] = useState<boolean>(false);
  const [draft, setDraft] = useState<string | null>(null);
  const [error, setError] = useState<Text | null>(null);
  const title = item.title ?? fileName(item.path);
  const text = draft ?? "";

  async function load(read: () => Promise<string | null>) {
    setError(null);
    try {
      const loaded = await read();
      if (loaded !== null) setDraft(loaded);
    } catch (err) {
      setError(errorText(err));
    }
  }

  function toggle() {
    setIsOpen(!isOpen);
    if (!isOpen && draft === null && item.lyrics === "plain" && !item.problem) {
      void load(() => currentLyrics(item.path));
    }
  }

  async function chooseFile(): Promise<string | null> {
    const path = await openDialog({
      title: t("repair.loadFile"),
      filters: [{ name: "LRC, TXT", extensions: ["lrc", "txt"] }],
    });
    return typeof path === "string" ? loadLyricsText(path) : null;
  }

  return (
    <li className={styles.song}>
      <div className={styles.head} title={fileName(item.path)}>
        <button
          type="button"
          className={styles.titleBtn}
          aria-expanded={isOpen}
          aria-controls={editorId}
          onClick={toggle}
        >
          {title}
        </button>
        {item.searchedAt !== undefined && (
          <span className={styles.note}>
            {t("repair.search.notFoundAt", { time: formatTime(item.searchedAt) })}
          </span>
        )}
        {onInstrumental && !item.problem && (
          <button
            type="button"
            className={styles.linkBtn}
            disabled={disabled}
            title={t("repair.instrumentalHint")}
            onClick={onInstrumental}
          >
            {t("repair.instrumental")}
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
      {item.problem && (
        <div className={styles.actions}>
          <span className={styles.problem}>{translate(t, item.problem)}</span>
          <button
            type="button"
            className={styles.btn}
            disabled={disabled}
            onClick={onRemove}
          >
            {t("repair.remove")}
          </button>
        </div>
      )}
      <div id={editorId} className={styles.editor} hidden={!isOpen || !!item.problem}>
        <textarea
          className={styles.input}
          rows={10}
          value={text}
          placeholder={t("repair.lyricsPlaceholder")}
          aria-label={t("repair.lyricsOf", { name: title })}
          onChange={(e) => setDraft(e.target.value)}
        />
        <ErrorMessage message={error} />
        <div className={styles.actions}>
          <button
            type="button"
            className={styles.btn}
            disabled={disabled || !text.trim()}
            onClick={() => onSave(text)}
          >
            {t("repair.save")}
          </button>
          <button
            type="button"
            className={styles.btn}
            disabled={disabled}
            onClick={() => void load(chooseFile)}
          >
            {t("repair.loadFile")}
          </button>
          {text.trim() && (
            <span className={styles.note}>
              {TIMED_LINE.test(text) ? t("repair.isTimed") : t("repair.isPlain")}
            </span>
          )}
        </div>
      </div>
    </li>
  );
}
