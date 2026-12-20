import { useState } from "react";
import { useMusicVarnisher } from "./hooks/useMusicVarnisher";
import { LibraryPage } from "./pages/LibraryPage";
import { RepairPage } from "./pages/RepairPage";
import { SettingsPage } from "./pages/SettingsPage";
import styles from "./App.module.css";

type Page = "library" | "repair" | "settings";

const PAGES: { id: Page; label: string }[] = [
  { id: "library", label: "Library" },
  { id: "repair", label: "Repair" },
  { id: "settings", label: "Settings" },
];

export function App() {
  const [page, setPage] = useState<Page>("library");
  const mv = useMusicVarnisher();

  return (
    <div className={styles.page}>
      <main className={styles.card}>
        <header className={styles.header}>
          <h1 className={styles.title}>Music Varnisher</h1>
          <nav className={styles.nav} aria-label="Pages">
            {PAGES.map(({ id, label }) => (
              <button
                key={id}
                type="button"
                className={styles.navBtn}
                aria-current={page === id ? "page" : undefined}
                onClick={() => setPage(id)}
              >
                {label}
              </button>
            ))}
          </nav>
        </header>

        {/* Only hidden, so that opened folders stay open when coming back */}
        <div className={styles.pageContent} hidden={page !== "library"}>
          <LibraryPage mv={mv} />
        </div>
        <div className={styles.pageContent} hidden={page !== "repair"}>
          <RepairPage mv={mv} />
        </div>

        {page === "settings" && (
          <div className={styles.pageContent}>
            <SettingsPage mv={mv} />
          </div>
        )}
      </main>
    </div>
  );
}

export default App;
