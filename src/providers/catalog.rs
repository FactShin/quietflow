//! Combine account-specific discovery with documented IDs. A built-in choice
//! is a suggestion only. Never change the selected model during discovery.
use super::{agent, base, blocked, effective_key, missing_key, ServiceCfg};
use serde_json::Value;
use std::collections::HashSet;
use std::time::Duration;

pub type Models = Vec<(String, String)>;

#[derive(Default, Debug)]
pub struct Catalog {
    pub entries: Models,
    pub notice: Option<String>,
}

// https://developers.openai.com/codex/models/
// https://developers.openai.com/api/docs/models/
const GPT: &[(&str, &str)] = &[
    ("gpt-6.3-astra", "GPT-6.3 Astra"),
    ("gpt-6.2-sol", "GPT-6.2 Sol"),
    ("gpt-6.1-terra", "GPT-6.1 Terra"),
    ("gpt-6-luna", "GPT-6 Luna"),
    ("gpt-6.2-astra", "GPT-6.2 Astra"),
    ("gpt-6.1-sol", "GPT-6.1 Sol"),
    ("gpt-6-astra", "GPT-6 Astra"),
    ("gpt-6-sol", "GPT-6 Sol"),
    ("gpt-5.6-sol", "GPT-5.6 Sol"),
    ("gpt-5.6-terra", "GPT-5.6 Terra"),
    ("gpt-5.6-luna", "GPT-5.6 Luna"),
    ("gpt-5.5", "GPT-5.5"),
];
const OPENAI_API: &[(&str, &str)] = &[
    ("chat-latest", "ChatGPT Instant · latest"),
    ("gpt-5.4", "GPT-5.4"),
    ("gpt-5.4-mini", "GPT-5.4 mini"),
    ("gpt-4o-mini", "GPT-4o mini"),
];
const TRANSCRIPTION: &[(&str, &str)] = &[
    ("gpt-transcribe", "GPT-Transcribe"),
    ("gpt-4o-transcribe", "GPT-4o Transcribe"),
    ("gpt-4o-mini-transcribe", "GPT-4o mini Transcribe"),
    ("gpt-4o-transcribe-diarize", "GPT-4o Transcribe · speaker labels"),
    ("whisper-1", "Whisper · supports translation"),
];
// https://platform.claude.com/docs/en/about-claude/models/overview
const CLAUDE: &[(&str, &str)] = &[
    ("claude-fable-5-2", "Claude Fable 5.2"),
    ("claude-opus-5-5", "Claude Opus 5.5"),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
    ("claude-haiku-5-5", "Claude Haiku 5.5"),
];
const ALIASES: &[(&str, &str)] = &[
    ("fable", "Fable · Claude Code default"),
    ("opus", "Opus · Claude Code default"),
    ("sonnet", "Sonnet · Claude Code default"),
    ("haiku", "Haiku · Claude Code default"),
];

fn suggestions(preset: &str, speech: bool) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    let empty = &[][..];
    let (first, second) = match (preset, speech) {
        ("chatgpt_sub", false) => (GPT, empty),
        ("openai", false) => (GPT, OPENAI_API),
        ("openai", true) => (TRANSCRIPTION, empty),
        ("anthropic", false) => (CLAUDE, empty),
        ("claude_sub", false) => (ALIASES, CLAUDE),
        _ => (empty, empty),
    };
    first.iter().chain(second)
}

pub fn built_in(preset: &str, speech: bool) -> Models {
    suggestions(preset, speech)
        .map(|&(id, name)| (id.into(), format!("{name} · built-in")))
        .collect()
}

fn merge(preset: &str, speech: bool, mut entries: Models) -> Models {
    let mut seen = HashSet::new();
    entries.retain(|(id, _)| !id.is_empty() && seen.insert(id.clone()));
    for &(id, name) in suggestions(preset, speech) {
        if let Some((_, label)) = entries.iter_mut().find(|m| m.0 == id) {
            if label.is_empty() {
                *label = name.into();
            }
        } else {
            entries.push((id.into(), format!("{name} · built-in")));
        }
    }
    // Keep recent models easy to find even if an account reports an older list.
    let featured: Vec<_> = suggestions(preset, speech).map(|p| p.0).collect();
    if !featured.is_empty() {
        entries.sort_by_key(|(id, _)| featured.iter().position(|&m| m == id).unwrap_or(usize::MAX));
    }
    entries
}

pub fn load(cfg: &ServiceCfg, speech: bool) -> Result<Catalog, String> {
    let p = cfg.preset.as_str();
    let fetched = blocked(cfg, speech).and_then(|_| super::discover(cfg, speech));
    let (models, notice) = match fetched {
        Ok(v) => (v, None),
        Err(e) if suggestions(p, speech).next().is_some() => (Vec::new(), Some(e)),
        Err(e) => return Err(e),
    };
    Ok(Catalog {
        entries: merge(p, speech, models),
        notice,
    })
}

pub(super) fn anthropic_base(cfg: &ServiceCfg) -> String {
    let url = base(cfg);
    if url.is_empty() {
        "https://api.anthropic.com/v1".into()
    } else if url.ends_with("/v1") {
        url
    } else {
        format!("{url}/v1")
    }
}

fn usable(preset: &str, id: &str, speech: bool) -> bool {
    let l = id.to_ascii_lowercase();
    let audio = [
        "whisper",
        "transcrib",
        "transcription",
        "voxtral",
        "speech-to-text",
        "scribe_v",
    ]
    .iter()
    .any(|part| l.contains(part));
    if preset == "openai"
        && ["realtime", "gpt-live", "moderation", "sora-", "davinci-", "babbage-"]
            .iter()
            .any(|part| l.contains(part))
    {
        return false;
    }
    if speech {
        return audio;
    }
    // Voxtral also has chat-capable variants. Keep those available for cleanup.
    (!audio || l.contains("voxtral"))
        && !["embed", "tts", "dall-e", "image", "rerank"]
            .iter()
            .any(|part| l.contains(part))
}

fn parse_page(v: &Value, preset: &str, speech: bool) -> Models {
    let mut models: Vec<_> = v["data"]
        .as_array()
        .or_else(|| v["models"].as_array())
        .or_else(|| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let raw = m["id"].as_str().or_else(|| m["name"].as_str()).or_else(|| m.as_str())?.trim();
            let id = raw.strip_prefix("models/").unwrap_or(raw);
            if id.is_empty() || !usable(preset, id, speech) {
                return None;
            }
            if preset == "gemini"
                && !speech
                && m["supportedGenerationMethods"]
                    .as_array()
                    .is_some_and(|methods| !methods.iter().any(|method| method == "generateContent"))
            {
                return None;
            }
            let note = m["display_name"]
                .as_str()
                .or_else(|| m["displayName"].as_str())
                .or_else(|| m["name"].as_str())
                .filter(|n| *n != id && *n != raw)
                .unwrap_or("");
            Some((m["created"].as_u64().unwrap_or(0), (id.to_string(), note.to_string())))
        })
        .collect();
    models.sort_by_key(|(created, _)| std::cmp::Reverse(*created));
    models.into_iter().map(|(_, entry)| entry).collect()
}

/// Follow provider cursors on the original endpoint only. Never follow an
/// arbitrary URL supplied by the catalog with the user's key.
pub(super) fn cloud(cfg: &ServiceCfg, speech: bool) -> Result<Models, String> {
    let key = effective_key(cfg);
    if missing_key(cfg) {
        return Err("Add an API key to check this account's models.".into());
    }
    let anthropic = cfg.preset == "anthropic";
    let gemini = cfg.preset == "gemini" && base(cfg) == "https://generativelanguage.googleapis.com/v1beta/openai";
    let root = if anthropic {
        anthropic_base(cfg)
    } else if gemini {
        "https://generativelanguage.googleapis.com/v1beta".into()
    } else {
        base(cfg)
    };
    if root.is_empty() {
        return Err("Set the address first.".into());
    }
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut cursor: Option<(&str, String)> = None;
    for _ in 0..20 {
        let mut req = agent().get(&format!("{root}/models")).timeout(Duration::from_secs(12));
        if anthropic {
            req = req
                .set("x-api-key", &key)
                .set("anthropic-version", "2023-06-01")
                .query("limit", "100");
        } else if gemini {
            req = req.set("x-goog-api-key", &key).query("pageSize", "1000");
        } else if !key.is_empty() {
            req = req.set("Authorization", &format!("Bearer {key}"));
        }
        if let Some((param, token)) = &cursor {
            req = req.query(param, token);
        }
        let response = req.call().map_err(|e| match e {
            ureq::Error::Status(401 | 403, _) => "Check your API key and model access, then select Refresh.".to_string(),
            ureq::Error::Status(code, _) => format!("Couldn't load models (HTTP {code}). Try Refresh."),
            _ => "Couldn't reach the model service. Check the address and try Refresh.".to_string(),
        })?;
        let v: Value = response.into_json().map_err(|_| "Couldn't read the model list.")?;
        entries.extend(parse_page(&v, &cfg.preset, speech));
        let next = if let Some(t) = v["nextPageToken"].as_str() {
            Some(("pageToken", t))
        } else if v["has_more"] == true {
            v["last_id"]
                .as_str()
                .map(|t| (if anthropic { "after_id" } else { "after" }, t))
        } else {
            None
        };
        match next {
            Some((param, t)) if !t.is_empty() && seen.insert(t.to_string()) => cursor = Some((param, t.to_string())),
            _ => break,
        }
    }
    if entries.is_empty() {
        return Err("The service listed no matching models. You can enter an exact model ID.".into());
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stale_or_absent_codex_lists_still_offer_astra_and_keep_discovered_ids() {
        let old = vec![("gpt-5.5".into(), "Codex".into()), ("new-model".into(), "Codex".into())];
        let models = merge("chatgpt_sub", false, old);
        assert_eq!(models[0].0, "gpt-6.3-astra");
        assert!(models[0].1.contains("built-in"));
        assert_eq!(models.iter().filter(|m| m.0 == "gpt-5.5").count(), 1);
        assert!(models.contains(&("gpt-5.5".into(), "Codex".into())));
        assert!(models.iter().any(|m| m.0 == "new-model"));
        assert!(models.iter().all(|m| m.0 != "chat-latest"));
        assert_eq!(merge("chatgpt_sub", false, vec![])[0].0, "gpt-6.3-astra");
    }

    #[test]
    fn official_names_are_available_for_the_right_provider_and_modality() {
        let has = |preset, speech, id: &str| built_in(preset, speech).iter().any(|m| m.0 == id);
        assert!(has("openai", false, "gpt-6.3-astra"));
        assert!(has("openai", false, "chat-latest"));
        assert!(has("openai", true, "gpt-transcribe"));
        assert!(!has("openai", true, "gpt-6.3-astra"));
        assert!(has("claude_sub", false, "opus"));
        assert!(has("claude_sub", false, "claude-fable-5-2"));
        assert!(has("anthropic", false, "claude-sonnet-5-5"));
        assert!(!has("anthropic", false, "opus"));
        assert!(built_in("ollama", false).is_empty());
    }

    #[test]
    fn catalog_parses_provider_names_and_keeps_new_text_models() {
        let data = json!({"models":[
            {"name":"models/next-version","displayName":"Next version","supportedGenerationMethods":["generateContent"]},
            {"name":"models/vectors","supportedGenerationMethods":["embedContent"]}
        ]});
        assert_eq!(
            parse_page(&data, "gemini", false),
            vec![("next-version".into(), "Next version".into())]
        );
        let ids = json!({"data":[{"id":"older","created":1},{"id":"vendor/new","created":2},
            {"id":"gpt-transcribe"},{"id":"gpt-live-transcribe"},{"id":"gpt-realtime-whisper"},
            {"id":"text-embedding-3-small"},{"id":"gpt-image-2"}]});
        assert_eq!(
            parse_page(&ids, "openai", true),
            vec![("gpt-transcribe".into(), String::new())]
        );
        assert_eq!(
            parse_page(&ids, "openai", false),
            vec![("vendor/new".into(), String::new()), ("older".into(), String::new())]
        );
        assert!(usable("mistral", "voxtral-mini-latest", true));
    }
}
