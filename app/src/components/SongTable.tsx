import { useTranslation } from "react-i18next";
import type { Library, LibraryFolder } from "../hooks/useLibrary.ts";
import { DraftInput } from "./DraftInput.tsx";
import styles from "./SongTable.module.css";

export interface SongTableProps {
  folder: LibraryFolder;
  library: Library;
  inPlace: boolean;
  /** Where folders are copied to that have no destination of their own */
  destination: string;
}

const MAX_NUMBER = 999;

/** Everything about a folder that can be typed in, also if nothing is wrong with it. */
export function SongTable({
  folder,
  library,
  inPlace,
  destination,
}: SongTableProps) {
  const { t } = useTranslation();
  const { name, report, decisions } = folder;
  const disabled = library.isBusy;

  function editNumber(file: string, text: string) {
    const number = Number(text);
    const isValid =
      Number.isInteger(number) && number >= 1 && number <= MAX_NUMBER;
    library.editSong(name, file, { number: isValid ? number : null });
  }

  return (
    <details className={styles.songs}>
      <summary>{t("library.editSongs")}</summary>
      <div className={styles.body}>
        <p className={styles.note}>{t("library.editNote")}</p>
        <div className={styles.fields}>
          {report.kind === "album" &&
            (["artist", "album"] as const).map((field) => (
              <label key={field} className={styles.field}>
                {t(`library.fix.${field}`)}
                <DraftInput
                  className={styles.input}
                  type="text"
                  value={report[field] ?? ""}
                  disabled={disabled}
                  onCommit={(value) =>
                    library.choose(name, field, { [field]: value || null })
                  }
                />
              </label>
            ))}
          {!inPlace && (
            <label className={styles.field}>
              {t("library.ownDestination")}
              <DraftInput
                className={styles.input}
                type="text"
                value={decisions.destination ?? ""}
                placeholder={destination}
                disabled={disabled}
                onCommit={(value) =>
                  library.decide(name, { destination: value || null })
                }
              />
            </label>
          )}
        </div>

        <div className={styles.tableWrap}>
          <table className={styles.table}>
            <thead>
              <tr>
                <th scope="col">{t("library.column.include")}</th>
                <th scope="col">{t("library.column.number")}</th>
                <th scope="col">{t("library.column.title")}</th>
                <th scope="col">{t("library.column.lyrics")}</th>
                <th scope="col">{t("library.column.source")}</th>
                <th scope="col">{t("library.column.target")}</th>
              </tr>
            </thead>
            <tbody>
              {report.songs.map((song) => (
                <tr
                  key={song.file}
                  className={song.leftOut ? styles.leftOut : undefined}
                >
                  <td>
                    <input
                      type="checkbox"
                      checked={!song.leftOut}
                      disabled={disabled}
                      aria-label={t("library.includeSong", { file: song.file })}
                      onChange={(e) =>
                        library.editSong(name, song.file, {
                          leftOut: !e.target.checked,
                        })
                      }
                    />
                  </td>
                  <td>
                    <DraftInput
                      className={`${styles.input} ${styles.number}`}
                      type="number"
                      min={1}
                      max={MAX_NUMBER}
                      value={song.number?.toString() ?? ""}
                      disabled={disabled || song.leftOut}
                      aria-label={t("library.numberOf", { file: song.file })}
                      onCommit={(value) => editNumber(song.file, value)}
                    />
                  </td>
                  <td>
                    <DraftInput
                      className={`${styles.input} ${styles.title}`}
                      type="text"
                      value={song.title ?? ""}
                      disabled={disabled || song.leftOut}
                      aria-label={t("library.titleOf", { file: song.file })}
                      onCommit={(value) =>
                        library.editSong(name, song.file, {
                          title: value || null,
                        })
                      }
                    />
                  </td>
                  <td className={styles.lyrics}>
                    {t(`library.lyrics.${song.lyrics}`)}
                  </td>
                  <td className={styles.source}>{song.file}</td>
                  <td>{song.leftOut ? "—" : song.targetName}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </details>
  );
}
