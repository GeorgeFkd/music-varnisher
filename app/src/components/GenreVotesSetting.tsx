import { useId } from "react";
import listStyles from "./WordListSetting.module.css";

export interface GenreVotesSettingProps {
  minVotes: number;
  onChange: (minVotes: number) => void;
}

const MAX_MIN_VOTES = 100;

/** How many votes on MusicBrainz a genre needs. */
export function GenreVotesSetting({ minVotes, onChange }: GenreVotesSettingProps) {
  const headingId = useId();
  const inputId = useId();
  return (
    <section className={listStyles.section} aria-labelledby={headingId}>
      <h2 id={headingId} className={listStyles.heading}>
        Genres
      </h2>
      <p className={listStyles.description}>
        Albums get at most 3 genres from MusicBrainz, the most voted first.
        People vote for and against genres there, so a genre can have 0 votes
        or fewer. Genres with fewer votes than this are left out. If none of
        the album&apos;s genres has enough votes, the artist&apos;s genres are
        used. Small albums often have only 1 vote per genre. Changes apply to
        lookups that start after the change.
      </p>
      <div className={listStyles.actions}>
        <label htmlFor={inputId}>Votes needed</label>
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
          Reset to default (1)
        </button>
      </div>
    </section>
  );
}
