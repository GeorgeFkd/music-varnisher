import { Trans, useTranslation } from "react-i18next";
import { Modal } from "./Modal";

export interface InfoModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export function InfoModal({ isOpen, onClose }: InfoModalProps) {
  const { t } = useTranslation();
  const components = { strong: <strong /> };
  return (
    <Modal title={t("about.title")} isOpen={isOpen} onClose={onClose}>
      <p>
        <Trans t={t} i18nKey="about.intro" components={components} />
      </p>

      <ul>
        {(["copy", "inPlace", "repair"] as const).map((point) => (
          <li key={point}>
            <Trans t={t} i18nKey={`about.${point}`} components={components} />
          </li>
        ))}
      </ul>
    </Modal>
  );
}
