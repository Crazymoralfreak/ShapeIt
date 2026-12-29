//! What the system says about appearance: the accent colour the user chose
//! and whether high contrast is on (plan §2.9). Read on start and when the
//! window gets focus again — never polled (MY-82 rule 24).
//!
//! - Windows: the registry (`DWM\AccentColor`, `Accessibility\HighContrast`).
//! - macOS: `defaults` (`AppleAccentColor`, `increaseContrast`).
//! - Linux: GNOME `gsettings` (`accent-color`, `high-contrast`); other
//!   desktops report nothing and the program keeps its own choice.

/// An sRGB colour without alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Appearance {
    /// The accent colour of the system, if it has one.
    pub accent: Option<Rgb>,
    pub high_contrast: bool,
}

/// Reads the appearance settings of the system.
pub fn appearance() -> Appearance {
    platform::appearance()
}

/// `0xAABBGGRR`, as Windows stores `AccentColor`.
pub fn from_abgr(value: u32) -> Rgb {
    Rgb(
        (value & 0xFF) as u8,
        ((value >> 8) & 0xFF) as u8,
        ((value >> 16) & 0xFF) as u8,
    )
}

/// The value of `AppleAccentColor`; missing means the default blue.
pub fn from_apple_accent(value: Option<i32>) -> Option<Rgb> {
    Some(match value {
        Some(-1) => Rgb(0x8C, 0x8C, 0x8C),
        Some(0) => Rgb(0xFF, 0x52, 0x57),
        Some(1) => Rgb(0xF7, 0x82, 0x1B),
        Some(2) => Rgb(0xFF, 0xC6, 0x00),
        Some(3) => Rgb(0x62, 0xBA, 0x46),
        Some(5) => Rgb(0xA5, 0x50, 0xA7),
        Some(6) => Rgb(0xF7, 0x4F, 0x9E),
        Some(4) | None => Rgb(0x00, 0x7A, 0xFF),
        Some(_) => return None,
    })
}

/// The value of GNOME `accent-color`, with or without quotes.
pub fn from_gnome_accent(value: &str) -> Option<Rgb> {
    Some(match value.trim().trim_matches('\'') {
        "blue" => Rgb(0x35, 0x84, 0xE4),
        "teal" => Rgb(0x21, 0x90, 0xA4),
        "green" => Rgb(0x3A, 0x94, 0x4A),
        "yellow" => Rgb(0xC8, 0x88, 0x00),
        "orange" => Rgb(0xED, 0x5B, 0x00),
        "red" => Rgb(0xE6, 0x2D, 0x42),
        "pink" => Rgb(0xD5, 0x61, 0x99),
        "purple" => Rgb(0x91, 0x41, 0xAC),
        "slate" => Rgb(0x6F, 0x83, 0x96),
        _ => return None,
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn command_output(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(windows)]
mod platform {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::{Appearance, from_abgr};

    pub fn appearance() -> Appearance {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let accent = user
            .open_subkey(r"Software\Microsoft\Windows\DWM")
            .and_then(|k| k.get_value::<u32, _>("AccentColor"))
            .ok()
            .map(from_abgr);
        // HCF_HIGHCONTRASTON is bit 0 of the flags, stored as a string.
        let high_contrast = user
            .open_subkey(r"Control Panel\Accessibility\HighContrast")
            .and_then(|k| k.get_value::<String, _>("Flags"))
            .ok()
            .and_then(|f| f.trim().parse::<u32>().ok())
            .is_some_and(|f| f & 1 == 1);
        Appearance {
            accent,
            high_contrast,
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{Appearance, command_output, from_apple_accent};

    pub fn appearance() -> Appearance {
        let accent_value = command_output("defaults", &["read", "-g", "AppleAccentColor"])
            .and_then(|v| v.parse::<i32>().ok());
        let high_contrast = command_output(
            "defaults",
            &["read", "com.apple.universalaccess", "increaseContrast"],
        )
        .is_some_and(|v| v == "1");
        Appearance {
            accent: from_apple_accent(accent_value),
            high_contrast,
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::{Appearance, command_output, from_gnome_accent};

    pub fn appearance() -> Appearance {
        let accent = command_output(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "accent-color"],
        )
        .and_then(|v| from_gnome_accent(&v));
        let high_contrast = command_output(
            "gsettings",
            &["get", "org.gnome.desktop.a11y.interface", "high-contrast"],
        )
        .is_some_and(|v| v == "true");
        Appearance {
            accent,
            high_contrast,
        }
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod platform {
    use super::Appearance;

    pub fn appearance() -> Appearance {
        Appearance::default()
    }
}

/// Opens a file with the program the system gives its type, as a double
/// click would (a slicer for `.3mf`, say). Returns whether it was started.
pub fn open_path(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    let mut command = std::process::Command::new("explorer.exe");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = std::process::Command::new("xdg-open");
    command
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_accent_is_abgr() {
        assert_eq!(from_abgr(0xFFD77800), Rgb(0x00, 0x78, 0xD7));
    }

    #[test]
    fn apple_and_gnome_names() {
        assert_eq!(from_apple_accent(None), Some(Rgb(0x00, 0x7A, 0xFF)));
        assert_eq!(from_apple_accent(Some(42)), None);
        assert_eq!(from_gnome_accent("'teal'\n"), Some(Rgb(0x21, 0x90, 0xA4)));
        assert_eq!(from_gnome_accent("'mauve'"), None);
    }

    #[test]
    fn reading_the_system_does_not_fail() {
        let _ = appearance();
    }
}
