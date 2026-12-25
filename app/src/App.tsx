import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMusicVarnisher } from "./hooks/useMusicVarnisher";
import { LibraryPage } from "./pages/LibraryPage";
import { useLibrary } from "./hooks/useLibrary";
import { useMissing } from "./hooks/useMissing";
import { RepairPage } from "./pages/RepairPage";
import { SettingsPage } from "./pages/SettingsPage";
import styles from "./App.module.css";

type Page = "library" | "repair" | "settings";

const PAGES: Page[] = ["library", "repair", "settings"];

export function App() {
  const [page, setPage] = useState<Page>("library");
  const mv = useMusicVarnisher();
  const missing = useMissing(
    mv.officialVideosFile,
    // The source is never changed when copying
    mv.inPlace ? mv.sourceFolder : mv.global.destinationFolder
  );
  const library = useLibrary(mv, missing.refreshSoon);
  const { t } = useTranslation();

  const missingCount = missing.genres.length + missing.withoutLyrics.length;

  function showPage(id: Page) {
    setPage(id);
    // The files may have been changed by other programs
    if (id === "repair") void missing.refresh();
  }

  return (
    <div className={styles.page}>
      <main className={styles.card}>
        <header className={styles.header}>
          <h1 className={styles.title}>Music Varnisher</h1>
          <nav className={styles.nav} aria-label={t("nav.pages")}>
            {PAGES.map((id) => (
              <button
                key={id}
                type="button"
                className={styles.navBtn}
                aria-current={page === id ? "page" : undefined}
                onClick={() => showPage(id)}
              >
                {t(`nav.${id}`)}
                {id === "repair" && missingCount > 0 && ` (${missingCount})`}
              </button>
            ))}
          </nav>
        </header>

        {/* Only hidden, so that opened folders stay open when coming back */}
        <div className={styles.pageContent} hidden={page !== "library"}>
          <LibraryPage mv={mv} library={library} isLocked={missing.isSaving} />
        </div>
        {/* Keeps the text that isn't saved yet */}
        <div className={styles.pageContent} hidden={page !== "repair"}>
          <RepairPage
            missing={missing}
            isLocked={library.isBusy}
            findLyrics={library.isActionOn("lyrics_lookup")}
            cacheFile={mv.albumCacheFile}
            onFolderChanged={(folder) => void library.folderChanged(folder)}
          />
        </div>

        {page === "settings" && (
          <div className={styles.pageContent}>
            <SettingsPage mv={mv} onImport={library.importSettings} />
          </div>
        )}
      </main>
    </div>
  );
}

export default App;
