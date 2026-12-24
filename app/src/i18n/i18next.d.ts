import "i18next";
import type en from "../locales/en.json";

// A key that is not in en.json is an error when building
declare module "i18next" {
  interface CustomTypeOptions {
    defaultNS: "translation";
    nsSeparator: false;
    resources: { translation: typeof en };
  }
}
