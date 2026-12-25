import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  markInstrumental,
  removeMissing,
  saveMissingGenres,
  saveMissingLyrics,
  setMissingState,
} from "../api/musicVarnisher";
import { ErrorMessage } from "../components/ErrorMessage";
import { MissingGenres } from "../components/MissingGenres";
import { MissingLyrics } from "../components/MissingLyrics";
import styles from "../components/Missing.module.css";
import type { Missing } from "../hooks/useMissing";
import type { MissingItem } from "../types/musicVarnisher";

export interface RepairPageProps {
  missing: Missing;
  /** The library is being written */
  isLocked: boolean;
  /** Songs of this folder were changed */
  onFolderChanged: (folder: string) => void;
}

function keyOf({ kind, path }: MissingItem): string {
  return `${kind}:${path}`;
}

/** "Artist – Album", or the name of the folder if they aren't known. */
function albumName({ artist, album, folder }: MissingItem): string {
  const names = [artist, album].filter((name) => name);
  if (!album) return folder.split(/[\\/]/).pop() ?? folder;
  // Several artists in one tag are separated by a zero byte
  return names.join(" – ").replaceAll("\0", " / ");
}

function byFolder(items: MissingItem[]): [string, MissingItem[]][] {
  const groups = new Map<string, MissingItem[]>();
  for (const item of items) {
    groups.set(item.folder, [...(groups.get(item.folder) ?? []), item]);
  }
  return [...groups].sort(([a], [b]) => a.localeCompare(b));
}

/** What wasn't found online, to fill it in by hand. */
export function RepairPage({
  missing,
  isLocked,
  onFolderChanged,
}: RepairPageProps) {
  const { t } = useTranslation();
  const [showNotNeeded, setShowNotNeeded] = useState<boolean>(false);
  const { genres, withoutLyrics, plainLyrics, notNeeded } = missing;
  const disabled = isLocked || missing.isSaving;
  const isEmpty =
    genres.length + withoutLyrics.length + plainLyrics.length === 0;

  async function save(item: MissingItem, task: () => Promise<void>) {
    if (await missing.change(task)) onFolderChanged(item.folder);
  }

  function changeEntry(item: MissingItem) {
    return {
      onNotNeeded: () =>
        void missing.change(() =>
          setMissingState(item.kind, [item.path], "notNeeded")
        ),
      onRemove: () =>
        void missing.change(() => removeMissing(item.kind, item.path)),
    };
  }

  /** All of them are in the same folder. */
  function setInstrumental(songs: MissingItem[], isInstrumental: boolean) {
    const paths = songs.map((song) => song.path);
    void save(songs[0], () => markInstrumental(paths, isInstrumental));
  }

  function listAgain(item: MissingItem) {
    if (item.state === "instrumental") setInstrumental([item], false);
    else
      void missing.change(() =>
        setMissingState(item.kind, [item.path], "open")
      );
  }

  /** For albums without words, which the online service doesn't know */
  const notNeededButton = (songs: MissingItem[]) =>
    songs.length > 1 && (
      <button
        type="button"
        className={styles.linkBtn}
        disabled={disabled}
        onClick={() =>
          void missing.change(() =>
            setMissingState(
              "lyrics",
              songs.map((song) => song.path),
              "notNeeded"
            )
          )
        }
      >
        {t("repair.albumNotNeeded", { count: songs.length })}
      </button>
    );

  const instrumentalButton = (songs: MissingItem[]) => {
    const available = songs.filter((song) => !song.problem);
    return (
      available.length > 1 && (
        <button
          type="button"
          className={styles.linkBtn}
          disabled={disabled}
          title={t("repair.instrumentalHint")}
          onClick={() => setInstrumental(available, true)}
        >
          {t("repair.albumInstrumental", { count: available.length })}
        </button>
      )
    );
  };

  const songList = (songs: MissingItem[]) => (
    <ul className={styles.songs}>
      {songs.map((item) => (
        <MissingLyrics
          key={keyOf(item)}
          item={item}
          disabled={disabled}
          onSave={(text) =>
            void save(item, () => saveMissingLyrics(item.path, text))
          }
          onInstrumental={
            item.lyrics === "none" ? () => setInstrumental([item], true) : null
          }
          {...changeEntry(item)}
        />
      ))}
    </ul>
  );

  return (
    <>
      <p className={styles.note}>{t("repair.intro")}</p>
      <ErrorMessage message={missing.errorMessage} />
      {isLocked && <p className={styles.note}>{t("repair.locked")}</p>}
      {isEmpty && <p>{t("repair.empty")}</p>}

      {genres.length > 0 && (
        <section className={styles.section}>
          <h2 className={styles.heading}>
            {t("repair.genresTitle", { count: genres.length })}
          </h2>
          {genres.map((item) => (
            <MissingGenres
              key={keyOf(item)}
              item={item}
              title={albumName(item)}
              disabled={disabled}
              onSave={(text) =>
                void save(item, () => saveMissingGenres(item.path, text))
              }
              {...changeEntry(item)}
            />
          ))}
        </section>
      )}

      {withoutLyrics.length > 0 && (
        <section className={styles.section}>
          <h2 className={styles.heading}>
            {t("repair.lyricsTitle", { count: withoutLyrics.length })}
          </h2>
          {byFolder(withoutLyrics).map(([folder, songs]) => (
            <div key={folder} className={styles.album}>
              <div className={styles.head}>
                <strong>{albumName(songs[0])}</strong>
                <span className={styles.path}>{folder}</span>
                {instrumentalButton(songs)}
                {notNeededButton(songs)}
              </div>
              {songList(songs)}
            </div>
          ))}
        </section>
      )}

      {plainLyrics.length > 0 && (
        <section className={styles.section}>
          <h2 className={styles.heading}>
            {t("repair.plainTitle", { count: plainLyrics.length })}
          </h2>
          <p className={styles.note}>{t("repair.plainNote")}</p>
          {byFolder(plainLyrics).map(([folder, songs]) => (
            <details key={folder} className={styles.album}>
              <summary>
                <strong>{albumName(songs[0])}</strong>
                <span className={styles.note}>
                  {t("repair.songs", { count: songs.length })}
                </span>
              </summary>
              <div className={styles.head}>
                <span className={styles.path}>{folder}</span>
                {notNeededButton(songs)}
              </div>
              {songList(songs)}
            </details>
          ))}
        </section>
      )}

      {notNeeded.length > 0 && (
        <section className={styles.section}>
          <label className={styles.head}>
            <input
              type="checkbox"
              checked={showNotNeeded}
              onChange={(e) => setShowNotNeeded(e.target.checked)}
            />
            {t("repair.showNotNeeded", { count: notNeeded.length })}
          </label>
          {showNotNeeded && (
            <ul className={styles.songs}>
              {notNeeded.map((item) => (
                <li key={keyOf(item)} className={styles.song}>
                  <div className={styles.head}>
                    <strong>
                      {item.kind === "genres"
                        ? t("repair.genresOf", { name: albumName(item) })
                        : t("repair.lyricsOf", { name: item.title ?? item.path })}
                    </strong>
                    {item.state === "instrumental" && (
                      <span className={styles.note}>
                        {t("repair.instrumental")}
                      </span>
                    )}
                    <span className={styles.path}>{item.path}</span>
                    <button
                      type="button"
                      className={styles.btn}
                      disabled={disabled}
                      onClick={() => listAgain(item)}
                    >
                      {t("repair.listAgain")}
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </section>
      )}
    </>
  );
}
