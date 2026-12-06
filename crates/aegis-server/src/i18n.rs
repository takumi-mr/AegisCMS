//! `[i18n]` — コンテンツの多言語対応（docs/i18n.md）。今は設定の検査と、言語の接頭辞と
//! 重なる公開 URL を断るところまで

use std::collections::{HashMap, HashSet};

use aegis_core::{AegisError, Result};
use aegis_schema::{is_reserved_public_name, SchemaDefinition};
use serde::{Deserialize, Serialize};

/// 言語コードの最大の長さ（DB の列の長さ）
const MAX_LOCALE_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct I18nConfig {
    /// 原文の言語。URL に接頭辞を付けない
    pub default_locale: String,
    /// サイトが持つ言語（`default_locale` を含む）。空なら多言語対応は無効
    pub locales: Vec<String>,
}

impl Default for I18nConfig {
    fn default() -> Self {
        Self {
            default_locale: "en".to_string(),
            locales: Vec::new(),
        }
    }
}

/// 言語コードの形: 2〜3 文字の言語と、`-` で区切った 2〜8 文字の英数字（`ja`、`pt-br`、`zh-hant`）
fn is_locale(value: &str) -> bool {
    let mut parts = value.split('-');
    let language = parts.next().unwrap_or_default();
    value.len() <= MAX_LOCALE_LEN
        && (2..=3).contains(&language.len())
        && language.bytes().all(|b| b.is_ascii_lowercase())
        && parts.all(|part| {
            (2..=8).contains(&part.len())
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

impl I18nConfig {
    pub fn enabled(&self) -> bool {
        !self.locales.is_empty()
    }

    pub fn validate(&self) -> Result<()> {
        if !self.enabled() {
            return Ok(());
        }
        let invalid = |message: String| Err(AegisError::Config(message));
        let mut seen = HashSet::new();
        for locale in &self.locales {
            if !is_locale(locale) {
                return invalid(format!(
                    "[i18n].locales: '{locale}' is not a locale code (use lowercase, e.g. \"ja\" or \"pt-br\")"
                ));
            }
            if is_reserved_public_name(locale) {
                return invalid(format!(
                    "[i18n].locales: '{locale}' is a URL the server already uses"
                ));
            }
            if !seen.insert(locale.as_str()) {
                return invalid(format!("[i18n].locales lists '{locale}' twice"));
            }
        }
        if !seen.contains(self.default_locale.as_str()) {
            return invalid(format!(
                "[i18n].default_locale '{}' must be one of [i18n].locales",
                self.default_locale
            ));
        }
        Ok(())
    }

    /// 公開 URL の先頭（`/ja` など）が、言語の接頭辞に使う名前か
    pub fn uses_path(&self, path: &str) -> bool {
        let name = path.strip_prefix('/').unwrap_or(path);
        self.locales.iter().any(|locale| locale == name)
    }

    /// どの型の `public_path` も、言語の接頭辞と重ならないことを確かめる
    pub fn check_public_paths(&self, schemas: &HashMap<String, SchemaDefinition>) -> Result<()> {
        let mut names: Vec<&String> = schemas.keys().collect();
        names.sort();
        for name in names {
            if let Some(path) = schemas[name].public_path.as_deref() {
                if self.uses_path(path) {
                    return Err(AegisError::Config(format!(
                        "schema '{name}': public_path '{path}' is a language prefix of [i18n].locales"
                    )));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(default_locale: &str, locales: &[&str]) -> I18nConfig {
        I18nConfig {
            default_locale: default_locale.to_string(),
            locales: locales.iter().map(|l| l.to_string()).collect(),
        }
    }

    #[test]
    fn disabled_without_locales() {
        let config = config("ja", &[]);
        assert!(!config.enabled());
        assert!(config.validate().is_ok());
    }

    #[test]
    fn validates_locale_codes() {
        assert!(config("ja", &["ja", "en", "pt-br", "zh-hant"])
            .validate()
            .is_ok());
        for locales in [
            &["ja", "EN"][..],
            &["ja", "english"],
            &["ja", "en_us"],
            &["ja", "en-"],
            &["ja", "api"],
            &["ja", "ja"],
            &["en"],
        ] {
            assert!(config("ja", locales).validate().is_err(), "{locales:?}");
        }
    }

    #[test]
    fn rejects_public_paths_that_are_language_prefixes() {
        let schema = |path: &str| {
            let yaml = format!("content_type: works\nlabel: W\npublic_path: {path}\n");
            let schema = aegis_schema::SchemaLoader::load_from_str(&yaml).unwrap();
            HashMap::from([("works".to_string(), schema)])
        };
        let i18n = config("ja", &["ja", "en"]);
        assert!(i18n.check_public_paths(&schema("/en")).is_err());
        assert!(i18n.check_public_paths(&schema("/works")).is_ok());
        assert!(config("ja", &[]).check_public_paths(&schema("/en")).is_ok());
    }
}
