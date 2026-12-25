mod audio;
mod config;
mod spotify;
mod ui;

use objc2::runtime::ProtocolObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use ui::AppDelegate;

/// Non-blocking single-instance advisory lock so LaunchAgent or double-click never
/// spawns duplicate menu bar icons.
fn acquire_instance_lock() -> Option<File> {
    let home = std::env::var_os("HOME")?;
    let dir = std::path::PathBuf::from(home).join(".config").join("cue");
    let _ = fs::create_dir_all(&dir);
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("cue.lock"))
        .ok()?;
    // SAFETY: `file.as_raw_fd()` is a valid open file descriptor; `LOCK_EX | LOCK_NB` is non-blocking.
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        Some(file)
    } else {
        None
    }
}

fn main() {
    if std::env::args().any(|arg| arg == "--once") {
        let mut track = spotify::query_spotify();
        track.device = audio::detect_spotify_device(track.state == spotify::PlayerState::Playing);
        let cfg = config::AppConfig::load();
        if let Some(bar) = track.format_status_bar(cfg) {
            println!(
                "[{}] {} ({} / {})",
                track.state.badge_label(),
                bar,
                spotify::format_mm_ss(track.position_secs),
                spotify::format_mm_ss(track.duration_secs),
            );
        } else {
            println!("[{}] Nothing playing on Spotify", track.state.badge_label());
        }
        return;
    }

    let Some(_instance_lock) = acquire_instance_lock() else {
        return;
    };

    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("cue must be launched on the main thread");
        std::process::exit(1);
    };

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let delegate = AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

    app.run();
}
