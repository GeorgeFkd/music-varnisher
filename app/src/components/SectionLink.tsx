import { useTranslation } from "react-i18next";
import { useCopy } from "../hooks/useCopy.ts";
import styles from "./Missing.module.css";

export interface SectionLinkProps {
  id: string;
  title: string;
  /** What the button next to the link copies, one per line */
  names: string[];
  copyHint: string;
}

/** Jumps to a section of the page, or copies what is listed there. */
export function SectionLink({ id, title, names, copyHint }: SectionLinkProps) {
  const { t } = useTranslation();
  const { state, copy } = useCopy();
  return (
    <span className={styles.sectionLink}>
      {/* A real link, so going back returns to where the user was */}
      <a href={`#${id}`} className={styles.btn}>
        {title}
      </a>
      <button
        type="button"
        className={styles.btn}
        title={copyHint}
        aria-label={`${title}. ${copyHint}`}
        onClick={() => void copy(names.join("\n"))}
      >
        <span role="status">{t(`path.${state}`)}</span>
      </button>
    </span>
  );
}
