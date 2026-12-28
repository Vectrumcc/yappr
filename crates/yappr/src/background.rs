//! Running as the app.

use crate::{fakes, ui};
use anyhow::Result;
use std::{
    os::unix::{net::UnixStream, process::CommandExt},
    process::Command,
    time::Duration,
};
use yappr_core::{
    app::{App, Do},
    ipc::{self, Listener},
    paths::Paths,
};

pub fn run(window: bool) -> Result<()> {
    let paths = Paths::from_env()?;
    paths.create()?;
    let Some(listener) = Listener::bind(&paths)? else {
        if let Some(installed) = fakes::installed(&paths) {
            installed.postpone();
        }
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
    let parts = fakes::parts(paths);
    let installed = parts.updater.as_ref().map(|u| u.installed.clone());
    let app = App::start(parts)?;
    let commands = app.clone();
    std::thread::spawn(move || listener.serve(|c, a| commands.command(c, a)));
    let end = ui::run(app.clone(), window);
    if app.view().restarting
        && let Some(installed) = installed
    {
        return Err(installed.restart(end.with_window).into());
    }
    if end.wanted {
        if let Some(installed) = installed {
            installed.postpone();
        }
        return Ok(());
    }
    // The desktop went away and took the window system with it. Starting
    // over keeps sharing alive and waits for the next desktop.
    log::warn!("the desktop is gone; starting again without it");
    app.act(Do::LetPlay);
    std::thread::sleep(Duration::from_secs(1));
    let error = Command::new(std::env::current_exe()?)
        .arg("--background")
        .exec();
    Err(error.into())
}
