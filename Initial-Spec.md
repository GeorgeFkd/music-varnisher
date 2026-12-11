Design Goals:

- Local First
- Things that can be done with other simple tools/mechanisms wont be implemented, or will be used from the normalisation
to implement the feature(no first hand implementations here yet).
- Minimal/Not too many features and options(at least not yet).
- No external integrations, those should be taken care by the user beforehand.

Basically an app for organising music files(albums/playlists, not for handling separate tracks and not for downloading, i might static link it). The user selects folders with MP3s. For each folder we say how many MP3s we detect and how many files are of a different type. For each folder we either do the things we do everywhere or sth else, an override. The things we can now do:

- Sort tracks and add track numbers(modified time under the hood) and rename them appropriately. (DirAction,TrackSorter)
- Make the album name and artist, artist the same in all tracks of an album. (DirAction,AlbumTagger)
- Remove comments and things that contain phrases we dont want(e.g. platform specific stuff, links). (FileAction,CommentCleaner)
- Volume normalisation, global or for each album separetely(min/max volume metric of tracks in album, probably default to max and not let the user choose). (FileAction,VolumeNormaliser) I can use mp3gain for this(ofc behind an API and all that, to support other ways later).
- Flagging mp3s that have certain properties (e.g. Official Video ones tend to have extra fillers that might not be desired, or demo songs etc. etc.)
- It can have optional AI oriented features(e.g. automatic subtitling at least for english songs and embedding it into the MP3s)
- Automatic subtitling using lrclib or whatever that is called(basically an opendb that implements such stuff) and embedding it into the mp3 in a manner that common music apps can read. (FileAction,LyricsFormatter)
- Remove redundant titling(e.g. the band name in the song is not required,DirAction,NameShortener)
- Organise a folder in the form of {artist,album} (DirAction but receives the root dir,FolderOrganiser)

Layout: Desktop app only. At the top have a destination folder that can be chosen or pre-filled from a previous session. Choose folders, for each folder have a checkbox if you will override the global options. When revealing it have the options same as the global settings. Also for each folder have a section of information(A list of checks within the folder, is the photo the same everywhere?, do the id3 tag fields have links?, is the artist the same everywhere?). The app does not delete the original files. It popups to the user the end results: how many files were processed if there were problems and all these kinds of things. It also reminds the user that the app does not delete the files automatically afterwards and that the user can go ahead and delete them. I could have a fixed window size to make sure things land in a specific way. It should also have a dry run option

The architecture is basically Checks + Actions on folders that contain MP3s. We produce an Actions list in the end and thats what we apply.

Interfaces/Modules

- CLI (just receives a json most likely, same as the GUI actually receives in the backend)
- GUI (can receive a json if needed/wanted by the user and it pre-fills everything and the user can then edit it and re-export it again)
- Backend(lib.rs for the API and the common stuff{RunContext},actions/lib.rs, actions/lyrics.rs,actions/sort.rs,actions/mp3_metadata.rs, actions/{plugin.rs},tools/ffmpeg.rs,tools/mp3_metadata.rs)
- id3,ffmpeg will be called through an interface and not directly so we can change things later and not depend too much on them API wise. This is where we can test stuff for different ffmpeg versions(the API passes an ffmpeg path as the executable path and the app is responsible for providing it). id3 can either be done through the rust library or the cli tool for id3 whatever it is called).

`RunContext(root_dir:Dir,dst_dir:Dir,ffmpeg_exec:Path,enabled_options_json:SerdeJsonObject)` could also be just a json object with a validity check.
