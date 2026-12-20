import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { inspectImage, loadCover } from "../api/musicVarnisher.ts";
import type {
  CoverChoice,
  CoverOption,
  CoverReport,
} from "../types/musicVarnisher.ts";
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
  incomplete: "Tracks without a cover get this one:",
  different: "All tracks get the selected cover, click another one to change it:",
  playlist:
    "Every track has its own cover, so this looks like a playlist. Choose an image of your own for all of them, or keep them as they are.",
  missing: "There is no cover in the tracks or the folder.",
};

function labelOf({ source, trackCount }: CoverOption): string {
  if (source.kind === "track") return `${trackCount} track(s)`;
  if (source.kind === "folder") return source.file;
  if (source.kind === "download") return "Found online";
  return source.path.split(/[/\\]/).pop() ?? "";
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
        filters: [{ name: "Images", extensions: ["jpg", "jpeg", "png"] }],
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
      <div className={styles.options}>
        {report.options.map((option) => (
          <button
            key={option.id}
            type="button"
            className={styles.option}
            aria-pressed={report.chosen?.id === option.id}
            disabled={disabled}
            onClick={() => choose(option)}
          >
            <CoverPreview
              parentFolder={parentFolder}
              folder={folder}
              option={option}
            />
            <span className={styles.label} title={labelOf(option)}>
              {labelOf(option)}
            </span>
            <span className={styles.size}>
              {option.width}×{option.height}
            </span>
          </button>
        ))}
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
        </div>
      </div>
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
  const [url, setUrl] = useState<string | null>(null);
  const [hasFailed, setHasFailed] = useState<boolean>(false);
  // The same image can come from another object after an update
  const latestOption = useRef<CoverOption>(option);

  useEffect(() => {
    latestOption.current = option;
  }, [option]);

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

  useEffect(() => {
    if (!isVisible) return;
    let objectUrl: string | null = null;
    let isOutdated = false;
    const { id, source } = latestOption.current;
    loadCover(parentFolder, folder, { id, source })
      .then((data) => {
        if (isOutdated) return;
        objectUrl = URL.createObjectURL(new Blob([data]));
        setUrl(objectUrl);
      })
      .catch(() => {
        if (!isOutdated) setHasFailed(true);
      });
    return () => {
      isOutdated = true;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [isVisible, parentFolder, folder, option.id]);

  return (
    <span ref={box} className={styles.preview}>
      {url && !hasFailed && (
        <img src={url} alt="" onError={() => setHasFailed(true)} />
      )}
      {hasFailed && "No preview"}
    </span>
  );
}
