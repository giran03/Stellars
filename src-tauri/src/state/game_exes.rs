//! Program names for automatic default routing when the user has not placed an app:
//! - Known voice/chat apps → Chat
//! - Known music/video players → Media
//! - Known games (`data/game_exes.txt`, baked in at build time) → Game
//! - Everything else (including browsers) → Aux

use crate::state::config::BusId;
use std::{collections::HashSet, sync::OnceLock};

static NAMES: &str = include_str!("../../data/game_exes.txt");

const CHAT_EXES: &[&str] = &[
    "discord.exe",
    "discordcanary.exe",
    "discordptb.exe",
    "element.exe",
    "guilded.exe",
    "ms-teams.exe",
    "mumble.exe",
    "revolt.exe",
    "signal.exe",
    "skype.exe",
    "slack.exe",
    "teams.exe",
    "teamspeak.exe",
    "telegram.exe",
    "ts3client_win32.exe",
    "ts3client_win64.exe",
    "ventrilo.exe",
    "vesktop.exe",
    "whatsapp.exe",
    "whatsapp.root.exe",
    "zoom.exe",
];

const MEDIA_EXES: &[&str] = &[
    "aimp.exe",
    "amazonmusic.exe",
    "applemusic.exe",
    "deezer.exe",
    "foobar2000.exe",
    "itunes.exe",
    "kodi.exe",
    "microsoft.media.player.exe",
    "mpc-be.exe",
    "mpc-be64.exe",
    "mpc-hc.exe",
    "mpc-hc64.exe",
    "mpv.exe",
    "musicbee.exe",
    "plex.exe",
    "plexamp.exe",
    "potplayer.exe",
    "potplayermini64.exe",
    "qobuz.exe",
    "spotify.exe",
    "tidal.exe",
    "video.ui.exe",
    "vlc.exe",
    "winamp.exe",
    "wmplayer.exe",
    "youtubemusic.exe",
];

/// True when `exe` (a file name like `Overwatch.exe`, any case) is a known game program.
pub fn is_game_exe(exe: &str) -> bool {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    let set = SET.get_or_init(|| NAMES.lines().map(str::trim_end).collect());
    set.contains(exe.to_ascii_lowercase().as_str())
}

/// Default playback category for an app that the user has not explicitly routed.
pub fn default_bus_for_exe(exe: &str) -> BusId {
    let lower = exe.to_ascii_lowercase();
    if CHAT_EXES.contains(&lower.as_str()) {
        BusId::Chat
    } else if MEDIA_EXES.contains(&lower.as_str()) {
        BusId::Media
    } else if is_game_exe(&lower) {
        BusId::Game
    } else {
        BusId::Aux
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_any_case() {
        assert!(is_game_exe("Overwatch.exe"));
        assert!(is_game_exe("overwatch.exe"));
    }

    #[test]
    fn leaves_ordinary_apps_and_generic_names_out() {
        for n in ["chrome.exe", "discord.exe", "vlc.exe", "game.exe", "client.exe"] {
            assert!(!is_game_exe(n), "{n}");
        }
    }

    #[test]
    fn default_bus_routes_chat_media_game_and_aux() {
        assert_eq!(default_bus_for_exe("Discord.exe"), BusId::Chat);
        assert_eq!(default_bus_for_exe("ts3client_win64.exe"), BusId::Chat);
        assert_eq!(default_bus_for_exe("Spotify.exe"), BusId::Media);
        assert_eq!(default_bus_for_exe("vlc.exe"), BusId::Media);
        assert_eq!(default_bus_for_exe("Overwatch.exe"), BusId::Game);
        assert_eq!(default_bus_for_exe("chrome.exe"), BusId::Aux);
        assert_eq!(default_bus_for_exe("unknown-app.exe"), BusId::Aux);
    }
}
