import { useState } from "react";
import { useTranslation } from "react-i18next";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  previewReplacement,
  removeVideo,
  replaceVideo,
} from "../api/musicVarnisher.ts";
import type { Missing } from "../hooks/useMissing.ts";
import { errorText, translate, type Text } from "../i18n/message.ts";
import type {
  Replaced,
  ReplacementPreview,
  VideoItem,
} from "../types/musicVarnisher.ts";
import { albumName, byFolder, fileName } from "./albums.ts";
import { ErrorMessage } from "./ErrorMessage.tsx";
import styles from "./Missing.module.css";

export interface OfficialVideosProps {
  missing: Missing;
  disabled: boolean;
  /** Look for lyrics that fit the new version */
  findLyrics: boolean;
  cacheFile: string;
  /** Songs of this folder were changed */
  onFolderChanged: (folder: string) => void;
}

/** The file that was picked for a song, until it's confirmed */
interface Picked extends ReplacementPreview {
  file: string;
  newFile: string;
}

function asMinutes(seconds: number): string {
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
}

/** The songs that were official videos, to replace them with the audio version. */
export function OfficialVideos({
  missing,
  disabled,
  findLyrics,
  cacheFile,
  onFolderChanged,
}: OfficialVideosProps) {
  const { t } = useTranslation();
  const { videos, videosFile, isSaving } = missing;
  const [picked, setPicked] = useState<Picked | null>(null);
  // Of the song `file`
  const [problem, setProblem] = useState<{ file: string; text: Text } | null>(
    null
  );
  const [done, setDone] = useState<(Replaced & { title: string }) | null>(null);

  if (videos.length === 0 && !done) return null;

  async function pick({ file, title }: VideoItem) {
    setProblem(null);
    setPicked(null);
    try {
      const newFile = await openDialog({
        title: t("repair.videos.pick", { name: title }),
        filters: [{ name: "MP3", extensions: ["mp3"] }],
      });
      if (typeof newFile !== "string") return;
      const preview = await previewReplacement(videosFile, file, newFile);
      setPicked({ file, newFile, ...preview });
    } catch (err) {
      setProblem({ file, text: errorText(err) });
    }
  }

  async function replace({ file, title, folder }: VideoItem, newFile: string) {
    setDone(null);
    const isDone = await missing.change(async () => {
      const replaced = await replaceVideo({
        listFile: videosFile,
        file,
        newFile,
        findLyrics,
        cacheFile,
      });
      setDone({ ...replaced, title });
    });
    if (!isDone) return;
    setPicked(null);
    onFolderChanged(folder);
  }

  const song = (video: VideoItem) => (
    <li key={video.file} className={styles.song}>
      <div className={styles.head} title={fileName(video.file)}>
        <span className={styles.track}>{video.title}</span>
        {!video.isGone && (
          <button
            type="button"
            className={styles.btn}
            disabled={disabled}
            onClick={() => void pick(video)}
          >
            {t("repair.videos.replaceWith")}
          </button>
        )}
        <button
          type="button"
          className={styles.linkBtn}
          disabled={disabled}
          title={t("repair.videos.keepHint")}
          onClick={() =>
            void missing.change(() => removeVideo(videosFile, video.file))
          }
        >
          {video.isGone ? t("repair.remove") : t("repair.videos.keep")}
        </button>
      </div>
      {video.isGone && (
        <span className={styles.problem}>{t("repair.videos.gone")}</span>
      )}
      <ErrorMessage
        message={problem?.file === video.file ? problem.text : null}
      />
      {picked?.file === video.file && (
        <div className={styles.actions}>
          <span className={styles.path}>
            {t("repair.videos.confirm", {
              file: fileName(picked.newFile),
              length: asMinutes(picked.newSeconds),
              before:
                picked.oldSeconds === null ? "?" : asMinutes(picked.oldSeconds),
            })}
          </span>
          <button
            type="button"
            className={styles.btn}
            disabled={disabled}
            onClick={() => void replace(video, picked.newFile)}
          >
            {isSaving
              ? t("repair.videos.replacing")
              : t("repair.videos.replace")}
          </button>
          <button
            type="button"
            className={styles.linkBtn}
            disabled={disabled}
            onClick={() => setPicked(null)}
          >
            {t("repair.videos.cancel")}
          </button>
        </div>
      )}
    </li>
  );

  return (
    <section className={styles.section}>
      <h2 id="repair-videos" className={styles.heading}>
        {t("repair.videos.title", { count: videos.length })}
      </h2>
      <p className={styles.note}>{t("repair.videos.note")}</p>
      {done && (
        <div role="status">
          <p className={styles.note}>
            {t("repair.videos.done", { name: done.title, path: done.backup })}
          </p>
          {done.notes.map((note, i) => (
            <p key={i} className={styles.problem}>
              {translate(t, note)}
            </p>
          ))}
        </div>
      )}
      {byFolder(videos).map(([folder, songs]) => (
        <details key={folder} className={styles.album}>
          <summary>
            <strong>{albumName(songs[0])}</strong>
            <span className={styles.note}>
              {t("repair.songs", { count: songs.length })}
            </span>
          </summary>
          <span className={styles.path}>{folder}</span>
          <ul className={styles.songs}>{songs.map(song)}</ul>
        </details>
      ))}
    </section>
  );
}
