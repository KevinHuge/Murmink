use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use voice::writing::{Connection, Protocol};
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub engine: String,
    pub custom_path: String,
    pub device: String,
    pub shortcut: String,
    pub hold: bool,
    pub auto_insert: bool,
    pub keep_history: bool,
    pub history_days: u32,
    pub fallback_apple: bool,
    pub unload_minutes: u64,
    pub connections: Vec<Connection>,
    pub speech_id: String,
    pub write_id: String,
    pub share_terms: bool,
    pub dictionary: String,
    pub timeout: u64,
    pub ui_lang: String,
    pub theme: String,
    pub prompt: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            engine: "qwenLarge".into(),
            custom_path: String::new(),
            device: String::new(),
            shortcut: "Ctrl+Alt+Space".into(),
            hold: false,
            auto_insert: true,
            keep_history: false,
            history_days: 7,
            fallback_apple: true,
            unload_minutes: 15,
            connections: vec![],
            speech_id: String::new(),
            write_id: String::new(),
            share_terms: false,
            dictionary: String::new(),
            timeout: 15,
            ui_lang: "auto".into(),
            theme: "dawn".into(),
            prompt: String::new(),
        }
    }
}
impl Settings {
    pub fn find(&self, id: &str) -> Result<&Connection> {
        self.connections
            .iter()
            .find(|x| x.id == id)
            .context("Select a connection")
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.prompt.chars().count() <= 6000,
            "Prompt exceeds 6000 characters"
        );
        ensure!(
            ["dawn", "tide", "night"].contains(&self.theme.as_str()),
            "Unknown theme"
        );
        ensure!(
            ["apple", "qwen", "qwenLarge", "custom", "remote"].contains(&self.engine.as_str()),
            "Unknown recognizer"
        );
        ensure!(
            self.dictionary.chars().count() <= 4000,
            "Dictionary exceeds 4000 characters"
        );
        ensure!(
            matches!(self.history_days, 0 | 7 | 30),
            "Invalid history retention"
        );
        ensure!((1..=120).contains(&self.timeout), "Timeout must be 1–120 s");
        ensure!(self.unload_minutes <= 1440, "Invalid idle time");
        ensure!(
            self.engine != "custom" || Path::new(&self.custom_path).is_dir(),
            "Select a local model folder"
        );
        ensure!(
            self.engine != "apple" || cfg!(target_os = "macos"),
            "Apple Speech requires macOS"
        );
        if self.engine == "custom" {
            crate::models::validate_folder(Path::new(&self.custom_path))?;
        }
        let mut ids = std::collections::HashSet::new();
        for c in &self.connections {
            ensure!(
                !c.id.is_empty() && ids.insert(&c.id),
                "Duplicate connection"
            );
            c.url()?;
        }
        if !self.write_id.is_empty() {
            ensure!(
                self.find(&self.write_id)?.protocol != Protocol::Transcription,
                "Select a writing API"
            );
        }
        if self.engine == "remote" {
            ensure!(
                self.find(&self.speech_id)?.protocol == Protocol::Transcription,
                "Select a transcription API"
            );
        }
        Ok(())
    }
    fn open(dir: &Path) -> Result<rusqlite::Connection> {
        std::fs::create_dir_all(dir)?;
        let db = rusqlite::Connection::open(dir.join("settings.db"))?;
        db.busy_timeout(std::time::Duration::from_millis(3000))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS prefs (id INTEGER PRIMARY KEY, data TEXT NOT NULL);
             PRAGMA user_version=1;",
        )?;
        Ok(db)
    }
    pub fn load(dir: &Path) -> Result<Self> {
        let db = Self::open(dir)?;
        use rusqlite::OptionalExtension;
        let s: Option<String> = db
            .query_row("SELECT data FROM prefs WHERE id=1", [], |r| r.get(0))
            .optional()?;
        let mut config = match s {
            Some(v) => serde_json::from_str(&v)?,
            None => Self::default(),
        };
        // Migrate any temporary MLX engine IDs to the unified Qwen3-ASR IDs.
        if config.engine == "mlxQwenLarge" {
            config.engine = "qwenLarge".into();
        } else if config.engine == "mlxQwen" {
            config.engine = "qwen".into();
        }
        // Preserve any previously selected Whisper pack as a manual import.
        if matches!(config.engine.as_str(), "tiny" | "whisper" | "small") {
            let size = if config.engine == "whisper" {
                "base"
            } else {
                &config.engine
            };
            let path = dir
                .join("models")
                .join(format!("sherpa-onnx-whisper-{size}"));
            if path.is_dir() {
                config.engine = "custom".into();
                config.custom_path = path.to_string_lossy().into_owned();
            } else {
                config.engine = Self::default().engine;
            }
        }
        Ok(config)
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        let db = Self::open(dir)?;
        db.execute(
            "INSERT OR REPLACE INTO prefs VALUES (1,?1)",
            [serde_json::to_string(self)?],
        )?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn connection() -> Connection {
        Connection {
            id: "text".into(),
            name: "Local model".into(),
            protocol: Protocol::Openai,
            base_url: "http://127.0.0.1:11434/v1".into(),
            model: "test".into(),
        }
    }

    #[test]
    fn legacy_language_hint_is_ignored() {
        let c: Settings = serde_json::from_str(r#"{"language":"en-US","uiLang":"zh"}"#).unwrap();
        assert_eq!(c.ui_lang, "zh");
        assert!(serde_json::to_value(c).unwrap().get("language").is_none());
    }

    #[test]
    fn default_does_not_send_audio_or_text() {
        let c = Settings::default();
        assert!(
            c.engine != "remote"
                && c.connections.is_empty()
                && c.write_id.is_empty()
                && !c.share_terms
        );
        assert!(c.validate().is_ok());
    }

    #[test]
    fn recognizers_cannot_be_writers() {
        let mut c = Settings {
            engine: "remote".into(),
            connections: vec![connection()],
            speech_id: "text".into(),
            ..Default::default()
        };
        assert!(c.validate().is_err());
        c.connections[0].protocol = Protocol::Transcription;
        assert!(c.validate().is_ok());
        c.write_id = "text".into();
        assert!(c.validate().is_err());
    }

    #[test]
    fn sqlite_round_trip() {
        let tmp = std::env::temp_dir().join(format!(
            "voice-prefs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut c = Settings::load(&tmp).unwrap();
        c.connections.push(connection());
        c.write_id = "text".into();
        assert!(!c.keep_history && c.history_days == 7);
        c.keep_history = true;
        c.prompt = "Match our style".into();
        c.theme = "night".into();
        c.dictionary = "术语\nPostgreSQL".into();
        c.save(&tmp).unwrap();
        let saved = Settings::load(&tmp).unwrap();
        assert_eq!(saved.find(&saved.write_id).unwrap().model, "test");
        assert_eq!(saved.dictionary, c.dictionary);
        assert_eq!(saved.theme, "night");
        assert_eq!(saved.prompt, c.prompt);
        assert!(!serde_json::to_string(&saved).unwrap().contains("apiKey"));
        std::fs::remove_dir_all(tmp).unwrap();
    }
}
