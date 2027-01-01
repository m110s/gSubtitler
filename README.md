<p align="center">
  <img src="resources/icons/scalable/apps/io.github.m110s.gSubtitler.svg" width="128" alt="gSubtitler icon">
</p>

<h1 align="center">gSubtitler</h1>

<p align="center">A subtitle editor for the GNOME desktop and Windows — Rust, GTK4 and libadwaita (GPUI Kit on Windows), with mpv for video.</p>

gSubtitler plays the video next to the subtitle list, finds the right timing from the speech in the
audio, checks the subtitles against common quality rules and downloads subtitles from Titlovi.com
and OpenSubtitles.

![A movie with its subtitles after automatic sync: the map of the film and the waveform with detected speech under the video, and a colored mark on each subtitle for how well it matches the speech](data/screenshots/main.png)

## Features

- **Two window layouts** (*Preferences › General › Window Layout*) — *Classic*, with the video in the
  center, and *Compact*, with the subtitles in the center and the video at the side, which also fits a
  much narrower window; there the video can be enlarged (F9 or a double click) and made small again (Esc).
- **Start page** — drop a video, a subtitle or both anywhere in the window; when one of them is missing,
  likely files from the same folder are offered.
- **Video playback** with mpv and hardware decoding (VA-API, NVIDIA), seek preview thumbnails,
  audio and subtitle track selection.
- **Subtitle editing** — SRT, ASS, SSA, VTT and MicroDVD (SUB); *Save As* converts between them.
  Encoding detection among the encodings you list (by default UTF-8, Windows-1250, Windows-1251
  and ISO-8859-2), with the original encoding and line endings kept on save.
- **Audio waveform and speech detection** (Silero VAD, optional RNNoise denoising); a colored mark
  on each subtitle shows how well the text around it matches the speech.
- **Automatic sync** from the speech in the audio — the shift is found as soon as a video and a subtitle
  are open (or it tells that no sync is needed), and *Apply Sync* applies the best of three results or
  the one you choose. A video that was open before does not have to be analyzed again:
  - *Offset* — the whole subtitle is early or late by the same amount;
  - *Offset + FPS* — subtitles made for a different frame rate (e.g. 25 fps vs 23.976 fps);
  - *Piecewise* — subtitles that drift at ad breaks or cuts (e.g. HDTV subtitles on a WEB release).
- **Film map** — the whole video at a glance: green where the text fits the speech, red where it does
  not, with six spots to play and check.
- **Manual sync** — shift all lines in steps of 0.1 or 1 second, or drag one line
  on the waveform to where it is spoken to move everything, two or more to fix a drift.
- **Undo and redo** for every change: sync, quality fixes, edited and deleted lines.
- **Quality checks** with one-click fixes (one by one or all at once): overlaps and gaps shorter than 80 ms, characters per line,
  more than two lines, minimum and maximum duration. Rebalancing keeps dialogue lines together.
- **Subtitle search and download**:
  - **Titlovi.com** — season packs first, then single episodes; ZIP, RAR and 7z archives with a
    picker for episodes and Latin/Cyrillic variants;
  - **OpenSubtitles** — search by title, season and episode plus the file hash; exact matches,
    human translations and the same release source as the video come first.
- **Batch rename** of downloaded subtitles to the names of the episode video files; the open video, its
  sync and unsaved changes stay.
- **Your languages and encodings** — *Preferences › Languages* holds ordered lists of subtitle
  languages (any ISO 639 language or BCP 47 tag) and encodings; the order decides the search,
  the sorting of results and the encoding detection.
- **Keyboard shortcuts** for the menu and the player (Space, arrows to seek, A / S for tracks);
  *Keyboard Shortcuts* (Ctrl+?) lists them all.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="data/screenshots/compact.png" alt="The Compact layout"><br><sub><b>Compact layout</b> — subtitles in the center, video at the side, in the narrowest window.</sub></td>
    <td width="50%"><img src="data/screenshots/compact-video.png" alt="The Compact layout with the video enlarged"><br><sub><b>Enlarged video</b> — the same window while a spot is checked.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/quality-check.png" alt="Quality check"><br><sub><b>Quality check</b> — the lines with errors, fixed one by one or all at once.</sub></td>
    <td width="50%"><img src="data/screenshots/compact-dark.png" alt="The Compact layout in the dark style"><br><sub><b>Dark style</b> — follows the system or your choice.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/start.png" alt="The start page"><br><sub><b>Start page</b> — one place for a video, a subtitle or both.</sub></td>
    <td width="50%"><img src="data/screenshots/preferences.png" alt="Preferences"><br><sub><b>Preferences</b> — the two layouts, and the style of the app.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="data/screenshots/auto-sync.png" alt="Automatic sync results in the Classic layout"><br><sub><b>Automatic sync</b> — the shift found from the speech, before it is applied (Classic layout).</sub></td>
    <td width="50%"><img src="data/screenshots/main-dark.png" alt="The Classic layout in the dark style"><br><sub><b>Classic layout</b> — in the dark style.</sub></td>
  </tr>
</table>

## Accounts for subtitle search

- **Titlovi.com**: a free account; enter the username and password in *Preferences › Subtitles*.
- **OpenSubtitles**: a free API key — register at
  [opensubtitles.com](https://www.opensubtitles.com/en/consumers), create an API consumer
  (*Under dev* is enough) and paste the key in *Preferences › Subtitles*.

## Install (Flatpak)

A Flatpak bundle from the [Releases](https://github.com/m110s/gSubtitler/releases) page. It includes
mpv, FFmpeg, ONNX Runtime and 7-Zip; the GNOME 50 runtime comes from [Flathub](https://flathub.org).

1. Flatpak with the Flathub repository — already there on most distributions; if not, see
   [flathub.org/setup](https://flathub.org/setup) or add Flathub with:
   `flatpak remote-add --if-not-exists --user flathub https://dl.flathub.org/repo/flathub.flatpakrepo`
2. Download `gsubtitler.flatpak` from the [latest release](https://github.com/m110s/gSubtitler/releases/latest).
3. Install it (the GNOME runtime is downloaded from Flathub the first time):
   `flatpak install --user gsubtitler.flatpak`
4. Start *gSubtitler* from the app menu, or with `flatpak run io.github.m110s.gSubtitler`.

A newer version is installed the same way, over the old one. Remove: `flatpak uninstall --user io.github.m110s.gSubtitler`

Build the bundle yourself: `./flatpak/build.sh` (add `--install` to install it).

## Install (Windows)

From the [latest release](https://github.com/m110s/gSubtitler/releases/latest) (Windows 10 / 11, 64-bit):

- `gSubtitler-<version>-setup.exe` — installer; installs for the current user without
  administrator rights (or for all users) and can add gSubtitler to "Open with" for subtitles
  and videos.
- `gSubtitler-<version>-portable.zip` — the same files as a folder; unpack it and run
  `gsubtitler.exe`.

Both include mpv, FFmpeg and 7-Zip; nothing else needs to be installed. The Windows version
has a native Windows look (built with GPUI Kit), see [windows/README.md](windows/README.md).
Not there yet: the Compact layout, the start page, the film map, undo and redo, *Fix All*, sync
that is found on its own (there it is *Analyze Audio*, *Find* and *Apply*), and seek bar thumbnails.

## Building from source

Requirements: GTK 4.18+, libadwaita 1.8+, libmpv, FFmpeg and Rust. Optional: `ffmpegthumbnailer`
(seek preview thumbnails) and 7-Zip (`7zz` or `7z`, for RAR and 7z subtitle archives).

On Arch Linux:

```
sudo pacman -S --needed rust gtk4 libadwaita mpv ffmpeg ffmpegthumbnailer 7zip
```

Run without installing: `cargo run --release` · tests: `cargo test`

Install system-wide into `/usr/local`: `./install.sh` (asks for sudo itself) · for the current user into `~/.local`: `./install.sh --user` · remove: the same command with `--uninstall`

## Status

A personal project, **vibe-coded with [Claude](https://claude.ai)**.

Developed and tested on Arch Linux, mostly with Serbian and Croatian subtitles. It works for the
author's everyday use; expect rough edges elsewhere.

## Credits

The video in the screenshots is *Tears of Steel* (© Blender Foundation — mango.blender.org, CC BY 3.0),
with its official English subtitles.

## License

GPL-3.0-or-later — see [LICENSE](LICENSE).
