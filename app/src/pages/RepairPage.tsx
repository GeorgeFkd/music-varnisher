import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  markInstrumental,
  removeMissing,
  saveMissingGenres,
  saveMissingLyrics,
  setMissingState,
} from "../api/musicVarnisher";
import {
  albumName,
  byFolder,
  formatTime,
  searchedAt,
  searchedLast,
  searchText,
} from "../components/albums";
import { ErrorMessage } from "../components/ErrorMessage";
import { LyricsSearchStatus } from "../components/LyricsSearchStatus";
import { MissingGenres } from "../components/MissingGenres";
import { MissingLyrics } from "../components/MissingLyrics";
import { OfficialVideos } from "../components/OfficialVideos";
import { SectionLink } from "../components/SectionLink";
import styles from "../components/Missing.module.css";
import { useLyricsSearch } from "../hooks/useLyricsSearch";
import type { Missing } from "../hooks/useMissing";
import type { MissingItem } from "../types/musicVarnisher";

export interface RepairPageProps {
  missing: Missing;
  /** The library is being written */
  isLocked: boolean;
  /** Look for lyrics when a video is replaced */
  findLyrics: boolean;
  cacheFile: string;
  /** Songs of this folder were changed */
  onFolderChanged: (folder: string) => void;
}

function keyOf({ kind, path }: MissingItem): string {
  return `${kind}:${path}`;
}

/** What wasn't found online, to fill it in by hand. */
export function RepairPage({
  missing,
  isLocked,
  findLyrics,
  cacheFile,
  onFolderChanged,
}: RepairPageProps) {
  const { t } = useTranslation();
  const [showNotNeeded, setShowNotNeeded] = useState<boolean>(false);
  const { genres, withoutLyrics, plainLyrics, notNeeded } = missing;
  const lyricsSearch = useLyricsSearch(missing, cacheFile, onFolderChanged);
  const disabled = isLocked || missing.isSaving;
  const isEmpty =
    genres.length + withoutLyrics.length + plainLyrics.length === 0;

  const lyricsAlbums = searchedLast(byFolder(withoutLyrics));
  const plainAlbums = searchedLast(byFolder(plainLyrics));
  // In the order of the page
  const titlesOf = (albums: [string, MissingItem[]][]) =>
    albums.flatMap(([, songs]) =>
      songs.map((song) => searchText(song.artist, song.title, song.path))
    );

  // The lists can be long, so the ones below would be hard to find
  const sections = [
    {
      id: "repair-genres",
      count: genres.length,
      title: t("repair.genresTitle", { count: genres.length }),
      names: genres.map((item) => albumName(item)),
      copyHint: t("repair.copyAlbums"),
    },
    {
      id: "repair-lyrics",
      count: withoutLyrics.length,
      title: t("repair.lyricsTitle", { count: withoutLyrics.length }),
      names: titlesOf(lyricsAlbums),
      copyHint: t("repair.copyTitles"),
    },
    {
      id: "repair-plain",
      count: plainLyrics.length,
      title: t("repair.plainTitle", { count: plainLyrics.length }),
      names: titlesOf(plainAlbums),
      copyHint: t("repair.copyTitles"),
    },
    {
      id: "repair-videos",
      count: missing.videos.length,
      title: t("repair.videos.title", { count: missing.videos.length }),
      names: byFolder(missing.videos).flatMap(([, songs]) =>
        songs.map((song) => searchText(song.artist, song.title, song.file))
      ),
      copyHint: t("repair.copyTitles"),
    },
  ].filter((section) => section.count > 0);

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

  /** Lighter if nothing was found for any of the songs */
  const albumTitle = (songs: MissingItem[]) => (
    <strong className={searchedAt(songs) === null ? "" : styles.searched}>
      {albumName(songs[0])}
    </strong>
  );

  /** For a closed album, whose songs can't be seen */
  const searchedNote = (songs: MissingItem[]) => {
    const seconds = searchedAt(songs);
    return (
      seconds !== null && (
        <span className={styles.note}>
          {t("repair.search.notFoundAt", { time: formatTime(seconds) })}
        </span>
      )
    );
  };

  const searchButton = (songs: MissingItem[]) => {
    const available = songs.filter((song) => !song.problem);
    return (
      available.length > 0 && (
        <button
          type="button"
          className={styles.btn}
          disabled={disabled}
          title={t("repair.search.hint")}
          onClick={() =>
            void lyricsSearch.start(albumName(songs[0]), available)
          }
        >
          {t("repair.search.start")}
        </button>
      )
    );
  };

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
      {sections.length > 0 && (
        <nav className={styles.actions} aria-label={t("repair.sections")}>
          {sections.map(({ id, title, names, copyHint }) => (
            <SectionLink
              key={id}
              id={id}
              title={title}
              names={names}
              copyHint={copyHint}
            />
          ))}
        </nav>
      )}
      {isLocked && <p className={styles.note}>{t("repair.locked")}</p>}
      {isEmpty && <p>{t("repair.empty")}</p>}

      {genres.length > 0 && (
        <section className={styles.section}>
          <h2 id="repair-genres" className={styles.heading}>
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
          <h2 id="repair-lyrics" className={styles.heading}>
            {t("repair.lyricsTitle", { count: withoutLyrics.length })}
          </h2>
          {lyricsAlbums.map(([folder, songs]) => (
            <div key={folder} className={styles.album}>
              <div className={styles.head}>
                {albumTitle(songs)}
                <span className={styles.path}>{folder}</span>
                {searchButton(songs)}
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
          <h2 id="repair-plain" className={styles.heading}>
            {t("repair.plainTitle", { count: plainLyrics.length })}
          </h2>
          <p className={styles.note}>{t("repair.plainNote")}</p>
          {plainAlbums.map(([folder, songs]) => (
            <details key={folder} className={styles.album}>
              <summary>
                {albumTitle(songs)}
                <span className={styles.note}>
                  {t("repair.songs", { count: songs.length })}
                </span>
                {searchedNote(songs)}
              </summary>
              <div className={styles.head}>
                <span className={styles.path}>{folder}</span>
                {searchButton(songs)}
                {notNeededButton(songs)}
              </div>
              {songList(songs)}
            </details>
          ))}
        </section>
      )}

      <OfficialVideos
        missing={missing}
        disabled={disabled}
        findLyrics={findLyrics}
        cacheFile={cacheFile}
        onFolderChanged={onFolderChanged}
      />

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
                    <span className={styles.track}>
                      {item.kind === "genres"
                        ? t("repair.genresOf", { name: albumName(item) })
                        : t("repair.lyricsOf", { name: item.title ?? item.path })}
                    </span>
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

      {lyricsSearch.search && (
        <LyricsSearchStatus
          search={lyricsSearch.search}
          onStop={lyricsSearch.stop}
          onClose={lyricsSearch.close}
        />
      )}
    </>
  );
}
