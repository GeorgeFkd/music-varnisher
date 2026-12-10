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

Actions have a description for what they do. Checks have a description too. Checks produce a message per folder(either an error or a success string). Actions the same thing. Actions and checks are the same thing but checks are not allowed to create new files/modify existing ones. Checks run before actions. Both can be run with a folder passed as an argument and other arguments(to auto draw the UI might be difficult). Checks ideally dont receive arguments. Also actions should have a text for the button/ui element that will be presented. Also probably both can have a progress bar/thing in case the operation is slow(network stuff etc. etc.). They will be running one after another except if a good feature needs us to implement it in another way.

There will be a RunContext that holds settings for each folder, if they have an override or not, the folders for which things will be run, the output folder and all other settings relating to the current run(for persistent stuff it will be for another class).

Actions and checks can be really simply tested it is not even that hard just examples that work as expected. The only util i need is sth that writes mp3 files in the way i want it to.

Rust + gpui (dont want to write C++ again).

ffmpeg will not be bundled, users should have ffmpeg installed and I can only check that the binary exists(AppImages have a weird quirk with LD_LIBRARY_PATH that i should handle properly). Also i should be checking with which ffmpeg versions my commands will be able to run(i hope in CI I can install different versions of ffmpeg).

Interfaces/Modules

- CLI (just receives a json most likely, same as the GUI actually receives in the backend)
- GUI (can receive a json if needed/wanted by the user and it pre-fills everything and the user can then edit it and re-export it again)
- Backend(lib.rs for the API and the common stuff{RunContext},actions/lib.rs, actions/lyrics.rs,actions/sort.rs,actions/mp3_metadata.rs, actions/{plugin.rs},tools/ffmpeg.rs,tools/mp3_metadata.rs)
- id3,ffmpeg will be called through an interface and not directly so we can change things later and not depend too much on them API wise. This is where we can test stuff for different ffmpeg versions(the API passes an ffmpeg path as the executable path and the app is responsible for providing it). id3 can either be done through the rust library or the cli tool for id3 whatever it is called).

The checks can probably have a similar interface but im not sure if we even need them.

`RunContext(root_dir:Dir,dst_dir:Dir,ffmpeg_exec:Path,enabled_options_json:SerdeJsonObject)` could also be just a json object with a validity check.
