//! Running as the app.

use crate::{fakes, ui};
use anyhow::Result;
use std::{
    os::unix::{net::UnixStream, process::CommandExt},
    process::Command,
    time::Duration,
};
use yappr_core::{
    app::App,
    ipc::{self, Listener},
    paths::Paths,
};

pub fn run(window: bool) -> Result<()> {
    let paths = Paths::from_env()?;
    paths.create()?;
    let Some(listener) = Listener::bind(&paths)? else {
        if window {
            ipc::send(&paths, &ipc::Command::Show, |_| {})?;
        }
        return Ok(());
    };
    if UnixStream::connect(paths.old_socket()).is_ok() {
        eprintln!(
            "yappr: the old Yappr is still running and will react to the same key. Quit it from its tray icon."
        );
    }
    let app = App::start(fakes::parts(paths))?;
    let commands = app.clone();
    std::thread::spawn(move || listener.serve(|c, a| commands.command(c, a)));
    if ui::run(app, window) {
        return Ok(());
    }
    // The desktop went away and took the window system with it. Starting
    // over keeps sharing alive and waits for the next desktop.
    log::warn!("the desktop is gone; starting again without it");
    std::thread::sleep(Duration::from_secs(1));
    let error = Command::new(std::env::current_exe()?)
        .arg("--background")
        .exec();
    Err(error.into())
}
