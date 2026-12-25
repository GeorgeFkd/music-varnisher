import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMusicVarnisher } from "./hooks/useMusicVarnisher";
import { LibraryPage } from "./pages/LibraryPage";
import { useLibrary } from "./hooks/useLibrary";
import { SettingsPage } from "./pages/SettingsPage";
import styles from "./App.module.css";

type Page = "library" | "settings";

const PAGES: Page[] = ["library", "settings"];

export function App() {
  const [page, setPage] = useState<Page>("library");
  const mv = useMusicVarnisher();
  const library = useLibrary(mv);
  const { t } = useTranslation();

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
                onClick={() => setPage(id)}
              >
                {t(`nav.${id}`)}
              </button>
            ))}
          </nav>
        </header>

        {/* Only hidden, so that opened folders stay open when coming back */}
        <div className={styles.pageContent} hidden={page !== "library"}>
          <LibraryPage mv={mv} library={library} />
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
