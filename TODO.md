### TODOS

- Use MusicBrainz for fetching the album if not found from tags
- Also for the album tagger, make the artist the same everywhere(grab the smallest length artist, as a track might have multiple).
- Use MusicBrainz if the artist cant be found from the tags
- Basically do the same as the album name for the artist too.
- For the lyrics, there is LRCGET which might be helpful and exactly what i need(Synced or plain Lyrics, rust-id3 supports
writing that data).
- Use AcoustID for places we have nothing. Should keep a cache somehow.

### Frontend

In the Actions Enabled section I want to give info that is per folder/album everything. Everything will be done per folder, no need to do things per file, at least for now.

Also as usual extract components, so I dont have to style everything again and again.
I want the folders that should be reviewed to appear at the bottom bcs the button is closer to there and everytime one is reviewed the rest are shifted down.
Also the destination folder should be properly pre-filled and if the user wants to change it they can.

Also folders should be able to be ignored.
