import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type MouseEvent,
} from "react";
import { useTranslation } from "react-i18next";
import { useCoverUrl } from "../hooks/useCoverUrl";
import type { CoverOption } from "../types/musicVarnisher.ts";
import styles from "./CoverZoom.module.css";

export interface CoverZoomProps {
  parentFolder: string;
  folder: string;
  option: CoverOption;
  label: string;
  onClose: () => void;
}

/** 1 fits into the window */
const ZOOM_LEVELS = [1, 1.5, 2, 3, 4];
const CLICK_LEVEL = 2;

/** One cover as big as the window allows, to look at its details. */
export function CoverZoom({
  parentFolder,
  folder,
  option,
  label,
  onClose,
}: CoverZoomProps) {
  const { t } = useTranslation();
  const dialog = useRef<HTMLDialogElement>(null);
  const area = useRef<HTMLDivElement>(null);
  // The part of the image to keep in the middle, from 0 to 1
  const center = useRef({ x: 0.5, y: 0.5 });
  const [level, setLevel] = useState<number>(0);
  const { url, hasFailed, onError } = useCoverUrl(
    parentFolder,
    folder,
    option,
    true
  );

  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
  }, []);

  useLayoutEffect(() => {
    const box = area.current;
    if (!box) return;
    box.scrollLeft = center.current.x * box.scrollWidth - box.clientWidth / 2;
    box.scrollTop = center.current.y * box.scrollHeight - box.clientHeight / 2;
  }, [level]);

  function changeLevel(next: number) {
    const box = area.current;
    if (box) {
      center.current = {
        x: (box.scrollLeft + box.clientWidth / 2) / box.scrollWidth,
        y: (box.scrollTop + box.clientHeight / 2) / box.scrollHeight,
      };
    }
    setLevel(next);
  }

  function handleImageClick(event: MouseEvent<HTMLImageElement>) {
    const image = event.currentTarget.getBoundingClientRect();
    center.current = {
      x: (event.clientX - image.left) / image.width,
      y: (event.clientY - image.top) / image.height,
    };
    setLevel(level === 0 ? CLICK_LEVEL : 0);
  }

  const size = {
    "--ratio": option.width / option.height,
    "--zoom": ZOOM_LEVELS[level],
  } as CSSProperties;

  return (
    <dialog
      ref={dialog}
      className={styles.dialog}
      aria-label={t("cover.zoomLabel", { name: label })}
      onClose={onClose}
      onClick={(event) => {
        // Only the part around the content is the dialog itself
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className={styles.content}>
        <header className={styles.header}>
          <span className={styles.title} title={label}>
            {label}
          </span>
          <span className={styles.size}>
            {option.width}×{option.height}
          </span>
          <button
            type="button"
            className={styles.btn}
            aria-label={t("cover.zoomOut")}
            disabled={level === 0}
            onClick={() => changeLevel(level - 1)}
          >
            −
          </button>
          <button
            type="button"
            className={styles.btn}
            aria-label={t("cover.zoomIn")}
            disabled={level === ZOOM_LEVELS.length - 1}
            onClick={() => changeLevel(level + 1)}
          >
            +
          </button>
          <button type="button" className={styles.btn} onClick={onClose}>
            {t("common.close")}
          </button>
        </header>
        <div ref={area} className={styles.area} style={size}>
          {hasFailed ? (
            <p className={styles.failed}>{t("cover.cannotShow")}</p>
          ) : (
            url && (
              <img
                className={level === 0 ? styles.image : styles.zoomedImage}
                src={url}
                alt={label}
                onClick={handleImageClick}
                onError={onError}
              />
            )
          )}
        </div>
      </div>
    </dialog>
  );
}
