import type { MusicVarnisher } from "../hooks/useMusicVarnisher";
import { ErrorMessage } from "../components/ErrorMessage";
import { GenreVotesSetting } from "../components/GenreVotesSetting";
import { TagRulesSetting } from "../components/TagRulesSetting";
import { WordListSetting } from "../components/WordListSetting";

export interface SettingsPageProps {
  mv: MusicVarnisher;
}

export function SettingsPage({ mv }: SettingsPageProps) {
  return (
    <>
      <ErrorMessage message={mv.errorMessage} />

      <WordListSetting
        title="Noise words"
        description={
          <>
            Removed from track titles and file names. Brackets containing one
            are removed completely, so <em>video</em> turns{" "}
            <em>Song (Official Video 2005)</em> into <em>Song</em>. Changes
            apply the next time you click Calculate Changes.
          </>
        }
        words={mv.global.noiseWords}
        defaultWords={mv.defaultNoiseWords}
        onChange={mv.setNoiseWords}
      />

      <TagRulesSetting rules={mv.global.tagRules} onChange={mv.setTagRules} />

      <GenreVotesSetting
        minVotes={mv.global.genreMinVotes}
        onChange={mv.setGenreMinVotes}
      />
    </>
  );
}
