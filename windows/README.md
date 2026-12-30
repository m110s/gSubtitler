# gSubtitler for Windows

The same app as the GTK/libadwaita version, with a [GPUI Kit](https://gpui-kit.com) UI and
the video in libmpv. All logic that is not UI comes from `../crates/gsubtitler-core`, which
the Linux version also uses: subtitle parsing and encodings, QC checks and fixes, audio
analysis (FFmpeg + Silero VAD), auto sync, Titlovi.com and OpenSubtitles, settings and
recent files.

## Install

GitHub Actions builds the app on every push to `windows-gui` / `master`
(Actions › Windows build › Artifacts):

- `gSubtitler-<version>-<commit>-setup` — installer. It installs for the current user
  without administrator rights (or for all users), adds a Start menu entry, an
  uninstaller and (optional) adds gSubtitler to "Open with" for subtitles and videos
  (never as the default app).
- `gSubtitler-<version>-<commit>-portable` — the same files as a folder; run
  `gsubtitler.exe` from it.

Both carry what the app needs in `bin\`: `libmpv-2.dll` (video), `ffmpeg.exe` and
`ffprobe.exe` (audio analysis), `7z.exe` + `7z.dll` (RAR / 7z subtitle archives), with the
licenses in `licenses\`. Nothing else needs to be installed. Settings and recent files are
kept in `%APPDATA%\gsubtitler` (the same files as on Linux) and stay after uninstalling.

## Build

Requirements: Rust (MSVC toolchain) and Visual Studio Build Tools with the C++ workload
and the Windows SDK. At run time the app looks for libmpv, FFmpeg and 7-Zip in `bin\` next
to `gsubtitler.exe`, then next to it, then in the usual install folders and `PATH`.

```powershell
cd windows
cargo run                 # debug, with a console for the log
cargo build --release     # target\release\gsubtitler.exe, no console
```

The installer: put `gsubtitler.exe`, `bin\` and `licenses\` in one folder and run
[Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`iscc /DAppVersion=1.1.7 /DStageDir=<folder> windows\installer\gsubtitler.iss`),
or see `.github/workflows/windows.yml`. The exe carries the icon and version info (`build.rs`).

This folder is its own Cargo workspace with its own `Cargo.lock`, so the GPUI stack stays
out of the Linux and Flatpak build. It also builds and runs on Linux (for development:
libmpv from the system, an offscreen EGL context; the icons need the Segoe Fluent Icons
font).

### How the video works

On Windows mpv draws by itself (Direct3D 11, frames stay on the GPU) into a child window
that sits under the interface, at the place of the video area (`src/mpv/window.rs`). GPUI
draws above it, which takes one changed line in its renderer (`vendor/README.md`), and
leaves the video area empty (`mpv::background`). When playback is too slow for the computer,
mpv's `fast` profile takes over (`src/mpv/smoothness.rs`).

The older way, used on Linux and with `GSUB_VIDEO_BACKEND=d3d11|opengl|sw`: mpv's render API
draws into an offscreen target on a thread of its own, each frame is read back and handed to
GPUI as an image. mpv wake-ups go through a channel to the GPUI main thread; the app redraws
at ~30 Hz only while playing.

## Testing

- `gsubtitler.exe <video or subtitle>` opens it (a second start passes the file to the
  running window).
- `GSUB_VIDEO`, `GSUB_SUBTITLE` — open these at start; `GSUB_THEME=dark|light` overrides
  the theme; `GSUB_PREFS=0…10|add` opens Settings on that page.

## Status

- [x] Three panels like on Linux: sidebar (Sync / Subs / QC), video with seek bar, transport
      and waveform, subtitle list with the QC filter
- [x] libmpv video (D3D11VA / NVDEC hardware decoding), audio and subtitle tracks, volume
      (scroll), stats overlay
- [x] Subtitle list: select, double click = seek, right-click menu (Set to Video, Edit,
      Delete), F2 / Delete / ↑ / ↓, VAD alignment colors, sync points
- [x] Audio analysis (centre channel, Silero VAD), waveform with VAD segments and subtitle
      blocks, drag to adjust
- [x] Auto sync (Offset / Offset + FPS / Piecewise, left-out lines dialog), manual sync points
- [x] QC checks and fixes, QC badge and filter
- [x] Titlovi.com and OpenSubtitles search and download, ZIP / RAR picker
- [x] Save (SRT in place), Save As (format, encoding, line ending), Recent, Logs
- [x] Settings (Ctrl+,): a page of the window with navigation and search, the same options as
      Preferences on Linux in more groups; keyboard shortcuts and About are pages in it
- [x] Rename Subtitle Files panel (shared matching with Linux), Logs and Rename as one
      sliding panel on the right
- [ ] Seek bar thumbnails
- [ ] A / S keys for the track menus
