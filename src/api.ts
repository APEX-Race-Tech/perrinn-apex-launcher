import { invoke } from "@tauri-apps/api/core";
import { mockInvoke } from "./mock";

export type Source = "player" | "project";
export type WindowMode = "borderless" | "exclusive" | "windowed";
export type Quality = "high" | "performance";
export type DisplayTarget = "monitor" | "auto";
export interface Resolution { width: number; height: number }

export interface Settings {
  source: Source;
  playerExe: string | null;
  projectDir: string | null;
  track: string;
  windowMode: WindowMode;
  monitor: number;
  resolution: Resolution | null;
  quality: Quality;
  displayTarget: DisplayTarget;
  liveLink: boolean;
  recordWithRaceInsight: boolean | null;
  gameRepo: GameRepo;
}

export interface GameRepo { url: string; branch: string }

export type UiSettings = Omit<Settings, "playerExe" | "projectDir">;

export interface Track { id: string; name: string; scene: string }
export interface Monitor { number: number; name: string; width: number; height: number; primary: boolean }

export interface PlayerInfo { exe: string; dataDir: string; company: string; product: string; track: string | null }
export interface ProjectInfo {
  dir: string; unityVersion: string; company: string; product: string; tracks: string[]; hasBuildScript: boolean;
}
export interface Checked<T> { info: T | null; error: string | null }
export interface ProjectState extends Checked<ProjectInfo> { editor: string | null; openInEditor: boolean }

export interface LauncherState {
  settings: Settings;
  player: Checked<PlayerInfo> | null;
  project: ProjectState | null;
  monitors: Monitor[];
  tracks: Track[];
  raceInsight: boolean;
  raceInsightNote: string | null;
  summary: string;
  playerArgs: string[];
}

export type BuildNeed =
  | { kind: "upToDate"; exe: string; builtAt: number }
  | { kind: "noBuild" }
  | { kind: "changed"; files: number }
  | { kind: "differentUnity"; builtWith: string };

export interface BuildCheck { need: BuildNeed; needsBuild: boolean; files: number }

export type Phase = "starting" | "importing" | "compiling" | "building" | "shaders" | "packaging" | "done" | "failed";

export interface BuildStatus {
  running: boolean; track: string | null; phase: Phase; elapsedSecs: number; logPath: string | null;
  lines: string[]; message: string | null; ok: boolean | null;
}
export interface GameStatus { running: boolean; runningSecs: number; lastExit: string | null }
export interface DownloadStatus { running: boolean; progress: string | null; message: string | null; ok: boolean | null }
export interface Status { game: GameStatus; build: BuildStatus; download: DownloadStatus }

export interface GameUpdate {
  behind: number; ahead: number; dirty: boolean; branch: string | null;
  incoming: string[]; canApply: boolean; blocked: string | null;
}
export interface LauncherUpdate { version: string; current: string; notes: string | null }

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return inTauri ? invoke<T>(cmd, args) : mockInvoke<T>(cmd, args);
}

export const api = {
  getState: () => call<LauncherState>("get_state"),
  saveSettings: (ui: UiSettings) => call<LauncherState>("save_settings", { ui }),
  choosePlayer: () => call<LauncherState>("choose_player"),
  chooseProject: () => call<LauncherState>("choose_project"),
  checkBuild: () => call<BuildCheck>("check_build"),
  drive: (rebuild: boolean) => call<{ started: "game" | "build" }>("drive", { rebuild }),
  cancelBuild: () => call<void>("cancel_build"),
  status: () => call<Status>("status"),
  openLogs: () => call<void>("open_logs"),
  openBuildLog: () => call<void>("open_build_log"),
  openRaceInsight: () => call<void>("open_race_insight"),
  openRaceInsightPage: () => call<void>("open_race_insight_page"),
  checkGameUpdate: () => call<GameUpdate>("check_game_update"),
  applyGameUpdate: () => call<number>("apply_game_update"),
  downloadGame: (chooseFolder: boolean) => call<void>("download_game", { chooseFolder }),
  checkLauncherUpdate: () => call<LauncherUpdate | null>("check_launcher_update"),
  installLauncherUpdate: () => call<void>("install_launcher_update"),
};

export function toUi(s: Settings): UiSettings {
  const { playerExe: _p, projectDir: _d, ...ui } = s;
  return ui;
}
