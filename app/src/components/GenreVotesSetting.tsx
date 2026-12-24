import { useId } from "react";
import { useTranslation } from "react-i18next";
import listStyles from "./WordListSetting.module.css";

export interface GenreVotesSettingProps {
  minVotes: number;
  onChange: (minVotes: number) => void;
}

const MAX_MIN_VOTES = 100;

/** How many votes on MusicBrainz a genre needs. */
export function GenreVotesSetting({ minVotes, onChange }: GenreVotesSettingProps) {
  const { t } = useTranslation();
  const headingId = useId();
  const inputId = useId();
  return (
    <section className={listStyles.section} aria-labelledby={headingId}>
      <h2 id={headingId} className={listStyles.heading}>
        {t("settings.genres.title")}
      </h2>
      <p className={listStyles.description}>
        {t("settings.genres.description")}
      </p>
      <div className={listStyles.actions}>
        <label htmlFor={inputId}>{t("settings.genres.votesNeeded")}</label>
        <input
          id={inputId}
          className={listStyles.input}
          style={{ width: "6rem" }}
          type="number"
          min={0}
          max={MAX_MIN_VOTES}
          step={1}
          value={minVotes}
          onChange={(e) => {
            const value = Math.round(Number(e.target.value));
            if (Number.isFinite(value)) {
              onChange(Math.min(MAX_MIN_VOTES, Math.max(0, value)));
            }
          }}
        />
        <button
          type="button"
          className={listStyles.btn}
          onClick={() => onChange(1)}
          disabled={minVotes === 1}
        >
          {t("settings.genres.reset", { votes: 1 })}
        </button>
      </div>
    </section>
  );
}
