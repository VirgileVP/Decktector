# Changelog

Notable changes to Decktector, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Releases before 1.3.0 are
listed on the [Releases page](https://github.com/VirgileVP/Decktector/releases).

Each section is published as is as the GitHub release notes for its tag, followed by
the downloads table from `.github/release-footer.md` — so write it for people who use
the app. Note changes under `[Unreleased]` as they land, then rename that heading to
the new version and date in the `chore(release)` commit; the `Build` workflow refuses a
`v*` tag whose version has no section here.

## [Unreleased]

### Added

- **BPM output** — a new Settings tab sends the decks' BPM to lighting and video
  software, from the tempo master or from a deck you pick. Three outputs, each off by
  default and independent of the others:
  - **OSC** — the BPM, the beats and the bar start, or messages of your own, to as many
    receivers as you need.
  - **Ableton Link** — Decktector leads the tempo and the bar of the Link apps on the
    network. Nothing to set up beyond switching it on.
  - **grandMA2** — sets Speed Masters 3.1 to 3.16 over Telnet. Telnet sends the password
    unencrypted, so use a dedicated grandMA2 user.
- **Update BPM on grandMA2** — a button in the grandMA2 settings sends the Master's last
  BPM to the console again, when no deck is playing or on air.
- **Waveform overview settings** — in Interface, the whole-track waveform gets its own
  height (30 to 120 px), the detail waveform's colors and mirrored or half display, so peaks and breaks
  are easier to spot.
- **Named screens in the remote view** — give the lighting desk's computer, or any other
  that comes back, a name and a code of your choice or a random one. Its link stays the same
  from one start to the next, and Decktector keeps its display settings, even if it opens
  the link in another browser or at another address. The guest link keeps its random token.
- **Download folder** — in Interface, choose where downloaded tracks are saved. Until then
  they still go to Downloads/Decktector.
- The remote view shows Decktector's icon in the browser tab.

### Fixed

- The remote view shows the lineup set in the app, notes included, and follows every edit.
  It used to show each browser's own copy, which never changed.
- The remote view shows the header logo set in the app, and follows every change.
- Several computers can run Decktector on the same network: each takes its own number, 7
  then 8 and up, where both used to keep 7. The Devices tab tells this computer from the
  others. A computer on an older version keeps 7 and the updated one moves.

## [1.6.0] - 2026-11-15

Your own logo in the header, rekordbox's phrases as the track structure and pop-out
panels in the remote view — plus a round of timecode fixes: a steady position on
players older than the CDJ-3000, LTC at the right speed, and output that stops when the
deck does.

### Added

- **Pinky theme** — hot neon pink on a deep magenta background, in Settings →
  Theme.
- **Your own header logo** — Settings → Interface → Logo swaps the NEON logo at the
  top left for your own image (PNG, JPEG, WebP, GIF or SVG, up to 512 KB).
- **Detachable panels in the remote view** — the pop-out buttons now work in the
  browser too: a deck, the clock, the timecode or the header block opens in its own
  browser window, with the zoom and display controls of a desktop panel window.
- **Rekordbox phrases** — a track rekordbox has run its phrase analysis on now shows
  those phrases as its structure, under rekordbox's own names (_Intro_, _Verse 2_,
  _Up 3_, _Chorus_…), instead of a structure guessed from the waveform. Tracks without
  phrase analysis keep the guessed structure, still marked as a guess.
- **Cues over the dbserver fallback** — a track read over the dbserver route, rather
  than straight off the player's media, now shows its hot cues, memory cues and loops.
  Their colours and comments still come from the media route only.
- **Bigger on-air decks** — a new _Enlarge decks that are on air_ setting (Interface tab,
  off by default) gives the live decks twice the height of the idle ones in the stacked
  view, so the track playing out is the biggest thing on screen.

### Fixed

- macOS no longer reports a downloaded Decktector as _damaged_: the app is now signed,
  so the first launch can be allowed from System Settings → Privacy & Security →
  _Open Anyway_. It is still not notarized by Apple, so that one-time step remains.
- The Linux AppImage starts on any distribution with glibc 2.35 or newer — Ubuntu
  22.04, Linux Mint 21, Debian 12 and later — instead of quitting with a
  `GLIBC_2.43' not found` error.
- A player's empty answer — no cues, or no beat grid for an unanalysed track — no longer
  holds up the track's metadata for five seconds.
- Timecode no longer steps backwards several frames at a time on players older than
  the CDJ-3000: their position now runs smoothly from one beat to the next instead of
  falling back to the start of the beat a few times per beat. The deck's time display
  runs smoother too.
- LTC output no longer repeats and skips frames several times a second.
- LTC output keeps the right speed on a 44.1 kHz or 88.2 kHz sound card. It used to run
  2% fast at 30 fps and 4.4% fast at 24 fps, close enough to 25 fps to confuse a
  receiver.
- Timecode stops when the source deck is paused or cued, instead of streaming the same
  frame over and over as if the deck were still playing. LTC goes silent. Art-Net and
  MTC send the paused position once, and again if it moves (a jump to the cue point,
  say) — MTC as a Full Frame message, the standard way to locate a receiver. The header
  clock keeps showing the paused position, without its glow, and resumes on play.
- The timecode clock in the header only runs while timecode actually goes out. It
  shows dashes when the chosen network interface, MIDI port or audio device can't be
  used, or the audio device was unplugged.
- Art-Net timecode is broadcast on the chosen network interface's own subnet (for
  example `2.255.255.255`), as the Art-Net spec asks, instead of `255.255.255.255`.
  On a machine with several networks — Wi-Fi plus a lighting network — it goes out on
  the one picked in settings, rather than wherever the system sends a general broadcast.

## [1.5.1] - 2026-10-22

Decktector now tells you when a new version is out, and the decks get a few booth
comforts: a look-ahead waveform, an end-of-track warning and keyboard shortcuts.

### Added

- **New version notice** — at launch, Decktector checks GitHub for a newer release and
  offers a link to download it. _Later_ hides the notice until the next release, and
  Settings › About always shows when an update is available.
- **Waveform playhead position** — a new _Waveform playhead_ setting in Interface moves
  the detail waveform's playhead to the left, so most of the width shows what is coming
  up instead of what has already played.
- **End-of-track warning** — in the last 30 seconds of a track, the deck's time turns
  red and blinks, like on a CDJ.
- **Keyboard shortcuts** — F11 toggles fullscreen (in panel windows too), and Ctrl+,
  (Cmd+, on macOS) opens the settings.
- **Reset all settings** — a button at the bottom of Interface puts every setting back
  to its default, after a confirmation. The lineup is kept.
- The About tab shows which version of Decktector is running.

### Changed

- The Timecode settings now say up front that timecode output is still in development.
- The _Neon_ theme is now called _Original_.
- _Dim decks that are off air_ fades idle decks much further, cue list and track
  structure included, so the live deck stands out more clearly.

## [1.5.0] - 2026-10-16

A steadier booth companion: decks keep updating through cable swaps, sleep and stick
changes, and panel windows reopen where you left them.

### Highlights

- **Welcome notice** — on first launch, Decktector tells you it is free, open-source
  (GPL-3.0) and independent from Pioneer DJ / AlphaTheta, with links to report bugs and
  contribute on GitHub.
- **About tab in Settings** — the same notice and links stay one click away after
  dismissing it.

### Fixed

- Pop-out panel windows reopen at the position and size they were saved with, instead
  of their default bounds.
- Closing or docking back a panel window no longer stops the decks updating until
  the app is restarted.
- A USB stick swapped into the same slot no longer shows the previous stick's
  tracks — title, waveform and play-history line — for up to two minutes.
- When a deck's status stops arriving, its waveform and the timecode output hold
  still after a second and a half instead of running on as if it were still playing.
- Decks resume updating on their own after the network cable is unplugged and
  plugged back, or the computer wakes from sleep, instead of needing a restart.
- A file played straight from the browser without rekordbox analysis, or a CD
  track, no longer shows an unrelated rekordbox track's title and waveform.
- A deck loading a track with the same rekordbox number as the one it showed, but
  off another stick or player, now shows the new track instead of keeping the old one.
- The network listeners restart on their own if one of them fails, instead of
  leaving the decks frozen until the app is restarted.
- A deck no longer keeps showing its previous track after the app falls behind a
  burst of player updates: the window catches up from the current state instead.
- A player answering a track lookup with a corrupt item count can no longer crash
  the app.

## [1.4.0] - 2026-10-09

Panel windows you can tailor, and a lineup ready for the booth.

### Highlights

- **Per-window display options** — each panel window now chooses what it shows from its own display options, saved with the window and restored after a restart. Deck windows offer the same _Simple view_ / _Full_ presets and toggles as the Deck view settings, with a _Match main window_ button to copy those settings back. The Time window keeps its clock / timecode / lineup choice across restarts.
- **Lineup in the Time window** — a progress bar shows how far the current set has played, and each Time window picks between the whole lineup and the previous / current / next sets.
- **Artist notes** — each set can carry an optional note for the booth, shown only in the Time window (it can be hidden from that window's display options).
- **Lineup import / export** — prepare a night on one machine and play it on another: the lineup (sets, doors opening, end of the night) is saved as a file and validated on import, with a confirmation before it replaces an existing lineup.

### Fixes

- Changes no longer bounce endlessly between two open windows, which made the whole UI flicker.
- The lineup stays in sync across windows: the Time window follows edits made in the main window's settings without being reopened.
- With waveforms hidden, the cue list or track structure now stretches over the empty deck body.

## [1.3.0] - 2026-10-07

First public-facing release of **Decktector** — the real-time visualizer for Pioneer Pro DJ Link decks (CDJ/XDJ).

### Highlights

- **New name and identity** — the app is now Decktector, with a new logo, app icon and bundled Geist / Geist Mono typefaces.
- **On-air source** — choose how the on-air deck is picked, with a playback fallback; timecode output can optionally follow the on-air deck.
- **Smarter device discovery** — players are keyed by MAC address, device number conflicts are flagged, and the Pro DJ Link network interface can be pinned in settings.
- **Layouts** — new 3-column grid view, per-deck labels, inline deck view toggles and simplified presets.
- **Windows** — the installer embeds the WebView2 runtime (works fully offline, no admin rights), and adapter MAC detection is fixed.

### License

Decktector is now licensed under **GPL-3.0-or-later**.
