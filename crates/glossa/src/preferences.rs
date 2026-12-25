// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the user prefers. It is only of Glossa: the daemon never sees it, and no
//! preference replaces a confirmation.

use std::{
    fs,
    path::{Path, PathBuf},
};

use gtk::glib::{self, KeyFile, KeyFileFlags};

/// The ways to draw that GTK has here, with the names of `GSK_RENDERER`.
pub const RENDERERS: [&str; 3] = ["gl", "vulkan", "cairo"];

const GROUP: &str = "Glossa";
const VOLTAGE: &str = "usual-voltage-mv";
const RENDERER: &str = "renderer";

/// The file with the preferences.
#[derive(Clone, Debug)]
pub struct Preferences {
    path: PathBuf,
}

impl Default for Preferences {
    fn default() -> Self {
        Self::at(glib::user_config_dir().join("glossa/preferences.ini"))
    }
}

impl Preferences {
    #[must_use]
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// A file that is missing or damaged has no preferences.
    fn read(&self) -> KeyFile {
        let file = KeyFile::new();
        let _ = file.load_from_file(&self.path, KeyFileFlags::KEEP_COMMENTS);
        file
    }

    fn write(&self, name: &str, value: Option<&str>) -> Result<(), glib::Error> {
        let file = self.read();
        match value {
            Some(value) => file.set_string(GROUP, name, value),
            None if file.has_key(GROUP, name).unwrap_or(false) => file.remove_key(GROUP, name)?,
            None => return Ok(()),
        }
        if let Some(directory) = self.path.parent() {
            fs::create_dir_all(directory).map_err(explain)?;
        }
        file.save_to_file(&self.path)
    }

    /// The level that the dialog offers first. It is never declared by itself.
    #[must_use]
    pub fn usual_voltage(&self) -> Option<u32> {
        let text = self.read().string(GROUP, VOLTAGE).ok()?;
        text.parse().ok()
    }

    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn set_usual_voltage(&self, millivolts: Option<u32>) -> Result<(), glib::Error> {
        let text = millivolts.map(|millivolts| millivolts.to_string());
        self.write(VOLTAGE, text.as_deref())
    }

    /// How to draw, or nothing if GTK chooses. It can be a name that does not exist.
    #[must_use]
    pub fn renderer(&self) -> Option<String> {
        let text = self.read().string(GROUP, RENDERER).ok()?;
        Some(text.into())
    }

    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn set_renderer(&self, name: Option<&str>) -> Result<(), glib::Error> {
        self.write(RENDERER, name)
    }
}

fn explain(error: std::io::Error) -> glib::Error {
    glib::Error::new(glib::FileError::Failed, &error.to_string())
}

/// A start that used the renderer of the preferences and did not show a window yet.
#[derive(Debug)]
pub struct Trial {
    marker: PathBuf,
}

impl Trial {
    /// Call it once the window was drawn.
    pub fn succeeded(&self) {
        let _ = fs::remove_file(&self.marker);
    }
}

/// What to do about the renderer before GTK starts.
#[derive(Debug)]
pub enum Start {
    /// GTK or the user of this start decides.
    Automatic,
    Use(&'static str, Trial),
    /// The preference is no longer used, because of this name.
    Rejected(String),
}

/// Decides how this start draws. `explicit` is whether an argument or the
/// environment already did. A start that never drew leaves its number in `marker`.
#[must_use]
pub fn start(preferences: &Preferences, marker: &Path, explicit: bool) -> Start {
    if explicit {
        return Start::Automatic;
    }
    let Some(wanted) = preferences.renderer() else {
        return Start::Automatic;
    };
    let known = RENDERERS.into_iter().find(|name| *name == wanted);
    let failed = fs::read_to_string(marker).is_ok_and(|process| !is_running(process.trim()));
    let Some(known) = known.filter(|_| !failed) else {
        let _ = preferences.set_renderer(None);
        let _ = fs::remove_file(marker);
        return Start::Rejected(wanted);
    };
    let directory = marker.parent().unwrap_or(Path::new("."));
    let noted = fs::create_dir_all(directory)
        .and_then(|()| fs::write(marker, std::process::id().to_string()));
    if noted.is_err() {
        // Without the note a failure could repeat forever.
        return Start::Automatic;
    }
    let marker = marker.to_owned();
    Start::Use(known, Trial { marker })
}

/// Whether another Glossa is still starting.
fn is_running(process: &str) -> bool {
    let name = fs::read_to_string(format!("/proc/{process}/comm"));
    name.is_ok_and(|name| name.trim() == "glossa")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place() -> (tempfile::TempDir, Preferences, PathBuf) {
        let root = tempfile::tempdir().expect("a temporary directory");
        let preferences = Preferences::at(root.path().join("config/preferences.ini"));
        let marker = root.path().join("state/starting");
        (root, preferences, marker)
    }

    #[test]
    fn preferences_are_kept_apart() {
        let (_root, preferences, _) = place();
        assert_eq!(preferences.usual_voltage(), None);
        assert_eq!(preferences.renderer(), None);
        preferences.set_usual_voltage(Some(3300)).expect("stored");
        preferences.set_renderer(Some("cairo")).expect("stored");
        assert_eq!(preferences.usual_voltage(), Some(3300));
        preferences.set_usual_voltage(None).expect("stored");
        assert_eq!(preferences.usual_voltage(), None);
        assert_eq!(preferences.renderer().as_deref(), Some("cairo"));
        fs::write(&preferences.path, "damaged [").expect("written");
        assert_eq!(preferences.renderer(), None);
    }

    #[test]
    fn a_renderer_that_never_drew_is_not_used_again() {
        let (_root, preferences, marker) = place();
        assert!(matches!(
            start(&preferences, &marker, false),
            Start::Automatic
        ));
        preferences.set_renderer(Some("vulkan")).expect("stored");
        // An explicit choice wins, and says nothing about the preference.
        assert!(matches!(
            start(&preferences, &marker, true),
            Start::Automatic
        ));
        let Start::Use("vulkan", trial) = start(&preferences, &marker, false) else {
            panic!("it is what the user chose");
        };
        trial.succeeded();
        let used = start(&preferences, &marker, false);
        assert!(matches!(used, Start::Use("vulkan", _)));
        // This time nobody said that it drew. No process has that number.
        fs::write(&marker, "4194999").expect("written");
        let next = start(&preferences, &marker, false);
        assert!(matches!(next, Start::Rejected(name) if name == "vulkan"));
        assert!(matches!(
            start(&preferences, &marker, false),
            Start::Automatic
        ));
    }

    #[test]
    fn a_renderer_that_does_not_exist_is_refused() {
        let (_root, preferences, marker) = place();
        preferences.set_renderer(Some("crayons")).expect("stored");
        let first = start(&preferences, &marker, false);
        assert!(matches!(first, Start::Rejected(name) if name == "crayons"));
        assert_eq!(preferences.renderer(), None);
    }
}
