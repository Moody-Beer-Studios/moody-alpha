//! The files the window reads its settings, theme and keys from, and watches.

use super::*;

impl App {
    /// Reads the keymap file, again or for the first time.
    pub(crate) fn load_keymap(&mut self) {
        self.keymap_seen = std::fs::metadata(&self.keymap_path).and_then(|file| file.modified()).ok();
        self.keymap = Keymap::load(&self.keymap_path, &|id, args| self.check_bound(id, args));
        self.share_keys();
    }

    /// Tells the session the key each action has, as the window shows it, for the messages
    /// it writes that name one.
    pub(super) fn share_keys(&mut self) {
        let keys = self.session.actions().iter().filter_map(|def| Some((def.id.to_string(), self.key_label(def.id)?))).collect();
        self.session.set_keys(keys);
    }

    /// The keymap file is applied as soon as it is saved.
    pub(super) fn watch_keymap(&mut self, now: f64) {
        if (now - self.keymap_checked).abs() >= 0.5 {
            self.keymap_checked = now;
            if std::fs::metadata(&self.keymap_path).and_then(|file| file.modified()).ok() != self.keymap_seen {
                self.load_keymap();
            }
        }
    }

    /// Reads the settings file, again or for the first time, and applies it.
    pub(crate) fn load_settings(&mut self) {
        self.settings_seen = mtime(&self.settings_path);
        self.settings = Settings::load(&self.settings_path);
        let height = self.settings.num("track_height");
        if height != self.track_height_set {
            // Only a change of the setting moves the height; a project's own is kept.
            self.track_h = height as f32;
            self.track_height_set = height;
        }
        self.load_theme();
    }

    /// Reads the theme the settings name, again or for the first time.
    pub(super) fn load_theme(&mut self) {
        let name = self.settings.text("theme").to_string();
        self.theme_seen = mtime(&theme::file(&self.themes_dir, &name));
        (self.theme, self.theme_problems) = theme::load(&name, &self.themes_dir);
        self.visuals_stale = true;
    }

    /// The settings file and the active theme's file are applied as soon as they are saved.
    pub(super) fn watch_config(&mut self, now: f64) {
        if (now - self.watch_checked).abs() < 0.5 {
            return;
        }
        self.watch_checked = now;
        if mtime(&self.settings_path) != self.settings_seen {
            self.load_settings();
        } else if mtime(&theme::file(&self.themes_dir, self.settings.text("theme"))) != self.theme_seen {
            self.load_theme();
        }
    }

    /// What in the settings file and the theme could not be used, as shown to the user.
    pub(crate) fn config_problems(&self) -> Vec<String> {
        let settings = self.settings.problems.iter().map(|p| format!("settings.toml: {p}"));
        let themes = self.theme_problems.iter().map(|p| format!("theme {}: {p}", self.settings.text("theme")));
        let macros = self.macros.problems.iter().map(|p| format!("macros.toml: {p}"));
        let layouts = self.layouts.problems.iter().map(|p| format!("layouts.toml: {p}"));
        let drums = self.drum_map_problems().iter().cloned();
        let maps = self.device_maps.problems.iter().cloned();
        let presets = self.track_presets.problems.iter().cloned();
        let keymap = self.keymap.problems.iter().map(|p| format!("keymap.toml: {p}"));
        let assistant = self.assistant.problems.iter().cloned();
        keymap
            .chain(assistant)
            .chain(macros)
            .chain(layouts)
            .chain(drums)
            .chain(maps)
            .chain(presets)
            .chain(settings)
            .chain(themes)
            .collect()
    }

    /// Writes a setting to the settings file and applies it, and says so in the status line.
    pub(crate) fn change_setting(&mut self, key: &str, typed: &Value) {
        let (Ok(said) | Err(said)) = self.set_setting(key, typed);
        self.message = said;
    }

    /// Writes a setting to the settings file and applies it: what it then is, or why not.
    pub(crate) fn set_setting(&mut self, key: &str, typed: &Value) -> Result<String, String> {
        let def = settings::def(key).ok_or_else(|| format!("there is no setting \"{key}\""))?;
        let value = match typed {
            Value::Null => Ok(settings::Value::of(def.default)),
            Value::Number(n) => def.parse(&n.to_string()),
            other => def.parse(other.as_str().unwrap_or_default()),
        };
        match value.and_then(|value| settings::write(&self.settings_path, def, &value)) {
            Ok(()) => {
                self.load_settings();
                Ok(format!("{}: {}", def.title(), self.settings.get(key).map_or_else(String::new, |v| v.show())))
            }
            Err(why) => Err(format!("{}: {why}", def.key)),
        }
    }

    /// Opens `path` in the text editor, with `header` written to it first if it is new.
    pub(crate) fn open_text_file(&mut self, path: PathBuf, header: &str, what: &str) {
        let made = match path.exists() {
            true => Ok(()),
            false => {
                std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).and_then(|()| std::fs::write(&path, header))
            }
        };
        let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
            ("open", &["-t"])
        } else if cfg!(target_os = "windows") {
            ("notepad", &[])
        } else {
            ("xdg-open", &[])
        };
        let opened = made.and_then(|()| std::process::Command::new(program).args(args).arg(&path).spawn());
        self.message = match opened {
            Ok(_) => format!("{what}: {}", path.display()),
            Err(e) => format!("{}: {e}", path.display()),
        };
    }

    pub(super) fn open_keymap_file(&mut self) {
        self.open_text_file(self.keymap_path.clone(), HEADER, "key bindings");
    }
}
