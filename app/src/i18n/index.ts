import i18n from "i18next";
import { initReactI18next } from "react-i18next";

export const SOURCE_LANGUAGE = "en";

/** Every file in `locales` is a language, so a new one only has to be put there. */
const files = import.meta.glob<Record<string, unknown>>("../locales/*.json", {
  eager: true,
  import: "default",
});

const resources = Object.fromEntries(
  Object.entries(files).map(([path, translation]) => [
    path.replace(/^.*\/|\.json$/g, ""),
    { translation },
  ])
);

/** As in the names of the files: "en", "pt-BR" */
export const LANGUAGES = Object.keys(resources).sort();

/** The language in its own words, as in "Ελληνικά". */
export function languageName(language: string): string {
  const name = new Intl.DisplayNames([language], { type: "language" }).of(
    language
  );
  return name ?? language;
}

/** The first language of the system that the app has. */
function systemLanguage(): string {
  for (const wanted of navigator.languages) {
    const found =
      LANGUAGES.find((l) => l.toLowerCase() === wanted.toLowerCase()) ??
      LANGUAGES.find((l) => l.split("-")[0] === wanted.split("-")[0]);
    if (found) return found;
  }
  return SOURCE_LANGUAGE;
}

/** Empty, or a language that the app doesn't have (anymore), is the one of the system. */
export function applyLanguage(setting: string) {
  const language = LANGUAGES.includes(setting) ? setting : systemLanguage();
  if (i18n.language !== language) void i18n.changeLanguage(language);
}

i18n.on("languageChanged", (language) => {
  document.documentElement.lang = language;
});

void i18n.use(initReactI18next).init({
  resources,
  lng: systemLanguage(),
  fallbackLng: SOURCE_LANGUAGE,
  // Not translated yet, so English is shown
  returnEmptyString: false,
  // The files use "Text: more" only in the texts, never in the keys
  nsSeparator: false,
  // React does that already
  interpolation: { escapeValue: false },
});

export default i18n;
