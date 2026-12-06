//! Starts the Unity player and tracks whether it is still running.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::Instant;

#[derive(Default)]
pub struct GameState {
    pub child: Option<Child>,
    pub exe: Option<PathBuf>,
    pub started: Option<Instant>,
    pub last_exit: Option<String>,
    pub log_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStatus {
    pub running: bool,
    pub running_secs: u64,
    pub last_exit: Option<String>,
}

impl GameState {
    pub fn poll(&mut self) -> GameStatus {
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    self.last_exit = Some(match status.code() {
                        Some(0) => "Game closed.".to_string(),
                        Some(code) => format!("Game closed with code {code}. Open logs for details."),
                        None => "Game closed.".to_string(),
                    });
                    self.child = None;
                    self.started = None;
                }
                Ok(None) => {}
                Err(_) => {
                    self.child = None;
                    self.started = None;
                }
            }
        }
        GameStatus {
            running: self.child.is_some(),
            running_secs: self.started.map_or(0, |t| t.elapsed().as_secs()),
            last_exit: self.last_exit.clone(),
        }
    }

    pub fn is_running(&mut self) -> bool {
        self.poll().running
    }

    /// Starts the player with arguments as a list (no shell). The working folder is the game's folder.
    pub fn launch(&mut self, exe: &Path, args: &[String], log_dir: Option<PathBuf>) -> Result<(), String> {
        if self.is_running() {
            return Err("The game is already running.".into());
        }
        let dir = exe.parent().ok_or("The game file has no folder.")?;
        let child = Command::new(exe)
            .args(args)
            .current_dir(dir)
            .spawn()
            .map_err(|e| format!("Could not start the game: {e}"))?;
        self.child = Some(child);
        self.exe = Some(exe.to_path_buf());
        self.started = Some(Instant::now());
        self.last_exit = None;
        self.log_dir = log_dir;
        Ok(())
    }
}
