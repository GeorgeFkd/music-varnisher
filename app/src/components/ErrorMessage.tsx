import styles from "./ErrorMessage.module.css";

export interface ErrorMessageProps {
  message: string | null;
}

export function ErrorMessage({ message }: ErrorMessageProps) {
  if (!message) return null;
  return (
    <div className={styles.errorBar} role="alert">
      {message}
    </div>
  );
}
