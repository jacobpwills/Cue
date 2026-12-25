use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub const LAUNCH_AGENT_LABEL: &str = "com.jacobpwills.cue";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BarFormat {
    #[default]
    TitleOnly,
    TitleArtist,
    ArtistTitle,
}

impl BarFormat {
    pub const ALL: [Self; 3] = [Self::TitleOnly, Self::TitleArtist, Self::ArtistTitle];

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::TitleOnly => "Title Only",
            Self::TitleArtist => "Title — Artist",
            Self::ArtistTitle => "Artist — Title",
        }
    }

    pub const fn index(self) -> isize {
        match self {
            Self::TitleOnly => 0,
            Self::TitleArtist => 1,
            Self::ArtistTitle => 2,
        }
    }

    pub const fn from_index(idx: isize) -> Self {
        match idx {
            1 => Self::TitleArtist,
            2 => Self::ArtistTitle,
            _ => Self::TitleOnly,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BarWidth {
    Compact,
    #[default]
    Standard,
    Wide,
}

impl BarWidth {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Standard, Self::Wide];

    /// Maximum rendered width in macOS points for the status bar text so it fits comfortably
    /// alongside other items on notched MacBook displays regardless of uppercase/wide glyphs.
    pub const fn max_points(self) -> f64 {
        match self {
            Self::Compact => 100.0,
            Self::Standard => 130.0,
            Self::Wide => 180.0,
        }
    }

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Standard => "Standard",
            Self::Wide => "Wide",
        }
    }

    pub const fn index(self) -> isize {
        match self {
            Self::Compact => 0,
            Self::Standard => 1,
            Self::Wide => 2,
        }
    }

    pub const fn from_index(idx: isize) -> Self {
        match idx {
            0 => Self::Compact,
            2 => Self::Wide,
            _ => Self::Standard,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub format: BarFormat,
    #[serde(default)]
    pub width: BarWidth,
    #[serde(default)]
    pub hide_when_paused: bool,
    #[serde(default)]
    pub show_device_text: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            format: BarFormat::TitleOnly,
            width: BarWidth::Standard,
            hide_when_paused: false,
            show_device_text: false,
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("cue")
                .join("config.json"),
        )
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&contents).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

pub fn launch_agent_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LAUNCH_AGENT_LABEL}.plist")),
    )
}

pub fn is_launch_at_login_enabled() -> bool {
    launch_agent_path().is_some_and(|p| p.is_file())
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn set_launch_at_login(enabled: bool) -> Result<(), String> {
    let path = launch_agent_path().ok_or_else(|| "HOME directory unavailable".to_string())?;
    // SAFETY: `getuid()` takes no pointers and always returns the effective real UID.
    let uid = unsafe { libc::getuid() };
    let domain = format!("gui/{uid}");
    let service = format!("{domain}/{LAUNCH_AGENT_LABEL}");

    if !enabled {
        let _ = Command::new("launchctl")
            .args(["bootout", &service])
            .output();
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|e| format!("failed to remove LaunchAgent plist: {e}"))?;
        }
        return Ok(());
    }

    let app_bundle_bin = PathBuf::from("/Applications/Cue.app/Contents/MacOS/cue");
    let exe_path = if app_bundle_bin.is_file() {
        app_bundle_bin
    } else {
        std::env::current_exe().map_err(|e| format!("cannot locate executable: {e}"))?
    };

    let exe_str = exe_path.to_string_lossy();
    let escaped_exe = xml_escape(&exe_str);

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create LaunchAgents dir: {e}"))?;
    }

    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCH_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped_exe}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#
    );

    fs::write(&path, plist).map_err(|e| format!("failed to write LaunchAgent plist: {e}"))?;

    let _ = Command::new("launchctl")
        .args(["bootout", &service])
        .output();
    let _ = Command::new("launchctl")
        .args(["bootstrap", &domain, &path.to_string_lossy()])
        .output();

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_defaults() {
        let cfg = AppConfig::default();
        let json = serde_json::to_string(&cfg).expect("serialize");
        let parsed: AppConfig = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn format_and_width_index_bijection() {
        for fmt in BarFormat::ALL {
            assert_eq!(BarFormat::from_index(fmt.index()), fmt);
        }
        for width in BarWidth::ALL {
            assert_eq!(BarWidth::from_index(width.index()), width);
        }
    }
}
