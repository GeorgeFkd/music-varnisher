import { useTranslation } from "react-i18next";
import { translate, type Text } from "../i18n/message";
import styles from "./ErrorMessage.module.css";

export interface ErrorMessageProps {
  message: Text | null;
}

export function ErrorMessage({ message }: ErrorMessageProps) {
  const { t } = useTranslation();
  if (!message) return null;
  return (
    <div className={styles.errorBar} role="alert">
      {translate(t, message)}
    </div>
  );
}
