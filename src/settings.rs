use crate::routes::Worker;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

#[derive(Serialize, Deserialize)]
pub struct Settings {
    pub port: String,
    pub worker: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            port: "1080".into(),
            worker: String::new(),
        }
    }
}
impl Settings {
    fn file() -> io::Result<PathBuf> {
        let base =
            std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA"))?;
        Ok(PathBuf::from(base).join("TG Gate").join("settings.json"))
    }
    pub fn load() -> Self {
        Self::file()
            .and_then(fs::read)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn save(&self) -> io::Result<()> {
        let file = Self::file()?;
        fs::create_dir_all(file.parent().unwrap())?;
        let temp = file.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temp, file)
    }
    pub fn validate(&self) -> Result<(u16, Option<Worker>), &'static str> {
        let port = self
            .port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| *n != 0)
            .ok_or("Укажите порт от 1 до 65535.")?;
        Ok((port, Worker::parse(&self.worker)?))
    }
}

pub fn telegram_link(port: u16) -> String {
    format!("tg://socks?server=127.0.0.1&port={port}")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn port_validation_and_deep_link() {
        let mut settings = Settings::default();
        assert_eq!(
            telegram_link(settings.validate().unwrap().0),
            "tg://socks?server=127.0.0.1&port=1080"
        );
        for bad in ["", "0", "65536", "1&port=22", "-1"] {
            settings.port = bad.into();
            assert!(settings.validate().is_err());
        }
        settings.port = "1081".into();
        assert!(telegram_link(settings.validate().unwrap().0).ends_with("&port=1081"));
    }
}
