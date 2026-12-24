# Translations

Every `.json` file here is a language, named by its code: `el.json` for Greek, `pt-BR.json` for
Brazilian Portuguese. `en.json` is the original, and the only one where texts are added.

## Adding or editing a language

1. Copy `en.json` to the new name, or open the existing file.
2. Translate only the text on the right: `"check": "Check library"`.
3. Texts you leave out, or leave as `""`, are shown in English.

The app finds new files by itself. A choice of languages appears in Settings once there are two.

- `{{count}}`, `{{path}}` and the like are replaced by the app. Keep them as they are, but put them
  where your language needs them.
- `<strong>…</strong>`, `<em>…</em>` and `<code>…</code>` are formatting. Keep them around the
  matching words.
- Plurals end in `_one` and `_other`. Use the forms your language has, for example `_one`, `_few`,
  `_many` and `_other` in Polish.

`npm run lint` in `app/` checks all of this, and shows how much of each language is translated.

## Context

- `backend.reason.*` are parts of other sentences, as in "The cover for “X” can't be used:
  **the image is bigger than 10 MB**". They start in lower case and have no full stop.
- `library.scannedFiles` and `library.scannedFolders` go into `library.scanned`, and
  `repair.repairedFolders` and `repair.repairedFiles` into `repair.repairedInPlace` and
  `repair.repairedCopy`.
- `lookup.*.progress` counts folders, as in "3 of 12: Name of the folder".
- "Noise words" are words like "official video" that are removed from the names of songs.
- Names of tags (`COMM`, `TXXX`), ReplayGain, MusicBrainz and LRCLIB stay as they are.
