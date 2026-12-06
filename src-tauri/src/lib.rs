//! PERRINN APEX Launcher: Tauri commands.
//!
//! The web view only sends choices (track, display, graphics, Live Link). Every path comes from a
//! native file dialog opened here, is checked in `paths`, and every program is started with an
//! argument list, never through a shell.

pub mod args;
pub mod fingerprint;
pub mod game;
pub mod game_update;
pub mod paths;
pub mod prefs;
pub mod race_insight;
pub mod settings;
pub mod tracks;
pub mod unity_build;

use serde::Serialize;
use settings::{Resolution, Settings, Source, UiSettings};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

struct Inner {
    settings: Mutex<Settings>,
    settings_path: PathBuf,
    game: Arc<Mutex<game::GameState>>,
    build: Arc<Mutex<unity_build::BuildState>>,
    download: Arc<Mutex<DownloadState>>,
    race_insight_note: Mutex<Option<String>>,
}

/// First download of the game project (git clone), followed in the status poll.
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadState {
    running: bool,
    progress: Option<String>,
    message: Option<String>,
    ok: Option<bool>,
}

type AppState = Arc<Inner>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    /// 1-based, primary first: the value passed to `-monitor`.
    pub number: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Checked<T> {
    info: Option<T>,
    error: Option<String>,
}

impl<T> From<Result<T, String>> for Checked<T> {
    fn from(r: Result<T, String>) -> Self {
        match r {
            Ok(info) => Checked { info: Some(info), error: None },
            Err(error) => Checked { info: None, error: Some(error) },
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectState {
    #[serde(flatten)]
    checked: Checked<paths::ProjectInfo>,
    editor: Option<PathBuf>,
    open_in_editor: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LauncherState {
    settings: Settings,
    player: Option<Checked<paths::PlayerInfo>>,
    project: Option<ProjectState>,
    monitors: Vec<MonitorInfo>,
    tracks: &'static [tracks::Track],
    race_insight: bool,
    /// Result of starting RACE Insight when the launcher opened, if it was started.
    race_insight_note: Option<String>,
    summary: String,
    player_args: Vec<String>,
}

fn monitors(app: &AppHandle) -> Vec<MonitorInfo> {
    let all = app.available_monitors().unwrap_or_default();
    let primary = app.primary_monitor().ok().flatten();
    let is_primary = |m: &tauri::Monitor| {
        primary.as_ref().map_or(false, |p| p.position() == m.position() && p.size() == m.size())
    };
    let mut list: Vec<&tauri::Monitor> = all.iter().collect();
    list.sort_by_key(|m| (!is_primary(m), m.position().x, m.position().y));
    list.iter()
        .enumerate()
        .map(|(i, m)| MonitorInfo {
            number: i as u32 + 1,
            name: m.name().cloned().unwrap_or_else(|| format!("Display {}", i + 1)),
            width: m.size().width,
            height: m.size().height,
            primary: is_primary(m),
        })
        .collect()
}

fn native_resolution(monitors: &[MonitorInfo], number: u32) -> Resolution {
    monitors
        .iter()
        .find(|m| m.number == number)
        .or_else(|| monitors.first())
        .map(|m| Resolution { width: m.width, height: m.height })
        .unwrap_or(Resolution { width: 1920, height: 1080 })
}

fn project_state(dir: &Path) -> ProjectState {
    let checked: Checked<paths::ProjectInfo> = paths::inspect_project(dir).into();
    let editor = checked.info.as_ref().and_then(|i| paths::find_editor(&i.unity_version));
    ProjectState { open_in_editor: paths::project_open_in_editor(dir), checked, editor }
}

fn snapshot(app: &AppHandle, state: &AppState) -> LauncherState {
    let settings = state.settings.lock().unwrap().clone();
    let mons = monitors(app);
    let native = native_resolution(&mons, settings.monitor);
    LauncherState {
        player: settings.player_exe.as_deref().map(|p| paths::inspect_player(p).into()),
        project: settings.project_dir.as_deref().map(project_state),
        summary: args::describe(&settings, native),
        player_args: args::player_args(&settings, native),
        settings,
        monitors: mons,
        tracks: tracks::TRACKS,
        race_insight: paths::find_race_insight().is_some(),
        race_insight_note: state.race_insight_note.lock().unwrap().clone(),
    }
}

fn save(state: &AppState) -> Result<(), String> {
    state.settings.lock().unwrap().save(&state.settings_path)
}

#[tauri::command]
fn get_state(app: AppHandle, state: State<'_, AppState>) -> LauncherState {
    snapshot(&app, &state)
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, AppState>, ui: UiSettings) -> Result<LauncherState, String> {
    let count = monitors(&app).len() as u32;
    state.settings.lock().unwrap().apply_ui(ui, count)?;
    save(&state)?;
    Ok(snapshot(&app, &state))
}

#[tauri::command]
async fn choose_player(app: AppHandle, state: State<'_, AppState>) -> Result<LauncherState, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Choose the PERRINN 424 game file")
        .add_filter("Game (.exe)", &["exe"])
        .blocking_pick_file();
    if let Some(path) = picked.and_then(|p| p.into_path().ok()) {
        let info = paths::inspect_player(&path)?;
        let mut s = state.settings.lock().unwrap();
        s.player_exe = Some(info.exe);
        s.source = Source::Player;
        if let Some(track) = info.track {
            s.track = track.to_string();
        }
    }
    save(&state)?;
    Ok(snapshot(&app, &state))
}

#[tauri::command]
async fn choose_project(app: AppHandle, state: State<'_, AppState>) -> Result<LauncherState, String> {
    let picked = app.dialog().file().set_title("Choose the PERRINN 424 Unity project folder").blocking_pick_folder();
    if let Some(path) = picked.and_then(|p| p.into_path().ok()) {
        let info = paths::inspect_project(&path)?;
        let mut s = state.settings.lock().unwrap();
        s.project_dir = Some(info.dir);
        s.source = Source::Project;
        if !info.tracks.contains(&s.track.as_str()) {
            s.track = info.tracks[0].to_string();
        }
    }
    save(&state)?;
    Ok(snapshot(&app, &state))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BuildCheck {
    need: fingerprint::BuildNeed,
    needs_build: bool,
    files: usize,
}

struct ProjectPlan {
    info: paths::ProjectInfo,
    track: &'static tracks::Track,
    output: PathBuf,
    exe: PathBuf,
}

fn project_plan(settings: &Settings) -> Result<ProjectPlan, String> {
    let dir = settings.project_dir.as_deref().ok_or("Choose the Unity project folder first.")?;
    let info = paths::inspect_project(dir)?;
    let track = tracks::find(&settings.track).ok_or("Choose a track.")?;
    if !info.tracks.contains(&track.id) {
        return Err(format!("{} is not in this project.", track.name));
    }
    let output = paths::build_dir(&info.dir, track.id)?;
    let exe = output.join(format!("{}.exe", info.product));
    Ok(ProjectPlan { info, track, output, exe })
}

fn check_plan(plan: &ProjectPlan) -> Result<BuildCheck, String> {
    let fp = fingerprint::compute(&plan.info.dir, plan.track.scene, &plan.info.unity_version)
        .map_err(|e| format!("Could not read the project: {e}"))?;
    let need = fingerprint::check(&plan.output, &plan.exe, &fp, &plan.info.unity_version);
    Ok(BuildCheck { needs_build: need.needs_build(), need, files: fp.files })
}

#[tauri::command]
async fn check_build(state: State<'_, AppState>) -> Result<BuildCheck, String> {
    let settings = state.settings.lock().unwrap().clone();
    tauri::async_runtime::spawn_blocking(move || check_plan(&project_plan(&settings)?))
        .await
        .map_err(|e| e.to_string())?
}

/// Writes PlayerPrefs and starts the player.
fn launch_player(
    game: &Arc<Mutex<game::GameState>>,
    settings: &Settings,
    native: Resolution,
    exe: &Path,
) -> Result<(), String> {
    let info = paths::inspect_player(exe)?;
    let mut g = game.lock().unwrap();
    if g.is_running() {
        return Err("The game is already running.".into());
    }
    // Written while the game is closed: Unity saves its own PlayerPrefs when it quits.
    prefs::write_ints(&info.company, &info.product, &args::player_prefs(settings))?;
    let log_dir = paths::player_log_dir(&info.company, &info.product);
    g.launch(&info.exe, &args::player_args(settings, native), log_dir)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DriveResult {
    /// "game" when the game started, "build" when a rebuild started first.
    started: &'static str,
}

#[tauri::command]
async fn drive(app: AppHandle, state: State<'_, AppState>, rebuild: bool) -> Result<DriveResult, String> {
    let settings = state.settings.lock().unwrap().clone();
    let native = native_resolution(&monitors(&app), settings.monitor);
    match settings.source {
        Source::Player => {
            let exe = settings.player_exe.clone().ok_or("Choose the game file first.")?;
            launch_player(&state.game, &settings, native, &exe)?;
            Ok(DriveResult { started: "game" })
        }
        Source::Project => {
            if state.build.lock().unwrap().running {
                return Err("A build is already running.".into());
            }
            if state.game.lock().unwrap().is_running() {
                return Err("The game is already running.".into());
            }
            let plan = {
                let s = settings.clone();
                tauri::async_runtime::spawn_blocking(move || -> Result<(ProjectPlan, BuildCheck), String> {
                    let plan = project_plan(&s)?;
                    let check = check_plan(&plan)?;
                    Ok((plan, check))
                })
                .await
                .map_err(|e| e.to_string())??
            };
            let (plan, check) = plan;
            if !rebuild && !check.needs_build {
                launch_player(&state.game, &settings, native, &plan.exe)?;
                return Ok(DriveResult { started: "game" });
            }
            if !plan.info.has_build_script {
                // Local only: added next to the project's own editor scripts and listed in
                // .git/info/exclude, so it is never committed or pushed with the project.
                game_update::install_build_script(&plan.info.dir)
                    .map_err(|e| format!("Could not add the launcher build script ({}): {e}", paths::BUILD_SCRIPT))?;
            }
            if paths::project_open_in_editor(&plan.info.dir) {
                return Err("Close the Unity Editor for this project, then try again.".into());
            }
            let unity = paths::find_editor(&plan.info.unity_version)
                .ok_or(format!("Unity {} is not installed. Install it with Unity Hub.", plan.info.unity_version))?;
            let game = state.game.clone();
            let job = unity_build::BuildJob {
                unity,
                project: plan.info.dir.clone(),
                track: plan.track.id.to_string(),
                scene: plan.track.scene.to_string(),
                output: plan.output.clone(),
                exe: plan.exe.clone(),
                unity_version: plan.info.unity_version.clone(),
            };
            let build = state.build.clone();
            let after = build.clone();
            unity_build::start(
                build,
                job,
                Box::new(move |exe| {
                    if let Err(e) = launch_player(&game, &settings, native, &exe) {
                        after.lock().unwrap().message = Some(format!("Build finished. {e}"));
                    }
                }),
            )?;
            Ok(DriveResult { started: "build" })
        }
    }
}

#[tauri::command]
fn cancel_build(state: State<'_, AppState>) {
    unity_build::cancel(&state.build);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    game: game::GameStatus,
    build: unity_build::BuildStatus,
    download: DownloadState,
}

#[tauri::command]
fn status(state: State<'_, AppState>) -> Status {
    Status {
        game: state.game.lock().unwrap().poll(),
        build: state.build.lock().unwrap().status(),
        download: state.download.lock().unwrap().clone(),
    }
}

fn open_in_explorer(path: &Path) -> Result<(), String> {
    let windir = std::env::var_os("WINDIR").ok_or("Windows folder not found.")?;
    std::process::Command::new(PathBuf::from(windir).join("explorer.exe"))
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Opens the folder with the game's Player.log.
#[tauri::command]
fn open_logs(state: State<'_, AppState>) -> Result<(), String> {
    let settings = state.settings.lock().unwrap().clone();
    let (company, product) = match settings.source {
        Source::Player => {
            let info = paths::inspect_player(settings.player_exe.as_deref().ok_or("Choose the game file first.")?)?;
            (info.company, info.product)
        }
        Source::Project => {
            let info = paths::inspect_project(settings.project_dir.as_deref().ok_or("Choose the Unity project first.")?)?;
            (info.company, info.product)
        }
    };
    let dir = paths::player_log_dir(&company, &product).ok_or("Log folder not found.")?;
    if !dir.is_dir() {
        return Err("No logs yet. The game writes them the first time it runs.".into());
    }
    open_in_explorer(&dir)
}

/// Shows the Unity build log in Explorer (selected), so it opens in the user's text editor.
#[tauri::command]
fn open_build_log(state: State<'_, AppState>) -> Result<(), String> {
    let log = state.build.lock().unwrap().log_path.clone().ok_or("No build has run yet.")?;
    let dir = log.parent().ok_or("Log folder not found.")?.to_path_buf();
    if !dir.is_dir() {
        return Err("Log folder not found.".into());
    }
    open_in_explorer(&dir)
}

/// Opens the RACE Insight product page in the default browser. The address is fixed.
#[tauri::command]
fn open_race_insight_page() -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(race_insight::PRODUCT_PAGE)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn open_race_insight() -> Result<(), String> {
    let exe = paths::find_race_insight().ok_or("RACE Insight is not installed.")?;
    std::process::Command::new(&exe)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not start RACE Insight: {e}"))
}


fn project_dir(state: &AppState) -> Result<(PathBuf, game_update::GameRepo), String> {
    let s = state.settings.lock().unwrap();
    let dir = s.project_dir.clone().ok_or("Choose or download the game project first.")?;
    Ok((dir, s.game_repo.clone()))
}

/// Fetches the game repository and reports new commits. Changes nothing in the project.
#[tauri::command]
async fn check_game_update(state: State<'_, AppState>) -> Result<game_update::UpdateCheck, String> {
    let (dir, repo) = project_dir(&state)?;
    tauri::async_runtime::spawn_blocking(move || game_update::check(&dir, &repo))
        .await
        .map_err(|e| e.to_string())?
}

/// Fast-forwards the project to the repository. The next Drive rebuilds because the files changed.
#[tauri::command]
async fn apply_game_update(state: State<'_, AppState>) -> Result<u32, String> {
    if state.build.lock().unwrap().running {
        return Err("Wait for the build to finish.".into());
    }
    if state.game.lock().unwrap().is_running() {
        return Err("Close the game first.".into());
    }
    let (dir, repo) = project_dir(&state)?;
    if paths::project_open_in_editor(&dir) {
        return Err("Close the Unity Editor for this project first.".into());
    }
    tauri::async_runtime::spawn_blocking(move || game_update::apply(&dir, &repo))
        .await
        .map_err(|e| e.to_string())?
}

/// Downloads the game project with git into a folder the user picks (empty) or the default folder.
#[tauri::command]
async fn download_game(app: AppHandle, state: State<'_, AppState>, choose_folder: bool) -> Result<(), String> {
    if state.download.lock().unwrap().running {
        return Err("The download is already running.".into());
    }
    if !game_update::git_available() {
        return Err("Git is needed to download the game. Install Git for Windows (git-scm.com), then try again.".into());
    }
    let target = if choose_folder {
        let picked = app.dialog().file().set_title("Choose an empty folder for the game").blocking_pick_folder();
        match picked.and_then(|p| p.into_path().ok()) {
            Some(p) => p.join("project-424-unity"),
            None => return Ok(()),
        }
    } else {
        game_update::default_clone_dir().ok_or("Local app data folder not found.")?
    };
    let repo = state.settings.lock().unwrap().game_repo.clone();
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut child = game_update::spawn_clone(&repo, &target)?;
    *state.download.lock().unwrap() = DownloadState { running: true, progress: Some("Starting download…".into()), ..Default::default() };
    let download = state.download.clone();
    let inner = state.inner().clone();
    std::thread::spawn(move || {
        use std::io::Read;
        if let Some(mut err) = child.stderr.take() {
            let mut buf = [0u8; 4096];
            let mut line = String::new();
            let mut last_lines: Vec<String> = Vec::new();
            while let Ok(n) = err.read(&mut buf) {
                if n == 0 { break; }
                for ch in String::from_utf8_lossy(&buf[..n]).chars() {
                    if ch == '\r' || ch == '\n' {
                        let t = line.trim().to_string();
                        if !t.is_empty() {
                            download.lock().unwrap().progress = Some(t.clone());
                            last_lines.push(t);
                            if last_lines.len() > 5 { last_lines.remove(0); }
                        }
                        line.clear();
                    } else {
                        line.push(ch);
                    }
                }
            }
            let ok = child.wait().map_or(false, |s| s.success());
            let mut d = download.lock().unwrap();
            d.running = false;
            d.ok = Some(ok);
            if ok {
                let _ = game_update::install_build_script(&target);
                let mut s = inner.settings.lock().unwrap();
                s.project_dir = Some(target.clone());
                s.source = Source::Project;
                let _ = s.save(&inner.settings_path);
                d.message = Some("Game downloaded.".into());
            } else {
                d.message = Some(format!("Download failed: {}", last_lines.last().cloned().unwrap_or_default()));
            }
        }
    });
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LauncherUpdate {
    version: String,
    current: String,
    notes: Option<String>,
}

/// Asks the release feed for a newer, signed launcher. Network errors are reported, never fatal.
#[tauri::command]
async fn check_launcher_update(app: AppHandle) -> Result<Option<LauncherUpdate>, String> {
    use tauri_plugin_updater::UpdaterExt;
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    Ok(update.map(|u| LauncherUpdate { version: u.version.clone(), current: u.current_version.clone(), notes: u.body.clone() }))
}

/// Downloads, verifies the signature of, and installs the newer launcher, then restarts.
#[tauri::command]
async fn install_launcher_update(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt;
    if state.build.lock().unwrap().running || state.download.lock().unwrap().running {
        return Err("Wait for the build or download to finish.".into());
    }
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?
        .ok_or("The launcher is up to date.")?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| format!("Update failed: {e}"))?;
    app.restart();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let settings_path = dir.join("settings.json");
            let inner = Inner {
                settings: Mutex::new(Settings::load(&settings_path)),
                settings_path,
                game: Arc::new(Mutex::new(game::GameState::default())),
                build: Arc::new(Mutex::new(unity_build::BuildState::default())),
                download: Arc::new(Mutex::new(DownloadState::default())),
                race_insight_note: Mutex::new(None),
            };
            // Start RACE Insight in the background so it records the session, when chosen.
            let installed = race_insight::find();
            if inner.settings.lock().unwrap().records_with_race_insight(installed.is_some()) {
                if let Some(exe) = installed {
                    let version = race_insight::installed_version();
                    let note = if !race_insight::supports_background(version.as_deref()) {
                        // Older versions ignore --background and would open their full window.
                        format!(
                            "RACE Insight {} opens a full window, so it was not started. Update RACE Insight to 0.4.6 or newer to record in the background.",
                            version.unwrap_or_default()
                        )
                    } else {
                        match race_insight::start_background(&exe) {
                            Ok(()) => "RACE Insight is recording in the background.".into(),
                            Err(e) => e,
                        }
                    };
                    *inner.race_insight_note.lock().unwrap() = Some(note);
                }
            }
            app.manage::<AppState>(Arc::new(inner));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            save_settings,
            choose_player,
            choose_project,
            check_build,
            drive,
            cancel_build,
            status,
            open_logs,
            open_build_log,
            open_race_insight,
            open_race_insight_page,
            check_game_update,
            apply_game_update,
            download_game,
            check_launcher_update,
            install_launcher_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running the launcher");
}
