import { useEffect, useRef, useState } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import { open } from "@tauri-apps/plugin-dialog";
import { inspectImage } from "../api/musicVarnisher.ts";
import type {
  CoverChoice,
  CoverOption,
  CoverReport,
} from "../types/musicVarnisher.ts";
import { errorText, translate, type Text } from "../i18n/message.ts";
import { useCoverUrl } from "../hooks/useCoverUrl";
import { CoverZoom } from "./CoverZoom";
import styles from "./CoverChoices.module.css";

export interface CoverChoicesProps {
  parentFolder: string;
  folder: string;
  report: CoverReport;
  disabled?: boolean;
  /** The option is passed as well, as a new image is not part of the report yet */
  onChoose: (choice: CoverChoice, option: CoverOption | null) => void;
}

function labelOf(t: TFunction, { source, trackCount }: CoverOption): string {
  if (source.kind === "track") {
    return trackCount === 1 ? source.file : t("cover.tracks", { count: trackCount });
  }
  if (source.kind === "folder") return source.file;
  if (source.kind === "download") return t("cover.foundOnline");
  return source.path.split(/[/\\]/).pop() ?? "";
}

/** Images of the folder that may have several frames, of which only the first is used. */
function isAnimatable(file: string): boolean {
  return /\.(gif|webp)$/i.test(file);
}

/** Where an image comes from, if it isn't inside of the tracks. */
function originOf(t: TFunction, { source }: CoverOption): string | null {
  if (source.kind === "download") return "Cover Art Archive";
  if (source.kind !== "folder") return null;
  return isAnimatable(source.file)
    ? t("cover.fromFolderFirstFrame")
    : t("cover.fromFolder");
}

/** Previews of the covers a folder could get. */
export function CoverChoices({
  parentFolder,
  folder,
  report,
  disabled = false,
  onChoose,
}: CoverChoicesProps) {
  const { t } = useTranslation();
  const [error, setError] = useState<Text | null>(null);
  const [zoomed, setZoomed] = useState<CoverOption | null>(null);

  function choose(option: CoverOption) {
    setError(null);
    const { id, source } = option;
    onChoose({ kind: "use", id, source }, option);
  }

  async function pickImage() {
    setError(null);
    try {
      const path = await open({
        title: t("cover.chooseTitle"),
        filters: [
          {
            name: t("cover.images"),
            extensions: ["jpg", "jpeg", "png", "gif", "webp", "bmp"],
          },
        ],
      });
      if (typeof path === "string" && path) choose(await inspectImage(path));
    } catch (err) {
      setError(errorText(err));
    }
  }

  return (
    <div
      className={`${styles.box} ${report.needsChoice ? styles.needsChoice : ""}`}
    >
      {report.state !== "same" && <p>{t(`cover.hint.${report.state}`)}</p>}
      {report.problem && (
        <p className={styles.error} role="alert">
          {t("cover.problem", { reason: translate(t, report.problem) })}
        </p>
      )}
      {error && (
        <p className={styles.error} role="alert">
          {translate(t, error)}
        </p>
      )}
      {report.options.length > 0 && (
        <div className={styles.options}>
          {report.options.map((option) => (
            <button
              key={option.id}
              type="button"
              className={styles.option}
              aria-pressed={report.chosen?.id === option.id}
              disabled={disabled}
              onClick={() => choose(option)}
              onContextMenu={(event) => {
                event.preventDefault();
                setZoomed(option);
              }}
            >
              <CoverPreview
                parentFolder={parentFolder}
                folder={folder}
                option={option}
              />
              {originOf(t, option) && (
                <span className={styles.origin}>{originOf(t, option)}</span>
              )}
              <span className={styles.label} title={labelOf(t, option)}>
                {labelOf(t, option)}
              </span>
              <span className={styles.size}>
                {option.width}×{option.height}
              </span>
            </button>
          ))}
        </div>
      )}
      <div className={styles.actions}>
        <button
          type="button"
          className={
            report.state === "playlist" && report.needsChoice
              ? styles.primaryBtn
              : styles.btn
          }
          disabled={disabled}
          onClick={() => void pickImage()}
        >
          {t("cover.choose")}
        </button>
        {report.state !== "missing" || report.options.length > 0 ? (
          <button
            type="button"
            className={styles.btn}
            aria-pressed={report.isKept}
            disabled={disabled}
            onClick={() => {
              setError(null);
              onChoose({ kind: "keep" }, null);
            }}
          >
            {t("cover.keep")}
          </button>
        ) : null}
        {report.options.length > 0 && (
          <span className={styles.hint}>{t("cover.enlargeHint")}</span>
        )}
      </div>
      {zoomed && (
        <CoverZoom
          parentFolder={parentFolder}
          folder={folder}
          option={zoomed}
          label={labelOf(t, zoomed)}
          onClose={() => setZoomed(null)}
        />
      )}
    </div>
  );
}

interface CoverPreviewProps {
  parentFolder: string;
  folder: string;
  option: CoverOption;
}

/** Loaded once it gets visible, as closed folders would load a lot of images for nothing. */
function CoverPreview({ parentFolder, folder, option }: CoverPreviewProps) {
  const { t } = useTranslation();
  const box = useRef<HTMLSpanElement>(null);
  const [isVisible, setIsVisible] = useState<boolean>(false);
  const { url, hasFailed, onError } = useCoverUrl(
    parentFolder,
    folder,
    option,
    isVisible
  );

  useEffect(() => {
    if (!box.current) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) {
        setIsVisible(true);
        observer.disconnect();
      }
    });
    observer.observe(box.current);
    return () => observer.disconnect();
  }, []);

  return (
    <span ref={box} className={styles.preview}>
      {url && !hasFailed && <img src={url} alt="" onError={onError} />}
      {hasFailed && t("cover.noPreview")}
    </span>
  );
}
