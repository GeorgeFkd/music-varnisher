(AI written I will soon review them and make them less verbose)

# Releasing

GitHub builds the app for Linux, macOS and Windows with
`.github/workflows/release.yml`.

| System  | File                                  | CPU                   |
| ------- | ------------------------------------- | --------------------- |
| Linux   | `MusicVarnisher_<version>_amd64.AppImage` | x86_64            |
| macOS   | `Music Varnisher_<version>_aarch64.dmg`   | Apple Silicon     |
| Windows | `Music Varnisher_<version>_x64-setup.exe` | x86_64            |

## Making a release

1. Set the new version in `src-tauri/tauri.conf.json` (`"version"`). Keeping
   `src-tauri/Cargo.toml` the same is tidier, but only the first one counts.
2. Commit it, then tag and push the tag:

   ```bash
   git tag v0.2.0
   git push origin master v0.2.0
   ```

3. The workflow tests, builds the three files, and creates a **draft** release
   with them. A tag that doesn't match the version stops it before building.
4. Check the draft on the Releases page, edit the notes, and publish it.

To only try the builds, without a release: Actions → Release → *Run workflow*.
The files are then under the run's artifacts for 3 days.

## Building on your own computer

```bash
npm ci --prefix app
app/node_modules/.bin/tauri build
```

Run it from the root of the repository. The files end up in
`target/release/bundle/`. Each system builds only its own files.

## Unsigned builds

The builds are not signed with a paid certificate, so:

- **macOS** says the app is from an unidentified developer. Right-click the app
  → *Open* the first time, or allow it under System Settings → Privacy &
  Security. (It is signed ad hoc, so it is not reported as damaged.)
- **Windows** SmartScreen warns about an unknown publisher: *More info* → *Run
  anyway*.
- **Linux** needs the AppImage to be executable: `chmod +x MusicVarnisher_*.AppImage`.

## More CPU architectures later

Add a line to the `matrix` of the `build` job in the workflow, for example
with `ubuntu-22.04-arm` or `windows-11-arm` for ARM. For Intel Macs, the Mac
runner can build with `--target x86_64-apple-darwin`, or `--target
universal-apple-darwin` for one file for both kinds of Mac (about twice the
size). Each one adds an installer of about the same size to every release.
