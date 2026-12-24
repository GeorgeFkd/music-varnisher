// Checks the translations, as part of `npm run lint`:
// - every message of the Rust code is in en.json, with the same values
// - every text of en.json is used
// - the other languages have no unknown texts, and keep the {{values}} and <tags>
// Missing translations are only counted, as English is shown for them.

import { readFileSync, readdirSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = fileURLToPath(new URL("../..", import.meta.url));
const LOCALES = join(ROOT, "app/src/locales");
const RUST = ["crates/music-varnisher/src", "src-tauri/src"];
const PLURAL = /_(zero|one|two|few|many|other)$/;

const errors = [];

function flatten(value, prefix = "") {
  return Object.entries(value).flatMap(([key, inner]) =>
    typeof inner === "object" && inner !== null
      ? flatten(inner, `${prefix}${key}.`)
      : [[`${prefix}${key}`, inner]]
  );
}

function filesIn(folder, pattern) {
  return readdirSync(join(ROOT, folder), { recursive: true })
    .filter((name) => pattern.test(name))
    .map((name) => join(ROOT, folder, name));
}

function readLocale(file) {
  return new Map(flatten(JSON.parse(readFileSync(join(LOCALES, file), "utf8"))));
}

const valuesIn = (text) =>
  new Set([...text.matchAll(/\{\{\s*([\w.]+)[^}]*\}\}/g)].map((m) => m[1]));
const tagsIn = (text) =>
  [...text.matchAll(/<\/?[a-z]+\s*\/?>/g)].map((m) => m[0]).sort().join(" ");
/** Names of tags and expressions, which are the same in every language */
const codeIn = (text) =>
  [...text.matchAll(/<code>.*?<\/code>/g)].map((m) => m[0]).sort().join(" ");
const list = (set) => [...set].sort().join(", ") || "none";

/** The names in `, name = value, other = value)`, and where the macro ends. */
function macroParams(source, start) {
  const names = [];
  let depth = 1;
  let argument = "";
  for (let i = start; i < source.length; i += 1) {
    const char = source[i];
    if (char === '"') {
      const end = i + source.slice(i).match(/^"(?:[^"\\]|\\.)*"/)[0].length;
      argument += source.slice(i, end);
      i = end - 1;
      continue;
    }
    if ("([{".includes(char)) depth += 1;
    if (")]}".includes(char)) depth -= 1;
    if (depth === 0 || (depth === 1 && char === ",")) {
      const name = argument.match(/^\s*(\w+)\s*=/);
      if (name) names.push(name[1]);
      argument = "";
      if (depth === 0) return names;
    } else {
      argument += char;
    }
  }
  return names;
}

const english = readLocale("en.json");
/** By id without the plural ending: all the texts of it */
const texts = new Map();
for (const [key, text] of english) {
  const id = key.replace(PLURAL, "");
  texts.set(id, [...(texts.get(id) ?? []), text]);
  if (PLURAL.test(key) && !valuesIn(text).has("count")) {
    errors.push(`en.json: ${key} is a plural without {{count}}`);
  }
}
const isPlural = (id) => english.has(`${id}_other`);

// The messages of Rust
const used = new Set();
for (const file of RUST.flatMap((folder) => filesIn(folder, /\.rs$/))) {
  // Tests come last in every file, and use messages that don't exist
  const source = readFileSync(file, "utf8").split("#[cfg(test)]")[0];
  const code = source.replace(/^\s*\/\/.*$/gm, "");
  for (const match of code.matchAll(/msg!\(\s*"([^"]+)"/g)) {
    const id = match[1];
    const where = `${relative(ROOT, file)}: ${id}`;
    const params = new Set(macroParams(code, match.index + match[0].length));
    used.add(id);
    if (!texts.has(id)) {
      errors.push(`${where} is not in en.json`);
      continue;
    }
    const wanted = new Set(texts.get(id).flatMap((text) => [...valuesIn(text)]));
    if (list(params) !== list(wanted)) {
      errors.push(`${where} has the values ${list(params)}, en.json ${list(wanted)}`);
    }
  }
}

// The keys of the frontend are checked by TypeScript, here only which ones are used
const patterns = [];
for (const file of filesIn("app/src", /\.tsx?$/)) {
  const source = readFileSync(file, "utf8");
  for (const [, key] of source.matchAll(/"([\w]+(?:\.[\w]+)+)"/g)) used.add(key);
  for (const [, key] of source.matchAll(/`([\w]+\.[^`\s]*\$\{[^`\s]*)`/g)) {
    const parts = key.split(/\$\{[^}]*\}/).map((part) => part.replaceAll(".", "\\."));
    patterns.push(new RegExp(`^${parts.join("\\w+")}$`));
  }
}
for (const id of texts.keys()) {
  if (!used.has(id) && !patterns.some((pattern) => pattern.test(id))) {
    errors.push(`en.json: ${id} is not used`);
  }
}

// The other languages
for (const file of readdirSync(LOCALES).filter((name) => name.endsWith(".json"))) {
  if (file === "en.json") continue;
  const language = file.replace(".json", "");
  const forms = new Intl.PluralRules(language).resolvedOptions().pluralCategories;
  const translated = readLocale(file);
  for (const [key, text] of translated) {
    const id = key.replace(PLURAL, "");
    const form = key.match(PLURAL)?.[1];
    const isKnown =
      english.has(key) || (form && isPlural(id) && forms.includes(form));
    if (!isKnown) {
      errors.push(`${file}: ${key} is not in en.json`);
      continue;
    }
    if (text === "") continue;
    const source = english.get(key) ?? english.get(`${id}_other`);
    const [found, wanted] = [valuesIn(text), valuesIn(source)];
    // "One song" is fine without the number
    if (form) for (const values of [found, wanted]) values.delete("count");
    if (list(found) !== list(wanted)) {
      errors.push(`${file}: ${key} has the values ${list(found)}, en.json ${list(wanted)}`);
    }
    if (tagsIn(text) !== tagsIn(source)) {
      errors.push(`${file}: ${key} has other <tags> than en.json`);
    } else if (codeIn(text) !== codeIn(source)) {
      errors.push(`${file}: ${key} has other text in <code> than en.json`);
    }
  }
  const wanted = [...texts.keys()].flatMap((id) =>
    isPlural(id) ? forms.map((form) => `${id}_${form}`) : [id]
  );
  const missing = wanted.filter((key) => !translated.get(key));
  console.log(`${file}: ${wanted.length - missing.length} of ${wanted.length} texts are translated`);
}

if (errors.length > 0) {
  console.error(errors.join("\n"));
  console.error(`\n${errors.length} problem(s) with the translations`);
  process.exit(1);
}
console.log(`en.json: ${texts.size} texts, no problems`);
