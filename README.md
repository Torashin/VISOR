# VISOR

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D4.svg)](#requirements)
[![Rust](https://img.shields.io/badge/rust-2024%20edition-CE422B.svg)](Cargo.toml)

> **This is a fork.** It is based on [VISOR by SirjohnQC](https://github.com/SirjohnQC/VISOR).
> The original idea, the design and most of the foundation are theirs, and
> the credit for them is theirs too. This fork adds features of its own
> (listed below). It may not keep up with changes made to the original, so
> for the creator's own version, see their repository.

## What this version adds

This version of VISOR has the following features:

- **Person detection.** A built-in person detector (YOLOX-Nano on Windows ML,
  no extra download) wakes the screen and keeps it on when you are at the
  desk but your face is out of view, for example while you stand.
- **Choice of detector.** Faces only, people only, or both (faces decide and
  the person detector only logs, so you can compare them).
- **Brief camera wakes.** VISOR can return the screen to its previous state
  if a sighting wakes it and nobody stays. Set this on or off under Timing.
- **Live tuning on the preview.** Labelled boxes around each person, live
  readouts, and controls for each detection rule that save as you let go.
- **Camera recovery.** A dropped camera stream is restarted at once, a slow
  start is not mistaken for a fault, and a failed camera is retried after
  30 s, 1 min and 2 min, then every 5 min. This copes with a webcam plugged
  into the monitor's USB hub, which drops out as the monitor sleeps and wakes.
- **Wake from standby.** A camera sighting can wake a monitor put to sleep by
  VISOR or by Windows. VISOR checks for a fresh display-on report from Windows
  and retries if the monitor falls back asleep.
- **Motion-triggered checks.** Movement in the camera picture triggers a
  presence check at once, so VISOR reacts sooner when you arrive and checks
  less often while nothing moves.
- **Speaker standby.** VISOR can try to put a compatible network speaker in
  standby after the monitor has slept and nothing has played for a set time.
- **A softer greeting chime.** Two short notes that fade out cleanly and are
  not cut off on Bluetooth speakers.
- **Settings in the window.** Almost every option can be set in the tuning
  window, including the speaker's IP address. The window reacts to clicks
  and drags at once and shows a 10 fps preview.
- **Start with Windows.** A tick in the tray menu, which Windows' Startup
  settings also list.
- **One copy at a time.** Starting VISOR again opens the running copy's
  window instead.
- **Click the tray icon** to open the tuning window.
- **An app icon and version info**, shown in Explorer, Task Manager and the
  Startup list.
- **Portable mode.** Config and logs can live beside the exe, for example
  on a USB stick.
- **A packaging script** that builds a release zip.

## About VISOR

VISOR is a lightweight Windows background application that uses your webcam
to decide whether you are physically at the computer, then dims and
eventually powers down the display when you are not — the way an ASUS OLED
proximity sensor behaves, but ambient and requiring no ritual. Walk away and
the panel fades and then goes dark; come back and it is already on. With
the person detector on, it can wake as you step up to the desk, before you
have sat down.

VISOR processes camera frames and checks audio activity on the PC.

## Requirements

| | |
|---|---|
| **OS** | Windows 10 or 11 (uses WinRT face analysis, Windows ML, Direct2D and DDC/CI) |
| **Toolchain** | Rust stable, 2024 edition — `rustup` default toolchain is enough |
| **Camera** | Any webcam Windows exposes through Media Foundation |
| **Monitor** | Optional. A DDC/CI-capable monitor gets real backlight dimming; anything else falls back to a black overlay window automatically |

VISOR is Windows-only by construction, not by omission — presence, display
control and the tray all sit directly on Win32 and WinRT.

## Build and run

Put the WinLibs C/C++ tools, CMake, and Ninja on `PATH` to build the bundled
JPEG XL encoder and the Windows resources.

```
git clone https://github.com/Torashin/VISOR.git
cd VISOR
$env:CMAKE_GENERATOR = "Ninja"
cargo build --release
```

The binary lands at `target/release/visor.exe`. Run it and nothing visible
happens except a tray icon — that is correct. See **Your first run** below for
what to check before you trust it to dim on you.

To run the tests, none of which need hardware:

```
cargo test --lib
```

Code comments and this README cite the original design spec as "spec §x.y".
That spec is in the upstream repository,
[SirjohnQC/VISOR](https://github.com/SirjohnQC/VISOR), under
`docs/superpowers/specs/`; this fork does not include it.

## Install, run, start with Windows, uninstall

VISOR is one file, `visor.exe`, with nothing to install. It needs no admin
rights and no runtime DLLs; the person-detection model is built in.

**Install.** Put `visor.exe` in any folder you like, for example
`%LOCALAPPDATA%\Programs\VISOR`. A release zip from `scripts/package.ps1` (see
below) holds the exe, this README and the licences.

**Run.** Double-click `visor.exe`. A tray icon appears and nothing else, which
is correct. Only one VISOR runs per Windows session: starting it again opens
the running copy's tuning window instead. Click the tray icon to open the
tuning window too; right-click it for the menu.

Double-click a time below the timeline to type a value. Use `2m30s`, or enter
`150` for 150 seconds. The editor rounds to the nearest second. Press Enter
to save or Esc to cancel.

**Start with Windows.** Tick **Start with Windows** in the tray menu. VISOR
adds a `VISOR` value under
`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` pointing
at the exe where it is now. The tick shows what Windows actually has, and
Settings > Apps > Startup lists it too, where you can also turn it off. If
you move `visor.exe`, start it once from its new place and it updates the
entry. Another copy started by hand (a fresh build, say) does not take the
entry over while the registered one still exists. It is off by default.

**Portable mode.** Config and logs normally live in `%APPDATA%\VISOR`. If a
file named `visor.portable` (it can be empty) or a `config.toml` sits next to
`visor.exe`, VISOR keeps its config and logs in that folder instead, so the
whole thing can live on a USB stick.

**Uninstall.**

1. Untick **Start with Windows** in the tray menu (or delete the `VISOR`
   value from the Run key above).
2. Choose **Quit**.
3. Delete `visor.exe`, and `%APPDATA%\VISOR` (or, in portable mode, the
   folder it ran from).

**Packaging a release.** `powershell -ExecutionPolicy Bypass -File
scripts/package.ps1` builds the release exe, checks it carries its icon and
version, and writes `dist/VISOR-<version>/` and `dist/VISOR-<version>.zip`.
The version comes from `Cargo.toml`. The icon and version are embedded by
`build.rs` with `windres`, which comes with the WinLibs toolchain; without
it the build still works but the exe has no icon.

## How `Deep` powers the monitor off

At `deep_after` (15 minutes by default) VISOR puts the display into
**Windows standby**: the same `SC_MONITORPOWER` mechanism Windows' own
"Turn off my screen after…" setting uses. Windows stops sending a picture and
the monitor goes to sleep. The black overlay stays underneath, so a panel that
wakes on its own shows black, not the desktop.

To wake it, VISOR sends a mouse move of zero distance: the pointer does not
move, but Windows counts it as input and turns the display on. VISOR then waits
for Windows to report the display on (`GUID_CONSOLE_DISPLAY_STATE`), and sends
the move again every 3 seconds until it does, for up to a minute. The wake is
held until at least 3 seconds after the power-down, so a monitor still going
to sleep does not miss it, and only a report that arrives after the wake
counts. For 30 seconds after a confirmed wake, a monitor that falls back
asleep is woken again. VISOR does not count its own move as you touching the
mouse. Real input always works too:
Windows wakes the display for it whatever VISOR is doing.

Why not DDC/CI power-off, which VISOR used to send? On the monitor this was
tested on, a DDC power-off left the panel deaf to DDC: no wake command reached
it, and only its power button brought it back. Sending DDC to that monitor
while it was in standby hung it until it was unplugged. So VISOR sends no DDC
while the panel is powered down or waking. VISOR restores any brightness it
changed while the black overlay is up, then gives the monitor 15 seconds
before a later standby request. If it cannot verify the restore, or the
brightness command was too recent, `Deep` keeps the black overlay up and
leaves the monitor awake. A rescan carries a pending restore forward for the
same physical monitor. If Windows cannot identify that monitor, VISOR keeps
using the overlay until it can verify the restore or VISOR restarts.

If the webcam is plugged into the monitor's USB ports it can blink out while
the monitor sleeps or wakes. In `Deep`, for 10 seconds after waking from it,
and while the display is still settling after VISOR powered it down or woke
it, a missing camera is not counted as a camera failure. After that, a camera
that had been delivering frames and stops is closed and reopened once before
anything counts.

`[display] strategy` chooses how `Deep` powers off:

| `strategy` | `Deep` does |
|---|---|
| `"auto"` (default) | Windows standby. With several monitors attached, the black overlay instead, because standby blanks every display. |
| `"broadcast"` | Windows standby, even with several monitors attached. |
| `"overlay"` | Never powers off; the black overlay, as in `Away`. |
| `"ddc"` | DDC/CI power-off (VCP `0xD6` = 4) and DDC power-on to wake. Only for a monitor you have checked wakes from it: run the `ddc_wake_diagnostic` hardware test at the desk. |

## Privacy

VISOR analyses camera frames in-process. With log detail set to **High**, it
saves the grayscale frame that triggered a camera wake from a blanked screen
or monitor standby as a JPEG XL (`.jxl`) in `wake-images` under `%APPDATA%\VISOR`
(beside `visor.exe` in portable mode).
The image shows the detector's boxes on the grayscale frame. Person labels show
confidence, how much of the frame the box fills, and whether it counted as being
at the desk. Face labels show the face's height as a percentage of the frame.
VISOR encodes the result at a JPEG-style quality of about 90. Open the files in
a viewer that supports JPEG XL.
VISOR deletes wake images after 48 hours while running and removes expired
images on startup, including older `.jpg` wake images.
High log detail also records the first keyboard or mouse action near each
input wake, with a short movement summary for mouse wakes. The log records
the key name or mouse action and movement size. These input wakes save no image.
Audio samples and camera frames stay on the PC. VISOR uses the network for
playback status and standby commands for an explicitly configured speaker on
the local network.

The camera also stays shut while you are using the machine: it opens only
after `idle_grace` seconds without keyboard or mouse, and closes the moment
you touch either. The camera's own hardware LED therefore tells the literal
truth about when VISOR is looking.

## The state ladder

| State | Camera | Display | Enters after (default) |
|---|---|---|---|
| `Active` | closed | full | input seen within the last `idle_grace` (30s) |
| `Watching` | open | full | input idle for `idle_grace` (30s), face still seen |
| `Dimmed` | open | dimmed to `dim_level`% of saved brightness | no face for `dim_after` (20s) |
| `Away` | open | black (pixels off, panel still powered) | no face for `away_after` (45s) |
| `Deep` | open | display in Windows standby | no face for `deep_after` (15m) |
| `Paused` | closed | full | you chose Pause from the tray menu |
| `Degraded` | closed | full | the camera stopped delivering frames, even after a restart |

With the defaults, standing up dims the panel at roughly 50 seconds after you
last moved the mouse, blacks it at roughly 75 seconds, and powers it down
after about 15 minutes. Any input — or, from a reduced state, a confirmed
face — restores to full brightness immediately; there is no walking back up
the ladder one rung at a time. `Degraded` shows a warning-coloured tray icon
and retries the camera after 30 seconds, 1 minute and 2 minutes, then every 5
minutes.

## Waking before you sit down

Standing in front of the desk puts your face above the top of a
monitor-mounted webcam's frame, so the face detector alone only wakes the
screen once you have sat down. The person detector sees a body instead of a
face, torso only if need be, and can keep the screen on while you stand at
the desk:

```toml
[presence]
detector = "person"          # "face" (default), "person", or "both" (faces decide, the person detector only logs)
person_min_area = 0.2        # share of the picture a person must fill to count as at the desk
confirm_wakes = true         # return to the previous display state if a camera wake goes unconfirmed
```

In **Settings → Timing**, the baseline intervals set how often VISOR checks
for presence. Motion can trigger an earlier check. Under **Waking**, set how
many consecutive sightings it takes to wake the screen. Turn **Go back to
sleep after a brief sighting** on to return to dim, black, or sleep when the
confirmation time expires without enough sightings to count as present. With
the switch off, the usual dim and sleep timers apply after a camera wake.

Earlier versions of this fork had a motion "arrival detector" (`body_wake`,
`body_min_area`, `body_probation`). It was removed: lighting changes, such as
a door opening or a lamp, woke the screen, and the person detector does the
same job without that. A config that still has those keys loads normally;
they are ignored and dropped on the next save. In face mode only a face (or
input) wakes the screen.

## A greeting when you come back

VISOR can play a short two-note chime when it sees you return to a monitor it
had powered off (`Deep`). Returning to a dimmed or black screen stays silent,
and so does coming back by touching the mouse — you know you are there.

In person mode a person at the desk counts as a face, so their wake is
greeted at once, the same as a face's.

```toml
[chime]
enabled = true
speaker = "Mu-so"        # part of the name in Settings > Sound; "" = default output
volume = 40              # 1-100, on top of the speaker's own volume
connect_timeout = "10s"  # how long to wait for a Bluetooth speaker to connect
cooldown = "5m"          # at most one greeting per this long
```

If the speaker is a **paired Bluetooth speaker that is not connected**, VISOR
asks Windows to connect it first, waits up to `connect_timeout`, then plays.
It leaves it connected afterwards. A speaker that is switched off or out of
range just logs a warning; the screen is never held up waiting for it.

Choose **Test chime** from the tray menu to hear it on the configured speaker.

### Speaker standby

Open **Settings** and click **More** until you reach **Display and sound**. Click
**Set IP address**, enter the speaker's IPv4 address, and press Enter. The
**Speaker standby after** setting then appears. To turn off standby, clear
the address and press Enter.

VISOR tries standby only when it recognises a supported speaker. The current
support check is for the first-generation Naim Mu-so.

In `%APPDATA%\VISOR\config.toml`, the address still uses the `mu_so_address` key.

```toml
[speaker_standby]
mu_so_address = "192.168.1.42"  # replace with your speaker's address
windows_output = "Desk Speaker" # part of its name in Settings > System > Sound
quiet_period = "5m"
```

The quiet period starts when the monitor enters standby. Playback on the
selected Windows output or reported by the speaker restarts the period. Waking
the display cancels it. VISOR waits for a known Windows output and a current
playback report from the speaker. An open Windows playback stream can defer
standby even during a silent passage. An analogue or optical input also defers
standby because the playback report cannot confirm silence on those inputs.
A black overlay alone leaves the speaker timer idle.
If the name matches nothing, the log lists every output device Windows knows
so you can copy the right one.

## Config and log

Both live in `%APPDATA%\VISOR\` (or beside `visor.exe` in portable mode; see
**Install, run, start with Windows, uninstall**):

- `%APPDATA%\VISOR\config.toml` — written with defaults the first time VISOR
  runs. Edit it, then choose **Reload config** from the tray menu (or trigger
  a display change / system resume — see below) to pick up the change without
  restarting.
- `%APPDATA%\VISOR\visor.log.YYYY-MM-DD` — the log, rotated daily, so look
  for today's date rather than a bare `visor.log`. Verbosity is controlled by
  `[log] level` in the config. **Normal** (`"info"`, the default) records
  state changes and wake sources. **High** (`"debug"`) adds camera probe
  details, wake images and the input details described above. **Warnings**
  and **Errors** log problems at their respective levels. Changes made in the
  tuning window take effect when saved.

A config that fails to parse or fails validation (for example
`dim_after >= away_after`, an out-of-range `dim_level`, or a non-positive
duration) falls back to the built-in defaults and logs the failure at `error`
— VISOR keeps running rather than refusing to start.

### Enabling `hold_awake_while_present`

Set, in `config.toml`:

```toml
[display]
hold_awake_while_present = true
```

When on, VISOR asserts `SetThreadExecutionState(ES_DISPLAY_REQUIRED)` for as
long as you are `Active` or `Watching`, making VISOR the single authority on
when the screen sleeps — which lets you set Windows' own screen-off timeout
very short as a safety net, since VISOR is what's actually deciding when the
panel goes dark.

**It defaults to off.** Presence detection has not yet been proven on real
hardware over long sessions, and a false "you're still here" would mean a
screen that never sleeps — exactly the wrong failure direction for a panel
VISOR exists to protect. Turn it on once you trust your own setup.

## Your first run

Start `visor.exe`. Nothing visible happens except a tray icon — that is
correct; VISOR does nothing at all while you are using the machine.

Open today's log and read the first three lines. They tell you everything
about how VISOR will behave on your hardware:

```
INFO visor: VISOR starting cfg=Config { ... }
INFO visor::actions: display target monitor=\\.\DISPLAY1 ddc=true brightness=true
INFO visor::ui::tray: tray icon created; VISOR is running
```

`ddc` and `brightness` are the ones that matter. See **How your monitor is
driven** below for what each combination means.

Then choose **Check camera** from the tray menu while sitting normally. That
is the one thing worth doing before you trust VISOR to dim on you, because a
camera that cannot see you fails silently and looks exactly like working
correctly until your screen goes dark in your face.

A sensible first session: leave the defaults, work as usual, and check the log
afterwards for `state` lines. If VISOR dimmed while you were sitting there,
`Check camera` will tell you why in one sentence.

## How your monitor is driven

VISOR picks a mechanism per operation, not per monitor, because the three
things it wants to do have different best answers (spec §6.1):

| Log line | Dimming |
|---|---|
| `ddc=true brightness=true` | real backlight dimming over DDC/CI |
| `ddc=true brightness=false` | black overlay at partial opacity |
| `ddc=false` | black overlay at partial opacity |

Powering off (`Deep`) does not depend on DDC; see **How `Deep` powers the
monitor off**.

`brightness=false` on a DDC-capable monitor almost always means **Windows HDR
is on** — Windows silently ignores DDC brightness writes while it is. VISOR
detects this by reading the value back after every write rather than trusting
the call, so it falls through to the overlay in the same tick and you never
see a missed dim.

Overlay dimming is not backlight dimming: it lays a partially transparent
black window over the screen. On an OLED that is nearly as good, since the
pixels themselves are what draw power and what burn in.

DDC/CI is probed when VISOR starts and again on every display change or
**Reload config**. It is occasionally flaky — a driver can refuse
`GetPhysicalMonitorsFromHMONITOR` for a while, particularly after a VISOR was
killed outright rather than quit — and a probe that fails means VISOR spends
that run in overlay mode. If the log says `ddc=false` on a monitor you know
speaks DDC/CI, **Reload config** re-probes without restarting.

`SC_MONITORPOWER` is a Windows-wide broadcast, so VISOR **refuses to use it
automatically when more than one monitor is attached** — it would blank all of
them. With several monitors, `Deep` degrades to the same black overlay as
`Away`. Set `strategy = "broadcast"` in `[display]` to override that if
blanking everything is what you want.

### The pointer on a black screen

While the overlay is *dimming* it is click-through: you may well still be at
the desk, and it must not eat your clicks. Once it goes fully black it stops
being click-through, because owning hit-testing is the only way to stop
Windows drawing a mouse pointer on top of an otherwise black screen — the
cursor is composited above every window, so no amount of painting can cover
it.

That means a fully black overlay does swallow mouse clicks. Moving the mouse
is itself what ends `Away`, so the window is gone within a tick (`away_sample`,
1s by default); the exposure is the first click of a return, and only if you
click without moving first.

## Checking that the camera can actually see you

Choose **Check camera** from the tray menu. VISOR samples ten frames over about
two seconds and puts the verdict in the tray tooltip (and the log), where it
stays for twelve seconds.

This exists because every way presence detection can fail looks identical from
the outside — a covered lens, a camera pointed at the ceiling, another app
holding the device, or simply sitting further away than `min_face_ratio`
allows all produce exactly one visible symptom: VISOR dims on you as though the
room were empty. The check tells the four apart:

| Verdict | Meaning |
|---|---|
| *Camera sees you* | A face was detected and clears `min_face_ratio`. |
| *Face seen but too small* | It can see you, but at a smaller share of the frame than `min_face_ratio` requires, so the state machine counts you as away. The message suggests a specific lower value to put in the config. |
| *Camera works, but no face was detected* | Frames are arriving; nothing that looks like a face is in them. Check the aim and the lighting. |
| *Camera unavailable* | No usable frame at all — covered, unplugged, in use by another app, or blocked by Windows camera privacy settings. |

Use it to tune `min_face_ratio` for how you actually sit: run it from your
normal working position, and if it reports *too small*, either move closer or
take the suggested value.

Checking from `Active` opens the camera only for the length of the check and
closes it again afterwards, so it does not weaken the rule that the lens stays
shut while you are present.

## Monitor requirements: DDC/CI

Dimming and true power-off go through DDC/CI (VCP feature codes over the
monitor's data channel) when the monitor supports it and confirms the write.
**DDC/CI must be enabled in the monitor's on-screen menu** — it ships off on
many panels. If it's off, or the monitor doesn't support it, or a DDC call
isn't confirmed, VISOR automatically falls back to a black overlay window
instead: pixels-off rather than true power-off. `Black` (the `Away` state)
always uses the overlay regardless of DDC support, since an overlay restores
instantly and never power-cycles the panel.

## HDR and brightness

A monitor with Windows HDR enabled will often silently ignore or misreport a
DDC brightness (VCP `0x10`) write. VISOR does not trust the write blindly: it
reads the brightness back immediately after setting it, and if the readback
doesn't confirm the new value, it treats that monitor as not
brightness-capable for this operation and falls through to the black-overlay
dim instead — in the same call, so you never see a missed dim. This is
re-evaluated on every dim, so toggling HDR off later (letting DDC brightness
work again) is picked up the next time VISOR dims, without a restart.

## Display changes and system resume

VISOR reacts to two Windows broadcasts:

- **`WM_DISPLAYCHANGE`** (a monitor was connected, disconnected, or changed
  mode) — VISOR re-enumerates monitors and rebuilds its DDC handles.
- **`WM_POWERBROADCAST` / `PBT_APMRESUMEAUTOMATIC`** (the system resumed from
  sleep) — VISOR re-probes DDC and resets to `Active`.

Both are handled the same way under the hood: they re-scan the display
targets and reset the engine exactly as **Reload config** does. The exception
is a display change while VISOR is powering the monitor down or waking it, or
within 15 seconds of either: that is VISOR's own doing, so the engine is not
reset and the rescan waits until the power change has settled. There is no
file watcher — reloading only ever happens from the tray menu, a display
change, or a resume.

## Running the hardware tests

Most of VISOR's behaviour is covered by the unit test suite (`cargo test
--lib`), which runs against fakes and needs no hardware. A handful of
integration tests instead exercise real Windows adapters and are `#[ignore]`d
by default because they cannot run in CI:

```
cargo test --test hardware -- --ignored --nocapture --test-threads=1
```

This runs a face-detection test that needs a webcam with you in front of it,
and DDC brightness tests that need a DDC/CI-capable monitor.
`--test-threads=1` keeps them from clobbering each other's monitor handles.

The tests that **power the monitor off** skip themselves unless
`VISOR_POWER_TESTS=1` is set, because they can leave a monitor dark. On the
monitor VISOR was developed on, a DDC power-off needed the power button to
undo. Run them one at a time, by name, at the desk, with VISOR closed:

```
$env:VISOR_POWER_TESTS = "1"
cargo test --test hardware standby_woken_by_input -- --ignored --nocapture
```

| Test | What it does |
|---|---|
| `standby_woken_by_input` | Windows standby for 10 s, then the zero-distance mouse move. What VISOR does by default. |
| `quiet_windows_standby` | Windows standby for 10 s, then the display-on broadcast. On the test monitor this started to wake and fell back asleep. |
| `ddc_wake_diagnostic` | DDC power-off, then 30 s of DDC power-on attempts. Tells you whether `strategy = "ddc"` is safe on your monitor. |
| `power_off_and_on_round_trips` | DDC power-off, one DDC power-on 5 s later. |

There is also one ignored, eyes-on test in the library itself
(`cargo test --lib overlay_is_visible_by_eye -- --ignored --nocapture`) that
cycles the overlay through dim, black, and full so a human can visually
confirm it.

## What VISOR does not do (yet)

VISOR's action layer is a trait so future integrations (for example, Discord
presence) can plug in without a rewrite, but nothing beyond display control,
the tray icon, the greeting chime and speaker standby is built in. There is no file watcher for the config —
reload is manual (tray menu) or triggered by the display-change/resume
broadcasts above.
