use std::{env, fs, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{error::InstallError, io::write_text_atomic};

/// Supported UI languages matching Node `locales191`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "zh_CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
    #[serde(rename = "jp")]
    Jp,
    #[serde(rename = "ko")]
    Ko,
}

impl Language {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "zh_CN" => Some(Self::ZhCn),
            "en" => Some(Self::En),
            "jp" => Some(Self::Jp),
            "ko" => Some(Self::Ko),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZhCn => "zh_CN",
            Self::En => "en",
            Self::Jp => "jp",
            Self::Ko => "ko",
        }
    }
}

/// Language selection mode persisted in `settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguageMode {
    Auto,
    Manual,
}

/// Input accepted by `set_language`: either `"auto"` or an explicit language code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageChoice {
    Auto,
    Manual(Language),
}

impl LanguageChoice {
    pub fn parse(raw: &str) -> Result<Self, InstallError> {
        if raw == "auto" {
            return Ok(Self::Auto);
        }
        Language::parse(raw)
            .map(Self::Manual)
            .ok_or_else(|| InstallError::UnsupportedLanguage(raw.to_string()))
    }
}

/// Active resolved language and its source mode (`language` + `languageMode` in `/api/state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedLanguage {
    pub language: Language,
    pub language_mode: LanguageMode,
}

/// Maps a locale tag (e.g. `zh-CN`, `ja-JP`, `ko-KR`, `en-US`) to a supported `Language`.
pub fn language_from_locale_tag(tag: &str) -> Language {
    let lower = tag.trim().to_ascii_lowercase();
    if lower.starts_with("zh") {
        Language::ZhCn
    } else if lower.starts_with("ja") {
        Language::Jp
    } else if lower.starts_with("ko") {
        Language::Ko
    } else {
        Language::En
    }
}

/// Resolves system language from `FONTPACK_LANG` env var or OS locale (`systemLanguage191`).
pub fn system_language() -> Language {
    if let Ok(env_tag) = env::var("FONTPACK_LANG")
        && !env_tag.trim().is_empty()
    {
        return language_from_locale_tag(&env_tag);
    }
    if let Some(sys_tag) = sys_locale::get_locale() {
        return language_from_locale_tag(&sys_tag);
    }
    Language::En
}

/// Loads the active language and verification policy from the installer directory.
pub fn load_settings(home: &Path) -> (ResolvedLanguage, bool) {
    resolve_settings(&read_settings(&home.join("settings.json")))
}

pub fn load_language(home: &Path) -> ResolvedLanguage {
    load_settings(home).0
}

fn read_settings(path: &Path) -> Map<String, Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}

fn resolve_settings(map: &Map<String, Value>) -> (ResolvedLanguage, bool) {
    let manual = map
        .get("language")
        .and_then(Value::as_str)
        .and_then(Language::parse);
    let language = ResolvedLanguage {
        language: manual.unwrap_or_else(system_language),
        language_mode: if manual.is_some() {
            LanguageMode::Manual
        } else {
            LanguageMode::Auto
        },
    };
    (
        language,
        map.get("verifyGameFiles")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    )
}

pub fn set_language(home: &Path, choice: LanguageChoice) -> Result<ResolvedLanguage, InstallError> {
    Ok(update_settings(home, Some(choice), None)?.0)
}

/// Updates only the supplied settings and preserves unknown keys.
pub fn update_settings(
    home: &Path,
    language: Option<LanguageChoice>,
    verify_game_files: Option<bool>,
) -> Result<(ResolvedLanguage, bool), InstallError> {
    let path = home.join("settings.json");
    let mut map = read_settings(&path);
    match language {
        Some(LanguageChoice::Auto) => {
            map.remove("language");
        }
        Some(LanguageChoice::Manual(lang)) => {
            map.insert("language".into(), Value::String(lang.as_str().into()));
        }
        None => {}
    }
    if let Some(verify) = verify_game_files {
        map.insert("verifyGameFiles".into(), Value::Bool(verify));
    }
    let resolved = resolve_settings(&map);
    write_settings(&path, map)?;
    Ok(resolved)
}

/// Red mode shows the restricted kits to everyone and locks the game out of public sessions.
pub fn load_red_mode(home: &Path) -> bool {
    read_settings(&home.join("settings.json"))
        .get("redMode")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub fn set_red_mode(home: &Path, on: bool) -> Result<(), InstallError> {
    let path = home.join("settings.json");
    let mut map = read_settings(&path);
    map.insert("redMode".into(), Value::Bool(on));
    write_settings(&path, map)
}

fn write_settings(path: &Path, map: Map<String, Value>) -> Result<(), InstallError> {
    let mut content =
        serde_json::to_string_pretty(&Value::Object(map)).map_err(|source| InstallError::Json {
            path: path.to_path_buf(),
            source,
        })?;
    content.push('\n');
    write_text_atomic(path, &content)
}
