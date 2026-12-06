// Browser-only stand-in for the Rust commands, used for design reviews with `npm run dev`
// in a normal browser. Pick a scene with ?scenario=empty|player|project|building|running|failed|update.
// It is never used inside the Tauri app.
import type { LauncherState, Status, BuildCheck, UiSettings } from "./api";

const scenario = typeof location !== "undefined" ? new URLSearchParams(location.search).get("scenario") ?? "player" : "player";

const tracks = [
  { id: "nordschleife", name: "Nordschleife", scene: "Assets/Scenes/424 Nordschleife Scene.unity" },
  { id: "silverstone", name: "Silverstone", scene: "Assets/Scenes/424 Silverstone Scene.unity" },
  { id: "le-mans", name: "Le Mans", scene: "Assets/Scenes/424 Le Mans Scene.unity" },
  { id: "goodwood", name: "Goodwood", scene: "Assets/Scenes/424 Goodwood Scene.unity" },
];

const dev = scenario === "project" || scenario === "update" || scenario === "building" || scenario === "failed";

let state: LauncherState = {
  settings: {
    source: dev ? "project" : "player",
    playerExe: scenario === "empty" ? null : "D:\\Games\\PERRINN 424\\Project 424.exe",
    projectDir: dev ? "C:\\PERRINN\\project-424-unity" : null,
    track: "nordschleife",
    windowMode: "borderless",
    monitor: 1,
    resolution: null,
    quality: "high",
    displayTarget: "monitor",
    liveLink: true,
    recordWithRaceInsight: null,
    gameRepo: { url: "https://github.com/APEX-Race-Tech/project-424-unity.git", branch: "race-insight-live-link" },
  },
  player: scenario === "empty" || dev ? null : {
    info: { exe: "D:\\Games\\PERRINN 424\\Project 424.exe", dataDir: "", company: "Perrinn", product: "Project 424", track: "nordschleife" },
    error: null,
  },
  project: dev ? {
    info: { dir: "C:\\PERRINN\\project-424-unity", unityVersion: "2021.3.45f2", company: "Perrinn", product: "Project 424", tracks: ["nordschleife", "silverstone", "le-mans"], hasBuildScript: true },
    error: null, editor: "C:\\Program Files\\Unity\\Hub\\Editor\\2021.3.45f2\\Editor\\Unity.exe", openInEditor: false,
  } : null,
  monitors: [
    { number: 1, name: "\\\\.\\DISPLAY1", width: 2560, height: 1440, primary: true },
    { number: 2, name: "\\\\.\\DISPLAY2", width: 1920, height: 1080, primary: false },
  ],
  tracks,
  raceInsight: scenario !== "empty",
  raceInsightNote: scenario === "empty" ? null : "RACE Insight is recording in the background.",
  summary: "Borderless full screen · 2560 × 1440 · Monitor 1",
  playerArgs: [],
};

const buildLines = [
  "Start importing Assets/Scenes/424 Nordschleife Scene.unity using Guid(99ffe3d5ce152f34c9e88c0fcf55cc83)",
  "PERRINN_LAUNCHER_BUILD_RESULT: Building Assets/Scenes/424 Nordschleife Scene.unity to C:\\PERRINN\\project-424-unity\\Builds\\Launcher\\nordschleife\\Project 424.exe",
  "Compiling shader \"Universal Render Pipeline/Lit\" pass \"ForwardLit\" (fp)",
  "    Full variant space:         4096",
  "    After settings filtering:   512",
  "Compiling shader \"Hidden/VPP/Tyre\" pass \"\" (vp)",
];

export async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  await new Promise((r) => setTimeout(r, 60));
  switch (cmd) {
    case "get_state":
      return state as T;
    case "save_settings": {
      const ui = args?.ui as UiSettings;
      state = { ...state, settings: { ...state.settings, ...ui } };
      const mon = state.monitors.find((m) => m.number === ui.monitor) ?? state.monitors[0];
      const r = ui.resolution ?? { width: mon.width, height: mon.height };
      const mode = ui.windowMode === "borderless" ? "Borderless full screen" : ui.windowMode === "exclusive" ? "Exclusive full screen" : "Window";
      state.summary = `${mode} · ${r.width} × ${r.height} · Monitor ${ui.monitor}`;
      return state as T;
    }
    case "check_build":
      return (scenario === "project"
        ? { need: { kind: "changed", files: 8855 }, needsBuild: true, files: 8855 }
        : { need: { kind: "upToDate", exe: "", builtAt: Date.now() / 1000 - 7200 }, needsBuild: false, files: 8855 }) as BuildCheck as T;
    case "status":
      return {
        game: { running: scenario === "running", runningSecs: 754, lastExit: null },
        build: scenario === "building"
          ? { running: true, track: "nordschleife", phase: "shaders", elapsedSecs: 312, logPath: "x", lines: buildLines, message: null, ok: null }
          : scenario === "failed"
            ? { running: false, track: "nordschleife", phase: "failed", elapsedSecs: 41, logPath: "x", lines: ["Assets\\Scripts\\Car.cs(12,5): error CS1002: ; expected", "Scripts have compiler errors."], message: "Build failed: the project has script errors.", ok: false }
            : { running: false, track: null, phase: "starting", elapsedSecs: 0, logPath: null, lines: [], message: null, ok: null },
        download: { running: false, progress: null, message: null, ok: null },
      } as Status as T;
    case "check_game_update":
      return (scenario === "update"
        ? { behind: 3, ahead: 0, dirty: false, branch: "race-insight-live-link", canApply: true, blocked: null,
            incoming: ["Live Link: optional session metadata and attitude channels", "Spa: new track assets", "Tyre model: fix cold pressure"] }
        : { behind: 0, ahead: 0, dirty: false, branch: "race-insight-live-link", canApply: false, blocked: null, incoming: [] }) as T;
    case "check_launcher_update":
      return (scenario === "update" ? { version: "0.2.0", current: "0.1.0", notes: "Game updates from GitHub." } : null) as T;
    case "apply_game_update":
      return 3 as T;
    case "drive":
      return { started: "game" } as T;
    default:
      return undefined as T;
  }
}
