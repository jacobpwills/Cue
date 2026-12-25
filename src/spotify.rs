use crate::audio::PlaybackDevice;
use crate::config::{AppConfig, BarFormat};
use std::process::Command;

const FIELD_SEP: &str = "\u{1f}";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerState {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl PlayerState {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "playing" => Self::Playing,
            "paused" => Self::Paused,
            _ => Self::Stopped,
        }
    }

    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Idle",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TrackInfo {
    pub state: PlayerState,
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artwork_url: String,
    /// Track duration in seconds.
    pub duration_secs: f64,
    /// Current playback position in seconds.
    pub position_secs: f64,
    /// Detected active playback device (local Mac/headphones vs remote Spotify Connect).
    pub device: PlaybackDevice,
}

impl TrackInfo {
    pub fn is_active(&self) -> bool {
        self.state != PlayerState::Stopped && !self.title.is_empty()
    }

    pub fn progress_fraction(&self) -> f64 {
        if self.duration_secs <= 0.1 || !self.duration_secs.is_finite() || !self.position_secs.is_finite() {
            return 0.0;
        }
        (self.position_secs / self.duration_secs).clamp(0.0, 1.0)
    }

    pub fn format_status_bar(&self, cfg: AppConfig) -> Option<String> {
        if !self.is_active() {
            return None;
        }
        if self.state == PlayerState::Paused && cfg.hide_when_paused {
            return None;
        }

        let raw = match cfg.format {
            BarFormat::TitleArtist => {
                if self.artist.is_empty() {
                    self.title.clone()
                } else {
                    format!("{} — {}", self.title, self.artist)
                }
            }
            BarFormat::TitleOnly => self.title.clone(),
            BarFormat::ArtistTitle => {
                if self.artist.is_empty() {
                    self.title.clone()
                } else {
                    format!("{} — {}", self.artist, self.title)
                }
            }
        };

        let track_part = truncate_ellipsis(&raw, cfg.width.max_chars());
        if cfg.show_device
            && let Some(dev) = self.device.bar_label()
        {
            Some(format!("{track_part} · {dev}"))
        } else {
            Some(track_part)
        }
    }
}

/// Truncates a string cleanly on UTF-8 character boundaries with a single `…` ellipsis.
pub fn truncate_ellipsis(input: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let char_count = input.chars().count();
    if char_count <= max_chars {
        return input.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = input.chars().take(keep).collect();
    let trimmed = out.trim_end();
    out.truncate(trimmed.len());
    out.push('…');
    out
}

pub fn format_mm_ss(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "0:00".to_string();
    }
    let total = secs.floor() as u64;
    let mins = total / 60;
    let rem = total % 60;
    format!("{mins}:{rem:02}")
}

/// Queries Spotify's current state once via AppleScript. Safe to invoke on a background thread.
/// Never launches Spotify if it isn't already running.
pub fn query_spotify() -> TrackInfo {
    let script = r#"
if application "Spotify" is running then
  tell application "Spotify"
    set ps to (player state as string)
    if ps is not "stopped" then
      set sep to (character id 31)
      set tId to (id of current track as string)
      set tName to (name of current track as string)
      set tArtist to (artist of current track as string)
      set tAlbum to (album of current track as string)
      set tArt to (artwork url of current track as string)
      set tDur to (duration of current track as string)
      set tPos to (player position as string)
      return ps & sep & tId & sep & tName & sep & tArtist & sep & tAlbum & sep & tArt & sep & tDur & sep & tPos
    else
      return "stopped"
    end if
  end tell
else
  return "not_running"
end if
"#;

    let Ok(output) = Command::new("osascript").args(["-e", script]).output() else {
        return TrackInfo::default();
    };
    if !output.status.success() {
        return TrackInfo::default();
    }

    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    parse_applescript_payload(&text)
}

pub fn parse_applescript_payload(payload: &str) -> TrackInfo {
    if payload.is_empty() || payload == "stopped" || payload == "not_running" {
        return TrackInfo::default();
    }
    let parts: Vec<&str> = payload.split(FIELD_SEP).collect();
    if parts.len() < 8 {
        return TrackInfo::default();
    }

    let state = PlayerState::parse(parts[0]);
    let duration_ms = parts[6].trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);
    let duration_secs = if duration_ms > 10_000.0 {
        duration_ms / 1000.0
    } else {
        duration_ms
    };
    let position_secs = parts[7].trim().replace(',', ".").parse::<f64>().unwrap_or(0.0);

    TrackInfo {
        state,
        track_id: parts[1].trim().to_string(),
        title: parts[2].trim().to_string(),
        artist: parts[3].trim().to_string(),
        album: parts[4].trim().to_string(),
        artwork_url: parts[5].trim().to_string(),
        duration_secs: if duration_secs.is_finite() {
            duration_secs.max(0.0)
        } else {
            0.0
        },
        position_secs: if position_secs.is_finite() {
            position_secs.max(0.0)
        } else {
            0.0
        },
        device: PlaybackDevice::Unknown,
    }
}

/// Fetches only the artwork URL and exact player position for the current track
/// (used after a `PlaybackStateChanged` notification whose userInfo omits `artwork url`).
pub fn query_artwork_url_and_position() -> Option<(String, String, f64)> {
    let script = r#"
if application "Spotify" is running then
  tell application "Spotify"
    if (player state as string) is not "stopped" then
      set sep to (character id 31)
      return (id of current track as string) & sep & (artwork url of current track as string) & sep & (player position as string)
    end if
  end tell
end if
"#;
    let output = Command::new("osascript").args(["-e", script]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let parts: Vec<&str> = text.split(FIELD_SEP).collect();
    if parts.len() < 3 {
        return None;
    }
    let pos = parts[2]
        .trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
        .max(0.0);
    Some((parts[0].trim().to_string(), parts[1].trim().to_string(), pos))
}

/// Downloads album artwork bytes with a strict timeout; only permits HTTPS URLs.
pub fn fetch_artwork_bytes(url: &str) -> Option<Vec<u8>> {
    if !url.starts_with("https://") {
        return None;
    }
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "5", "--max-filesize", "2097152", url])
        .output()
        .ok()?;
    if output.status.success() && !output.stdout.is_empty() {
        Some(output.stdout)
    } else {
        None
    }
}

pub fn spotify_command(action: &str) {
    let script = format!(
        r#"if application "Spotify" is running then tell application "Spotify" to {action}"#
    );
    let _ = Command::new("osascript").args(["-e", &script]).spawn();
}

pub fn spotify_seek(position_secs: f64) {
    if !position_secs.is_finite() || position_secs < 0.0 {
        return;
    }
    let clamped = position_secs.clamp(0.0, 86_400.0);
    let script = format!(
        r#"if application "Spotify" is running then tell application "Spotify" to set player position to {clamped:.2}"#
    );
    let _ = Command::new("osascript").args(["-e", &script]).spawn();
}

pub fn open_spotify() {
    let _ = Command::new("open").args(["-a", "Spotify"]).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_utf8_cleanly() {
        assert_eq!(truncate_ellipsis("Short", 10), "Short");
        assert_eq!(truncate_ellipsis("Midnight City — M83", 12), "Midnight Ci…");
        assert_eq!(truncate_ellipsis("Café del Mar — Energy 52", 8), "Café de…");
    }

    #[test]
    fn formats_mm_ss() {
        assert_eq!(format_mm_ss(0.0), "0:00");
        assert_eq!(format_mm_ss(65.9), "1:05");
        assert_eq!(format_mm_ss(222.0), "3:42");
        assert_eq!(format_mm_ss(f64::NAN), "0:00");
    }

    #[test]
    fn parses_applescript_payload() {
        let sep = FIELD_SEP;
        let raw = format!(
            "playing{sep}spotify:track:123{sep}Midnight City{sep}M83{sep}Hurry Up{sep}https://i.scdn.co/image/abc{sep}243000{sep}42.5"
        );
        let track = parse_applescript_payload(&raw);
        assert_eq!(track.state, PlayerState::Playing);
        assert_eq!(track.title, "Midnight City");
        assert_eq!(track.artist, "M83");
        assert_eq!(track.album, "Hurry Up");
        assert!((track.duration_secs - 243.0).abs() < 1e-6);
        assert!((track.position_secs - 42.5).abs() < 1e-6);
    }

    #[test]
    fn formats_bar_text_and_respects_hide_when_paused() {
        let track = TrackInfo {
            state: PlayerState::Paused,
            title: "Nights".to_string(),
            artist: "Frank Ocean".to_string(),
            ..TrackInfo::default()
        };
        let mut cfg = AppConfig::default();
        assert_eq!(
            track.format_status_bar(cfg),
            Some("Nights — Frank Ocean".to_string())
        );
        cfg.hide_when_paused = true;
        assert_eq!(track.format_status_bar(cfg), None);
    }
}
