//! 翻訳フック（`translate`）の入出力。コアは本文・フィールドから文字列を取り出して
//! プラグインに渡し、訳を受け取って保存する（docs/i18n.md の 6）

use serde::{Deserialize, Serialize};

/// 文字列の形式。`html` はタグを残したまま、テキストだけを訳す
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SegmentFormat {
    #[default]
    Plain,
    Html,
}

/// 翻訳する 1 つの文字列
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    /// 結果と突き合わせる ID（コアが付ける。プラグインはそのまま返す）
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub format: SegmentFormat,
}

/// `translate` フックの入力
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateRequest {
    pub source_locale: String,
    pub target_locale: String,
    pub segments: Vec<Segment>,
}

/// 訳された 1 つの文字列
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslatedSegment {
    pub id: String,
    pub text: String,
}

/// `translate` フックの出力
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateResponse {
    #[serde(default)]
    pub segments: Vec<TranslatedSegment>,
}

/// 翻訳の失敗
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslateError {
    pub message: String,
    /// 繰り返しても成功しない失敗（未対応の言語の組・認証の拒否など）。再試行しない
    #[serde(default)]
    pub permanent: bool,
}

impl TranslateError {
    pub fn temporary(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            permanent: false,
        }
    }

    pub fn permanent(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            permanent: true,
        }
    }
}

impl std::fmt::Display for TranslateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TranslateError {}
