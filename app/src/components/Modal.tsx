import { useEffect, useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import styles from "./Modal.module.css";

export interface ModalProps {
  title: string;
  isOpen: boolean;
  onClose: () => void;
  /** Asks before doing something. Without it there is only a button to close. */
  confirm?: { label: string; onConfirm: () => void };
  children: ReactNode;
}

export function Modal({
  title,
  isOpen,
  onClose,
  confirm,
  children,
}: ModalProps) {
  const { t } = useTranslation();
  const titleId = useId();

  useEffect(() => {
    if (!isOpen) return;

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === "Escape") {
        onClose();
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  return (
    <div
      className={styles.modalBackdrop}
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          onClose();
        }
      }}
    >
      <div className={styles.modalCard}>
        <header className={styles.modalHeader}>
          <h2 id={titleId} className={styles.modalTitle}>
            {title}
          </h2>
          <button
            type="button"
            className={styles.closeBtn}
            onClick={onClose}
            aria-label={t("common.closeDialog")}
          >
            ×
          </button>
        </header>

        <div className={styles.modalBody}>{children}</div>

        <footer className={styles.modalFooter}>
          {confirm && (
            <button
              type="button"
              className={styles.secondaryBtn}
              onClick={onClose}
            >
              {t("common.cancel")}
            </button>
          )}
          <button
            type="button"
            className={styles.primaryBtn}
            onClick={confirm ? confirm.onConfirm : onClose}
          >
            {confirm ? confirm.label : t("common.gotIt")}
          </button>
        </footer>
      </div>
    </div>
  );
}
