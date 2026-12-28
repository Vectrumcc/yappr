//! Playing a recording. PipeWire brings a player along, so this doesn't need
//! an audio library of its own.

use anyhow::{Result, bail};
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

const PLAYERS: [&str; 3] = ["pw-play", "paplay", "aplay"];

#[derive(Default, Clone)]
pub struct Player(Arc<Mutex<Option<Child>>>);

impl Player {
    /// Plays a file and returns when it's over or stopped.
    pub fn play(&self, file: &Path) -> Result<()> {
        self.stop();
        let child = PLAYERS.iter().find_map(|player| {
            Command::new(player)
                .arg(file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        });
        let Some(child) = child else {
            bail!("none of these is installed: {}", PLAYERS.join(", "));
        };
        let id = child.id();
        *self.lock() = Some(child);
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let mut playing = self.lock();
            match playing.as_mut() {
                Some(child) if child.id() == id => {
                    if let Some(status) = child.try_wait()? {
                        *playing = None;
                        if !status.success() {
                            bail!("the player stopped with {status}");
                        }
                        return Ok(());
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    pub fn stop(&self) {
        if let Some(mut child) = self.lock().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Child>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
