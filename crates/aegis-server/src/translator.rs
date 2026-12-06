//! 翻訳プラグイン（`[i18n.translation].provider = "plugin:<名前>"`）。
//! コアが取り出した文字列を、プラグインの `translate` フックに渡して訳を受け取る（docs/i18n.md の 6）

use std::collections::HashSet;
use std::sync::Arc;

use aegis_core::{
    AegisError, Result, TranslateError, TranslateRequest, TranslateResponse, TranslatedSegment,
};
use aegis_runtime::PluginSupervisor;
use tokio::sync::RwLock;

use crate::i18n::TranslationConfig;

const HOOK: &str = "translate";

/// `translate` フックを持つプラグイン 1 つ
pub struct PluginTranslator {
    plugin: String,
    supervisor: Arc<RwLock<PluginSupervisor>>,
}

impl PluginTranslator {
    /// プラグインが読み込まれていて `translate` を宣言していることを確かめて作る
    pub async fn checked(plugin: &str, supervisor: Arc<RwLock<PluginSupervisor>>) -> Result<Self> {
        {
            let loaded = supervisor.read().await;
            if loaded.plugin(plugin).is_none() {
                return Err(AegisError::Config(format!(
                    "[i18n.translation].provider: plugin \"{plugin}\" is not loaded (add it to [plugins].enabled)"
                )));
            }
            if !loaded.plugin_declares_hook(plugin, HOOK) {
                return Err(AegisError::Config(format!(
                    "[i18n.translation].provider: plugin \"{plugin}\" does not declare the \"{HOOK}\" hook in its manifest"
                )));
            }
        }
        Ok(Self {
            plugin: plugin.to_string(),
            supervisor,
        })
    }

    // 自動翻訳のジョブ（docs/i18n.md の 6.4）が使う
    #[allow(dead_code)]
    pub fn name(&self) -> &str {
        &self.plugin
    }

    /// プラグインが `source` から `target` へ訳せるか（マニフェストの `capabilities.translate`）
    // 自動翻訳のジョブ（docs/i18n.md の 6.4）が使う
    #[allow(dead_code)]
    pub async fn supports(&self, source: &str, target: &str) -> bool {
        let loaded = self.supervisor.read().await;
        loaded.plugin(&self.plugin).is_some_and(|plugin| {
            plugin
                .manifest()
                .capabilities
                .translate
                .as_ref()
                .is_none_or(|capability| capability.supports(source, target))
        })
    }

    /// 文字列を訳す。対応外の言語の組は、プラグインを呼ばずに再試行しない失敗にする。
    /// 返ってきた文字列は `check_response` で、渡した `id` と過不足なく対応することを確かめる
    // 自動翻訳のジョブ（docs/i18n.md の 6.4）が使う
    #[allow(dead_code)]
    pub async fn translate(
        &self,
        request: TranslateRequest,
    ) -> std::result::Result<TranslateResponse, TranslateError> {
        if !self
            .supports(&request.source_locale, &request.target_locale)
            .await
        {
            return Err(TranslateError::permanent(format!(
                "plugin \"{}\" does not translate {} to {}",
                self.plugin, request.source_locale, request.target_locale
            )));
        }
        let plugin = self.supervisor.read().await.plugin(&self.plugin).cloned();
        let Some(plugin) = plugin else {
            return Err(TranslateError::permanent(format!(
                "plugin \"{}\" is not loaded",
                self.plugin
            )));
        };
        let response = plugin.translate(request.clone()).await?;
        check_response(&self.plugin, &request, response)
    }
}

/// 訳の `id` が、渡した文字列の `id` と過不足なく対応するか。順は問わず、渡した順に並べ直して返す
pub fn check_response(
    plugin: &str,
    request: &TranslateRequest,
    response: TranslateResponse,
) -> std::result::Result<TranslateResponse, TranslateError> {
    let wanted: HashSet<&str> = request.segments.iter().map(|s| s.id.as_str()).collect();
    let mut seen = HashSet::new();
    for segment in &response.segments {
        if !wanted.contains(segment.id.as_str()) {
            return Err(TranslateError::temporary(format!(
                "{plugin}: the result has an unknown segment id \"{}\"",
                segment.id
            )));
        }
        if !seen.insert(segment.id.as_str()) {
            return Err(TranslateError::temporary(format!(
                "{plugin}: the result has segment id \"{}\" twice",
                segment.id
            )));
        }
    }
    if let Some(missing) = request
        .segments
        .iter()
        .find(|s| !seen.contains(s.id.as_str()))
    {
        return Err(TranslateError::temporary(format!(
            "{plugin}: the result has no segment \"{}\"",
            missing.id
        )));
    }
    let mut by_id: std::collections::HashMap<String, TranslatedSegment> = response
        .segments
        .into_iter()
        .map(|s| (s.id.clone(), s))
        .collect();
    let segments = request
        .segments
        .iter()
        .filter_map(|s| by_id.remove(&s.id))
        .collect();
    Ok(TranslateResponse { segments })
}

/// `[i18n.translation].provider` のプラグインが読み込まれ、フックを宣言しているか（起動時の検査）
pub async fn validate_provider(
    config: &TranslationConfig,
    supervisor: &Arc<RwLock<PluginSupervisor>>,
) -> Result<()> {
    if let Some(plugin) = config.plugin() {
        PluginTranslator::checked(plugin, supervisor.clone()).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_core::{
        PluginCapabilities, PluginManifest, Segment, SegmentFormat, TranslateCapability,
    };
    use aegis_runtime::AegisPlugin;
    use async_trait::async_trait;

    /// 先頭に言語を付けて返す。`skip` の id は返さない
    struct Fake {
        manifest: PluginManifest,
        skip: Option<&'static str>,
    }

    #[async_trait]
    impl AegisPlugin for Fake {
        fn manifest(&self) -> &PluginManifest {
            &self.manifest
        }

        async fn translate(
            &self,
            request: TranslateRequest,
        ) -> std::result::Result<TranslateResponse, TranslateError> {
            Ok(TranslateResponse {
                segments: request
                    .segments
                    .iter()
                    .filter(|s| Some(s.id.as_str()) != self.skip)
                    .rev()
                    .map(|s| TranslatedSegment {
                        id: s.id.clone(),
                        text: format!("[{}] {}", request.target_locale, s.text),
                    })
                    .collect(),
            })
        }
    }

    fn fake(
        name: &str,
        hooks: &[&str],
        translate: Option<TranslateCapability>,
        skip: Option<&'static str>,
    ) -> Arc<Fake> {
        Arc::new(Fake {
            manifest: PluginManifest {
                name: name.to_string(),
                version: "1.0.0".to_string(),
                entrypoint: "plugin.wasm".to_string(),
                capabilities: PluginCapabilities {
                    hooks: hooks.iter().map(|h| h.to_string()).collect(),
                    translate,
                    ..Default::default()
                },
                ..Default::default()
            },
            skip,
        })
    }

    fn request(target: &str) -> TranslateRequest {
        TranslateRequest {
            source_locale: "en".to_string(),
            target_locale: target.to_string(),
            segments: ["a", "b"]
                .iter()
                .map(|id| Segment {
                    id: id.to_string(),
                    text: id.to_uppercase(),
                    format: SegmentFormat::Plain,
                })
                .collect(),
        }
    }

    fn supervisor(plugins: Vec<Arc<Fake>>) -> Arc<RwLock<PluginSupervisor>> {
        let mut supervisor = PluginSupervisor::new();
        for plugin in plugins {
            supervisor.register(plugin);
        }
        Arc::new(RwLock::new(supervisor))
    }

    #[tokio::test]
    async fn checks_the_provider_at_startup() {
        let sup = supervisor(vec![
            fake("deepl", &[HOOK], None, None),
            fake("quiet", &["on-render-page"], None, None),
        ]);
        assert!(PluginTranslator::checked("deepl", sup.clone())
            .await
            .is_ok());
        let missing = PluginTranslator::checked("nope", sup.clone())
            .await
            .err()
            .unwrap();
        assert!(missing.to_string().contains("is not loaded"), "{missing}");
        let undeclared = PluginTranslator::checked("quiet", sup).await.err().unwrap();
        assert!(
            undeclared.to_string().contains("does not declare"),
            "{undeclared}"
        );
    }

    #[tokio::test]
    async fn translates_and_returns_the_segments_in_the_order_given() {
        let sup = supervisor(vec![fake("deepl", &[HOOK], None, None)]);
        let translator = PluginTranslator::checked("deepl", sup).await.unwrap();
        let response = translator.translate(request("ja")).await.unwrap();
        let ids: Vec<_> = response.segments.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(response.segments[0].text, "[ja] A");
    }

    #[tokio::test]
    async fn refuses_a_language_pair_the_manifest_does_not_declare() {
        let capability = TranslateCapability {
            source_languages: vec!["en".to_string()],
            target_languages: vec!["ja".to_string(), "de".to_string()],
        };
        let sup = supervisor(vec![fake("deepl", &[HOOK], Some(capability), None)]);
        let translator = PluginTranslator::checked("deepl", sup).await.unwrap();
        assert!(translator.supports("en-US", "ja").await);
        assert!(!translator.supports("ja", "en").await);
        let refused = translator.translate(request("fr")).await.unwrap_err();
        assert!(refused.permanent, "{refused}");
    }

    #[tokio::test]
    async fn a_result_that_misses_a_segment_is_a_failure() {
        let sup = supervisor(vec![fake("deepl", &[HOOK], None, Some("b"))]);
        let translator = PluginTranslator::checked("deepl", sup).await.unwrap();
        let err = translator.translate(request("ja")).await.unwrap_err();
        assert!(err.message.contains("no segment \"b\""), "{err}");
    }

    #[test]
    fn rejects_unknown_and_repeated_ids() {
        let req = request("ja");
        let seg = |id: &str| TranslatedSegment {
            id: id.to_string(),
            text: "x".to_string(),
        };
        let unknown = TranslateResponse {
            segments: vec![seg("a"), seg("b"), seg("c")],
        };
        assert!(check_response("p", &req, unknown).is_err());
        let twice = TranslateResponse {
            segments: vec![seg("a"), seg("a"), seg("b")],
        };
        assert!(check_response("p", &req, twice).is_err());
    }
}
