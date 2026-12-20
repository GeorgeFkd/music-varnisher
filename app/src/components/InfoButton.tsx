import styles from "./InfoButton.module.css";

export interface InfoButtonProps {
  label: string;
  onClick: () => void;
}

export function InfoButton({ label, onClick }: InfoButtonProps) {
  return (
    <button
      type="button"
      className={styles.infoBtn}
      onClick={onClick}
      aria-label={label}
      title={label}
    >
      i
    </button>
  );
}
