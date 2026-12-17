//! Redact account directories only at diagnostic output boundaries.
use regex::{NoExpand, Regex};
use std::sync::OnceLock;

struct RedactEnv<'a> {
    home: Option<&'a str>,
    local_app_data: Option<&'a str>,
    roaming_app_data: Option<&'a str>,
    user: Option<&'a str>,
    xdg_data_home: Option<&'a str>,
    windows: bool,
}

struct PathRedactor {
    windows_local_app_data: Regex,
    windows_roaming_app_data: Regex,
    windows: Regex,
    unix: Regex,
    unix_run_media: Regex,
    env_patterns: Vec<(usize, Regex, &'static str)>,
}

fn add_env_patterns(
    patterns: &mut Vec<(usize, Regex, &'static str)>,
    path: Option<&str>,
    placeholder: &'static str,
    windows: bool,
) {
    let Some(path) = path else {
        return;
    };
    let path = path.trim_end_matches(['/', '\\']);
    // Never treat a filesystem root or an empty variable as a user directory.
    if path.len() <= 3 {
        return;
    }
    let forward = path.replace('\\', "/");
    let mut variants = vec![forward.clone()];
    if windows {
        let back = forward.replace('/', "\\");
        variants.push(back.replace('\\', "\\\\"));
        variants.push(back);
    }
    variants.sort();
    variants.dedup();
    for variant in variants {
        let pattern = format!(
            r#"{}{}(?P<end>[\\/\s"'<>|,;:)\]}}]|$)"#,
            if windows { "(?i)" } else { "" },
            regex::escape(&variant),
        );
        patterns.push((
            variant.len(),
            Regex::new(&pattern).expect("escaped env path"),
            placeholder,
        ));
    }
}

fn is_under_dir(candidate: &str, parent: Option<&str>) -> bool {
    let Some(parent) = parent else {
        return false;
    };
    let parent = parent.trim_end_matches(['/', '\\']);
    let candidate = candidate.trim_end_matches(['/', '\\']);
    candidate == parent
        || candidate
            .strip_prefix(parent)
            .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('\\'))
}

impl PathRedactor {
    fn with_env(env: RedactEnv<'_>) -> Self {
        let mut patterns = Vec::new();
        if env.windows {
            add_env_patterns(&mut patterns, env.local_app_data, "%LOCALAPPDATA%", true);
            add_env_patterns(&mut patterns, env.roaming_app_data, "%APPDATA%", true);
            add_env_patterns(&mut patterns, env.home, "%USERPROFILE%", true);
        } else {
            add_env_patterns(&mut patterns, env.home, "$HOME", false);
            if let Some(xdg) = env.xdg_data_home.filter(|p| !is_under_dir(p, env.home)) {
                add_env_patterns(&mut patterns, Some(xdg), "$XDG_DATA_HOME", false);
            }
            if let Some(user) = env.user.map(str::trim).filter(|u| !u.is_empty()) {
                let media_path = format!("/media/{user}");
                let run_media_path = format!("/run/media/{user}");
                add_env_patterns(&mut patterns, Some(&media_path), "/media/$USER", false);
                add_env_patterns(&mut patterns, Some(&run_media_path), "/run/media/$USER", false);
            }
        }
        // Match longest/most-specific paths first (e.g. %LOCALAPPDATA% before %USERPROFILE%).
        patterns.sort_by_key(|pattern| std::cmp::Reverse(pattern.0));

        Self {
            windows_local_app_data: Regex::new(
                r#"(?i)(?:\\{2,4}\?\\+)?[a-z]:[\\/]+Users[\\/]+[^\\/\r\n"<>|?#]+[\\/]+AppData[\\/]+Local(?P<end>[\\/\s"'<>|,;:)\]}}]|$)"#,
            )
            .expect("Windows local app data pattern"),
            windows_roaming_app_data: Regex::new(
                r#"(?i)(?:\\{2,4}\?\\+)?[a-z]:[\\/]+Users[\\/]+[^\\/\r\n"<>|?#]+[\\/]+AppData[\\/]+Roaming(?P<end>[\\/\s"'<>|,;:)\]}}]|$)"#,
            )
            .expect("Windows roaming app data pattern"),
            windows: Regex::new(r#"(?i)(?:\\{2,4}\?\\+)?[a-z]:[\\/]+Users[\\/]+[^\\/\r\n"<>|?#]+"#)
                .expect("Windows profile pattern"),
            unix: Regex::new(r#"/(?:var/)?(?:home|Users)/[^\\/\r\n"<>|?#]+"#)
                .expect("Unix profile pattern"),
            unix_run_media: Regex::new(r#"/run/media/[^\\/\r\n"<>|?#]+"#)
                .expect("Unix removable media pattern"),
            env_patterns: patterns,
        }
    }

    fn redact(&self, text: &str) -> String {
        let mut text = text.to_owned();
        // Also handle relocated profiles and AppData directories via the actual environment,
        // before the standard layouts (which cover older logs from other machines/users).
        for (_, pattern, placeholder) in &self.env_patterns {
            text = pattern
                .replace_all(&text, |captures: &regex::Captures<'_>| {
                    format!("{}{}", placeholder, &captures["end"])
                })
                .into_owned();
        }
        let text = self
            .windows_local_app_data
            .replace_all(&text, |captures: &regex::Captures<'_>| {
                format!("%LOCALAPPDATA%{}", &captures["end"])
            });
        let text = self
            .windows_roaming_app_data
            .replace_all(&text, |captures: &regex::Captures<'_>| {
                format!("%APPDATA%{}", &captures["end"])
            });
        let text = self.windows.replace_all(&text, NoExpand("%USERPROFILE%"));
        let text = self.unix.replace_all(&text, NoExpand("$HOME"));
        self.unix_run_media
            .replace_all(&text, NoExpand("/run/media/$USER"))
            .into_owned()
    }
}

pub fn redact_paths(text: &str) -> String {
    static REDACTOR: OnceLock<PathRedactor> = OnceLock::new();
    REDACTOR
        .get_or_init(|| {
            if cfg!(windows) {
                let home = std::env::var("USERPROFILE").ok();
                let local_app_data = std::env::var("LOCALAPPDATA").ok();
                let roaming_app_data = std::env::var("APPDATA").ok();
                PathRedactor::with_env(RedactEnv {
                    home: home.as_deref(),
                    local_app_data: local_app_data.as_deref(),
                    roaming_app_data: roaming_app_data.as_deref(),
                    user: None,
                    xdg_data_home: None,
                    windows: true,
                })
            } else {
                let home = std::env::var("HOME").ok();
                let xdg_data_home = std::env::var("XDG_DATA_HOME").ok();
                let user = std::env::var("USER")
                    .or_else(|_| std::env::var("LOGNAME"))
                    .ok();
                PathRedactor::with_env(RedactEnv {
                    home: home.as_deref(),
                    local_app_data: None,
                    roaming_app_data: None,
                    user: user.as_deref(),
                    xdg_data_home: xdg_data_home.as_deref(),
                    windows: false,
                })
            }
        })
        .redact(text)
}

#[cfg(test)]
#[path = "log_privacy_tests.rs"]
mod tests;
