import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { open, save } from "@tauri-apps/plugin-dialog";
import { exportSettings, readSettingsFile } from "../api/musicVarnisher.ts";
import { errorText, message, translate, type Text } from "../i18n/message.ts";
import type { SettingsFile } from "../types/musicVarnisher.ts";
import { ErrorMessage } from "./ErrorMessage.tsx";
import { Modal } from "./Modal.tsx";
import listStyles from "./WordListSetting.module.css";

export interface TransferSettingProps {
  /** The current settings, for exporting */
  settings: SettingsFile;
  onImport: (file: SettingsFile) => void;
}

const FILE_NAME = "music-varnisher-settings.json";
const FILTERS = [{ name: "JSON", extensions: ["json"] }];

/** Exports the settings to a file, and imports all or some of them from one. */
export function TransferSetting({ settings, onImport }: TransferSettingProps) {
  const { t } = useTranslation();
  const headingId = useId();
  const [status, setStatus] = useState<Text | null>(null);
  const [error, setError] = useState<Text | null>(null);
  // Read but not applied until the user confirms it
  const [found, setFound] = useState<SettingsFile | null>(null);

  async function run(task: () => Promise<void>) {
    setStatus(null);
    setError(null);
    try {
      await task();
    } catch (err) {
      setError(errorText(err));
    }
  }

  async function exportToFile() {
    const path = await save({
      title: t("settings.transfer.export"),
      defaultPath: FILE_NAME,
      filters: FILTERS,
    });
    if (!path) return;
    await exportSettings(path, settings);
    setStatus(message("settings.transfer.exported", { path }));
  }

  async function chooseFile() {
    const path = await open({
      title: t("settings.transfer.import"),
      filters: FILTERS,
    });
    if (typeof path !== "string") return;
    setFound(await readSettingsFile(path));
  }

  function describe(file: SettingsFile): string[] {
    const { noiseWords, tagRules, genreMinVotes } = file.settings ?? {};
    const parts: string[] = [];
    if (file.librarySettings?.actions) parts.push(t("settings.transfer.library"));
    if (file.repairSettings) parts.push(t("settings.transfer.repair"));
    if (noiseWords) {
      parts.push(t("settings.transfer.words", { count: noiseWords.length }));
    }
    if (tagRules) {
      parts.push(t("settings.transfer.rules", { count: tagRules.length }));
    }
    if (genreMinVotes !== undefined) {
      parts.push(t("settings.transfer.votes", { votes: genreMinVotes }));
    }
    return parts;
  }

  return (
    <section className={listStyles.section} aria-labelledby={headingId}>
      <h2 id={headingId} className={listStyles.heading}>
        {t("settings.transfer.title")}
      </h2>
      <p className={listStyles.description}>
        {t("settings.transfer.description")}
      </p>
      <div className={listStyles.actions}>
        <button
          type="button"
          className={listStyles.btn}
          onClick={() => void run(exportToFile)}
        >
          {t("settings.transfer.export")}
        </button>
        <button
          type="button"
          className={listStyles.btn}
          onClick={() => void run(chooseFile)}
        >
          {t("settings.transfer.import")}
        </button>
        {status && (
          <span className={listStyles.description} role="status">
            {translate(t, status)}
          </span>
        )}
      </div>
      <ErrorMessage message={error} />

      <Modal
        title={t("settings.transfer.confirmTitle")}
        isOpen={found !== null}
        onClose={() => setFound(null)}
        confirm={{
          label: t("settings.transfer.confirm"),
          onConfirm: () => {
            if (found) onImport(found);
            setFound(null);
            setStatus(message("settings.transfer.imported"));
          },
        }}
      >
        <p>{t("settings.transfer.confirmText")}</p>
        <ul>
          {found && describe(found).map((part) => <li key={part}>{part}</li>)}
        </ul>
      </Modal>
    </section>
  );
}
