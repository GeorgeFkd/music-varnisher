import { useId, useState, type FormEvent } from "react";
import { checkTagRule } from "../api/musicVarnisher.ts";
import type { TagRule } from "../types/musicVarnisher.ts";
import listStyles from "./WordListSetting.module.css";
import styles from "./TagRulesSetting.module.css";

export interface TagRulesSettingProps {
  rules: TagRule[];
  onChange: (rules: TagRule[]) => void;
}

function sameRule(a: TagRule, b: TagRule): boolean {
  return (
    a.frame.toUpperCase() === b.frame.toUpperCase() && a.pattern === b.pattern
  );
}

/** Rules for tags the user doesn't want in their songs. */
export function TagRulesSetting({ rules, onChange }: TagRulesSettingProps) {
  const headingId = useId();
  const [frame, setFrame] = useState<string>("");
  const [pattern, setPattern] = useState<string>("");
  const [error, setError] = useState<string | null>(null);
  const [isChecking, setIsChecking] = useState<boolean>(false);

  const rule = { frame: frame.trim(), pattern };
  const isDuplicate = rules.some((r) => sameRule(r, rule));
  const canAdd = rule.frame.length > 0 && !isDuplicate && !isChecking;

  async function handleAdd(event: FormEvent) {
    event.preventDefault();
    if (!canAdd) return;
    setIsChecking(true);
    try {
      await checkTagRule(rule);
      onChange([...rules, rule]);
      setFrame("");
      setPattern("");
      setError(null);
    } catch (err) {
      setError(String(err));
    } finally {
      setIsChecking(false);
    }
  }

  return (
    <section className={listStyles.section} aria-labelledby={headingId}>
      <h2 id={headingId} className={listStyles.heading}>
        Unwanted tags
      </h2>
      <div className={listStyles.description}>
        <p>
          Tags that are removed from the songs. A rule names a tag and a
          regular expression: when the text of the tag contains a match, the
          whole tag is removed. An empty expression removes the tag always.
          Changes apply the next time you click Calculate Changes or Check
          library.
        </p>
        <p>
          Tags: text tags like <code>TCON</code> or <code>TSSE</code>,{" "}
          <code>TXXX:&lt;description&gt;</code>, <code>COMM</code>,{" "}
          <code>USLT</code>, link tags like <code>WOAS</code>,{" "}
          <code>WXXX:&lt;description&gt;</code>, and <code>ID3v1</code> for the
          old tag at the end of the file.
        </p>
        <p>
          The expression is a full regular expression, so anything from a
          plain word to lookarounds works. It is searched for anywhere in the
          text, and <code>(?i)</code> at the start ignores case. For example{" "}
          <code>COMM</code> with <code>https?://(?!musicbrainz\.org)</code>{" "}
          removes comments with any link except a MusicBrainz one.
        </p>
        <p className={styles.warning}>
          Nothing is protected. Music Varnisher writes these tags itself, so a
          rule for them removes what it writes: <code>TPE1</code> artist,{" "}
          <code>TALB</code> album, <code>TIT2</code> title, <code>TRCK</code>{" "}
          track number, <code>USLT</code> lyrics, <code>TCON</code> genres, and the volume
          tags{" "}
          <code>TXXX:REPLAYGAIN_ALBUM_GAIN</code>,{" "}
          <code>TXXX:REPLAYGAIN_ALBUM_PEAK</code>,{" "}
          <code>TXXX:REPLAYGAIN_TRACK_GAIN</code> and{" "}
          <code>TXXX:REPLAYGAIN_TRACK_PEAK</code>. The cover{" "}
          (<code>APIC</code>) and timed lyrics (<code>SYLT</code>) can't be
          removed by a rule.
        </p>
      </div>

      {rules.length > 0 ? (
        <ul className={styles.rules}>
          {rules.map((r) => (
            <li key={`${r.frame}\0${r.pattern}`} className={styles.rule}>
              <code className={styles.frame}>{r.frame}</code>
              <code className={styles.pattern}>
                {r.pattern || "(always)"}
              </code>
              <button
                type="button"
                className={listStyles.removeBtn}
                onClick={() => onChange(rules.filter((o) => !sameRule(o, r)))}
                aria-label={`Remove the rule ${r.frame} ${r.pattern}`}
                title="Remove this rule"
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      ) : (
        <p className={listStyles.description}>
          There are no rules, so no tag is removed.
        </p>
      )}

      <form className={listStyles.actions} onSubmit={(e) => void handleAdd(e)}>
        <input
          className={`${listStyles.input} ${styles.frameInput}`}
          type="text"
          value={frame}
          onChange={(e) => {
            setFrame(e.target.value);
            setError(null);
          }}
          placeholder="Tag, e.g. COMM"
          aria-label="Tag of the new rule"
        />
        <input
          className={`${listStyles.input} ${styles.patternInput}`}
          type="text"
          value={pattern}
          onChange={(e) => {
            setPattern(e.target.value);
            setError(null);
          }}
          placeholder="Regular expression, empty for always"
          aria-label="Regular expression of the new rule"
          spellCheck={false}
        />
        <button type="submit" className={listStyles.btn} disabled={!canAdd}>
          Add rule
        </button>
        {isDuplicate && <span>This rule is already there.</span>}
      </form>
      {error && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </section>
  );
}
