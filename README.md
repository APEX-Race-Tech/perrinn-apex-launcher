# PERRINN APEX Launcher

A small Windows app that starts the [PERRINN 424](https://github.com/PERRINN/project-424-unity) Unity simulator in full screen, with the settings chosen outside the game. For developers it can also rebuild the game from the Unity project when the project changed.

Made by APEX Race Tech for the PERRINN 424 community. It works alongside RACE Insight: Live Link sends telemetry while you drive, and borderless full screen lets RACE Insight record the sim window as video.

![Launcher offering a launcher and a game update on start](docs/screenshots/01-updates.png)

Screens from the UI with sample data (`npm run dev:ui`). More: [developer mode while building](docs/screenshots/02-developer-building.png), [first run](docs/screenshots/03-first-run.png).

## What it does

- **Drive**: one button. Starts the game with your display, graphics and Live Link settings.
- **Two sources**
  - **Built game**: point to `Project 424.exe` in a built game folder. The launcher reads which track the build starts on.
  - **Unity project** (developer mode): point to the project folder. The launcher builds the chosen track with Unity in batch mode, only when the project changed since the last build, shows progress and the build log, then starts the game.
- **Settings outside the game**: monitor, resolution, window mode, graphics preset, VR headset, Live Link. Remembered between runs.
- **RACE Insight recording**: with **Start RACE Insight to record sessions** on (default when RACE Insight is installed), the launcher starts `RACE Insight.exe --background` when it opens: no window, tray icon, recording on. The program path comes from the `InstallLocation` value RACE Insight's installer writes (HKCU, then HKLM, key `Softwareb6e3a16-fb38-5bd8-a6b8-0aaeccac286f`), then the folder from the Uninstall entry of the same id (`DisplayIcon`, `UninstallString`), else `%LOCALAPPDATA%\Programs\RACE Insight`. RACE Insight 0.4.5 and older ignore `--background` and would open their full window, so the launcher does not start them and says to update (version from `DisplayVersion`). It is started directly, detached, and keeps running when the launcher closes.
- **Status**: game running or not, open the game's log folder, open RACE Insight if it is installed.
- **Updates**, offered on start and applied only when you click:
  - **Game**: the launcher fetches the game's GitHub branch and shows the new changes. **Update** fast-forwards your project; the next Drive rebuilds it.
  - **Launcher**: new signed releases from GitHub. **Install** updates the launcher and restarts it.

## Setup

Requirements: Windows 10/11, [Node.js](https://nodejs.org) 20+, [Rust](https://rustup.rs) (MSVC toolchain) and the WebView2 runtime (included in Windows 11).

```powershell
npm install
npm run dev          # starts the app with hot reload
npm test             # Rust unit tests
npm run build:app    # portable exe: src-tauri\target\release\perrinn-apex-launcher.exe
npm run build:installer   # NSIS installer and signed updater files; needs TAURI_SIGNING_PRIVATE_KEY
```

`npm run dev:ui` serves only the web UI at http://localhost:1420 with sample data (no game is started). Use `?scenario=empty|player|project|building|failed|running|update` to see each state; this is how the design screenshots were made.

The portable build is a single `.exe` (about 3.5 MB). It needs no installer; settings are saved in `%APPDATA%\com.apexracetech.perrinnapexlauncher\settings.json`.

## How settings reach the game

The game is a Unity 2021.3.45f2 standalone player (company `Perrinn`, product `Project 424`, read from the build's `<Name>_Data\app.info`). Settings go in two ways: as player command-line arguments, and as PlayerPrefs written to the registry before the game starts. Only settings checked against this project are offered.

| Launcher setting | Unity mechanism | Value |
| --- | --- | --- |
| Full screen (borderless), default | arguments | `-screen-fullscreen 1 -window-mode borderless` |
| Exclusive full screen | arguments | `-screen-fullscreen 1 -window-mode exclusive` (see Known limits) |
| Window | arguments | `-screen-fullscreen 0` |
| Resolution (default: the monitor's own) | arguments | `-screen-width W -screen-height H` (always passed, so Unity does not reuse an old saved size) |
| Monitor | arguments | `-monitor N` (1 = main monitor, then others left to right) |
| Graphics: High | arguments | `-screen-quality Fantastic` (V-Sync on, 8x MSAA, 400 m shadows) |
| Graphics: Performance | arguments | `-screen-quality "Editor - No Vsync"` (V-Sync off, 4x MSAA, 150 m shadows) |
| Live Link | PlayerPrefs | `Perrinn424.LiveLink.Enabled` = 1 / 0 (read by `LiveLinkBootstrap`) |
| Use VR headset if connected | PlayerPrefs | `Drive424.DisplayMode` = 0 (Auto) / 1 (Monitor, default) (read by `VRDisplayModeSettings`) |

PlayerPrefs live in `HKCU\Software\<company>\<product>`. Unity names each value `<key>_h<hash>` (djb2 with XOR over the key) and stores integers as `REG_DWORD`, for example `Perrinn424.LiveLink.Enabled_h1219253336`. The launcher writes only its two keys, and only while the game is closed (Unity saves its own PlayerPrefs when it quits).

Every program is started with an argument list, never through a shell, so values such as `Editor - No Vsync` need no quoting and cannot inject commands.

### Not offered, and why

- **Frame-rate cap**: Unity has no command-line argument for `Application.targetFrameRate`, and the game does not read one from PlayerPrefs. The project's `TryFixDeltaTimeSomehow` component can set it, but no circuit scene uses it. V-Sync follows the graphics preset.
- **Separate V-Sync switch**: V-Sync is part of the two quality levels in `QualitySettings.asset`; it cannot be set on its own from outside.
- **Graphics API** (`-force-d3d11`/`-force-d3d12`/`-force-vulkan`): the Windows build uses the automatic API list, which is Direct3D 11 only; forcing another API falls back or fails.
- **Controller and input**: kept in the game's own menu (saved in `InputSetup.json`), as bindings need the wheel connected and live feedback.
- **Track choice for a built game**: a standalone player always starts on the first scene of its build. Use developer mode to build other tracks.

## Developer mode

1. Choose **Unity project** at the top. Then either **Download the game** (needs [Git for Windows](https://git-scm.com); several GB, saved in `%LOCALAPPDATA%\PERRINN APEX Launcher\project-424-unity`) or **Use a folder I have** (the folder with `Assets` and `ProjectSettings`).
2. Pick a track. Tracks are offered when their scene exists in the project; Goodwood also needs its geometry, which is kept out of Git.
3. Press **Drive**. If the project changed since the last build of that track, the button reads **Build and drive**: the launcher builds first, then starts the game. **Rebuild now** forces a build.

Requirements:

- The Unity Editor version from `ProjectSettings/ProjectVersion.txt` (2021.3.45f2). The launcher looks in Unity Hub's install folder (`%APPDATA%\UnityHub\secondaryInstallPath.json`), in `%APPDATA%\UnityHub\editors-v2.json`, and in `C:\Program Files\Unity\Hub\Editor\<version>`.
- The project must not be open in the Unity Editor (Unity locks it). The launcher detects the lock (`Temp\UnityLockfile`) and asks you to close the Editor.
- The launcher build script `Assets/Editor/Launcher/LauncherBuild.cs`. The launcher carries it (`src-tauri/unity/`) and adds it to the project before the first build, with its `.meta` files, and lists the folder in the project's `.git/info/exclude`, so it never shows as a change and is never committed. It builds one scene as scene 0 and changes no project settings, Build Settings or scenes.

The build command (each value a separate argument):

```text
Unity.exe -batchmode -quit -nographics -noaudio -forgetProjectPath -projectPath <project>
  -buildTarget StandaloneWindows64
  -executeMethod Perrinn424.Launcher.Editor.LauncherBuild.BuildWindows
  -launcherScene "Assets/Scenes/424 Nordschleife Scene.unity"
  -launcherOutput <project>\Builds\Launcher\nordschleife
  -logFile <project>\Builds\Launcher\nordschleife-build.log
```

`-forgetProjectPath` keeps build runs out of Unity Hub's project list, as the PERRINN project asks. Builds go to `<project>\Builds\Launcher\<track>`; `Builds/` is in the project's `.gitignore`. A Nordschleife build is about 800 MB.

### Change detection

After a successful build the launcher saves `launcher-build.json` next to the game. It holds a SHA-256 over the relative path, size and modified time of every file in `Assets`, `Packages` and `ProjectSettings` (hidden files and `~` folders skipped, as Unity does), plus the Unity version, scene and a recipe number. Before driving, the launcher computes the same value; a different value, a missing game, a different Unity version or a newer recipe means rebuild. Reading metadata only, a check of the PERRINN project (8,603 files) took 0.25 s with the folder in the Windows file cache; the first check after a restart is slower. The value is taken after the build, as Unity may touch files while importing.

## Game updates

The game comes from a GitHub repository and branch, saved in the settings as `gameRepo`. Until the Live Link pull request is merged into the PERRINN project, the default is `https://github.com/APEX-Race-Tech/project-424-unity.git`, branch `race-insight-live-link`.

- **Check** (on start, and **Check now**): `git fetch --no-tags <url> <branch>` into `FETCH_HEAD`, then counts the commits on each side. Nothing in your project changes.
- **Update**: `git merge --ff-only FETCH_HEAD`. Only a fast-forward is done. The launcher does not offer Update, and says why, when the project:
  - has changed tracked files,
  - has commits of its own that are not on the branch,
  - or is not on a branch.
  Then sort it out with Git yourself. The launcher never resets, stashes, discards or pushes anything.
- Git runs with no terminal prompts (`GIT_TERMINAL_PROMPT=0`), so a private or missing repository fails instead of asking for a password.
- The project must not be open in the Unity Editor, and the game must not be running, while updating.

## Launcher updates

Releases are built by `.github/workflows/release.yml` when a `v*` tag is pushed. The installer and `latest.json` are signed with the updater key; the launcher checks the signature against the public key in `tauri.conf.json` before installing. A release needs the repository secret `TAURI_SIGNING_PRIVATE_KEY`. The private key is not in this repository. Keep it safe: without it no further updates can be published to installed launchers.

To publish: raise `version` in `src-tauri/tauri.conf.json` and `package.json`, commit, then push a tag `v<version>`.

Self-update works for the installed launcher (NSIS installer). The portable exe also checks, but the update installs the regular version.

## Security

- The web view has no file system, shell, dialog or opener access (`capabilities/default.json` grants `core:default` only) and a strict content security policy.
- Paths are never sent from the UI. They come from native file dialogs opened in Rust and are checked: the game must be an existing `.exe` next to `<Name>_Data` and `UnityPlayer.dll`, with a valid `app.info`; the project must have `Assets` and a valid `ProjectVersion.txt`; the Unity version string is limited to letters, digits and dots before it becomes part of a path; company and product names are checked before they become a registry path.
- UI values (track, monitor, resolution) are checked in Rust against known values and ranges.
- The game repository must be `https://github.com/<owner>/<repo>`; the branch name is limited to safe characters and may not start with `-`. Git gets each value as a separate argument, after `--` where Git allows it.
- Launcher updates are installed only when their signature matches the public key built into the launcher.

## Code map

| File | Purpose |
| --- | --- |
| `src-tauri/src/args.rs` | Player arguments and PlayerPrefs from settings |
| `src-tauri/src/prefs.rs` | Unity PlayerPrefs registry names and writing |
| `src-tauri/src/paths.rs` | Path checks, Unity Editor discovery, project lock, log and RACE Insight paths |
| `src-tauri/src/fingerprint.rs` | Change detection and build stamps |
| `src-tauri/src/unity_build.rs` | Batch build, log following, build phases |
| `src-tauri/src/game.rs` | Starting the game and tracking it |
| `src-tauri/src/tracks.rs` | Circuits, detection in a built game |
| `src-tauri/src/settings.rs` | Saved settings and checks on UI values |
| `src-tauri/src/race_insight.rs` | Finding RACE Insight and starting it in the background |
| `src-tauri/src/game_update.rs` | Game download, update check and fast-forward with Git; build script install |
| `src-tauri/unity/` | The Unity build script the launcher adds to the project |
| `src/App.tsx`, `src/styles.css` | The UI |

## Known limits

- Windows only.
- Exclusive full screen: on the test laptop (AMD integrated + NVIDIA RTX 3050 Ti) Unity stayed in borderless full screen with these arguments, and also with the `Screenmanager Fullscreen mode` PlayerPref set to 0. Unity falls back to borderless where the display driver cannot give exclusive mode (common on laptops with two graphics chips). It is still offered for desktop PCs; it has not been verified on one.
- Monitor numbering: the launcher numbers the main monitor 1, then the others from left to right. Unity's `-monitor` order was checked on a single-monitor PC only.
- If the launcher is closed during a build, Unity keeps building but the result is not recorded; the next Drive builds again.
- The game keeps running after the launcher closes; the launcher does not stop it.

## What was checked on a real PC

Tested on Windows 11 with Unity 2021.3.45f2 and the PERRINN project's `race-insight-live-link` branch plus the launcher build script, one 1920 × 1080 monitor.

| Check | How | Result |
| --- | --- | --- |
| Developer build from the launcher | Unity project, Goodwood, Build and drive | Built in 1:49, stamp written, game started by itself |
| Batch build script | Nordschleife from the command line | Succeeded in 148 s, 800 MB |
| Borderless full screen, monitor resolution | game started by the launcher | 1920 × 1080 window without title bar; arguments as in the table above |
| Window 1280 × 720 | player started with the same arguments | 1280 × 720 client area with title bar |
| Graphics preset | `-screen-quality "Editor - No Vsync"` | Unity saved `UnityGraphicsQuality` = 1 |
| Live Link off | Drive with Live Link off | `Perrinn424.LiveLink.Enabled` = 0 written; no "Live Link: 424 Telemetry enabled" line in Player.log |
| Live Link on | Drive with Live Link on | Player.log: "Live Link: 424 Telemetry enabled on PERRINN 424 Goodwood." |
| Track detection in a built game | Nordschleife build | "Starts on Nordschleife" |
| Change detection time | `check_build` in the app | 0.25 s for 8,603 files |
| Portable exe | `npm run build:app` | 3.5 MB, window opens |

Covered by unit tests only: argument building for every mode, PlayerPrefs value names (checked against names Unity wrote), path checks, Unity Editor discovery, project lock detection, change detection, build log phases. Not verified: exclusive full screen on a desktop GPU, `-monitor` with two or more monitors, VR headset (no headset connected), the Editor-open lock message with a live Editor.
