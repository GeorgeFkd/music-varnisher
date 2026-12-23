import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { inspectImage } from "../api/musicVarnisher.ts";
import type {
  CoverChoice,
  CoverOption,
  CoverReport,
} from "../types/musicVarnisher.ts";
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

const HINTS: Record<CoverReport["state"], string> = {
  same: "",
  incomplete: "Tracks without a cover get the selected one:",
  different: "All tracks get the selected cover, click another one to change it:",
  playlist:
    "Every track has its own cover, so this looks like a playlist. Click one to use it for all tracks, choose an image of your own, or keep them as they are.",
  missing: "There is no cover in the tracks or the folder.",
};

function labelOf({ source, trackCount }: CoverOption): string {
  if (source.kind === "track") {
    return trackCount === 1 ? source.file : `${trackCount} tracks`;
  }
  if (source.kind === "folder") return source.file;
  if (source.kind === "download") return "Found online";
  return source.path.split(/[/\\]/).pop() ?? "";
}

/** Images of the folder that may have several frames, of which only the first is used. */
function isAnimatable(file: string): boolean {
  return /\.(gif|webp)$/i.test(file);
}

/** Where an image comes from, if it isn't inside of the tracks. */
function originOf({ source }: CoverOption): string | null {
  if (source.kind === "download") return "Cover Art Archive";
  if (source.kind !== "folder") return null;
  return isAnimatable(source.file)
    ? "From the folder, first frame"
    : "From the folder";
}

/** Previews of the covers a folder could get. */
export function CoverChoices({
  parentFolder,
  folder,
  report,
  disabled = false,
  onChoose,
}: CoverChoicesProps) {
  const [error, setError] = useState<string | null>(null);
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
        title: "Choose a cover image",
        filters: [
          {
            name: "Images",
            extensions: ["jpg", "jpeg", "png", "gif", "webp", "bmp"],
          },
        ],
      });
      if (typeof path === "string" && path) choose(await inspectImage(path));
    } catch (err) {
      setError(String(err));
    }
  }

  return (
    <div
      className={`${styles.box} ${report.needsChoice ? styles.needsChoice : ""}`}
    >
      <p>{HINTS[report.state]}</p>
      {report.problem && (
        <p className={styles.error} role="alert">
          The chosen image can&apos;t be used: {report.problem}.
        </p>
      )}
      {error && (
        <p className={styles.error} role="alert">
          {error}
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
              {originOf(option) && (
                <span className={styles.origin}>{originOf(option)}</span>
              )}
              <span className={styles.label} title={labelOf(option)}>
                {labelOf(option)}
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
          Choose an image…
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
            Keep as they are
          </button>
        ) : null}
        {report.options.length > 0 && (
          <span className={styles.hint}>Right-click a cover to enlarge it.</span>
        )}
      </div>
      {zoomed && (
        <CoverZoom
          parentFolder={parentFolder}
          folder={folder}
          option={zoomed}
          label={labelOf(zoomed)}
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
      {hasFailed && "No preview"}
    </span>
  );
}
