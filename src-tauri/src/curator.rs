use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::models::{short_id, WordItem};

const HOOK_TRIGGERS: &[&str] = &[
    "stop", "secret", "mistake", "mistakes", "truth", "never", "nobody", "crazy",
    "biggest", "shocking", "why", "how", "what", "wait", "actually", "literally",
    "here", "heres", "warning", "wrong", "million", "percent", "money", "free",
    "hack", "formula", "rule", "rules", "killer", "viral", "retention", "scroll",
    "scrolling", "first", "seconds", "problem", "solution", "reason", "best", "worst",
];

const STOPWORDS: &[&str] = &[
    "the", "and", "that", "this", "with", "from", "have", "your", "about", "what",
    "when", "where", "which", "would", "could", "should", "there", "their", "they",
    "them", "into", "just", "like", "been", "more", "some", "very", "than", "then",
    "only", "also", "because", "while", "will", "were", "here", "make", "made",
    "even", "much", "such", "most", "over", "after", "before", "every", "still",
    "take", "want", "need", "know", "really", "going", "actually", "those", "these",
    "does", "doing", "done", "each", "time", "people", "something", "anything",
    "clip", "clips", "video", "videos",
];

#[derive(Debug, Clone)]
pub struct CuratedClip {
    pub clip_id: String,
    pub index: usize,
    pub title: String,
    pub hook_text: String,
    pub description: String,
    pub hashtags: Vec<String>,
    pub viral_score: u32,
    pub score_breakdown: HashMap<String, u32>,
    pub start: f64,
    pub end: f64,
    pub words: Vec<WordItem>,
    pub text: String,
}

#[derive(Clone)]
struct Sentence {
    start: f64,
    end: f64,
    words: Vec<WordItem>,
    text: String,
}

fn compute_rms_curve(wav_path: &Path, bin_sec: f64) -> Vec<f32> {
    let reader = match hound::WavReader::open(wav_path) {
        Ok(r) => r,
        Err(_) => return vec![0.5; 10],
    };
    let sr = reader.spec().sample_rate as usize;
    let bin_size = ((sr as f64 * bin_sec) as usize).max(1);
    let samples: Vec<f32> = reader
        .into_samples::<i16>()
        .filter_map(Result::ok)
        .map(|s| s as f32 / 32768.0)
        .collect();
    if samples.is_empty() {
        return vec![0.5; 10];
    }
    let mut bins = Vec::with_capacity((samples.len() / bin_size).max(1));
    for chunk in samples.chunks(bin_size) {
        let sum_sq: f32 = chunk.iter().map(|v| v * v).sum();
        bins.push((sum_sq / chunk.len() as f32).sqrt());
    }
    let mut sorted = bins.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p98 = sorted[((sorted.len() - 1) * 98) / 100].max(1e-4);
    bins.into_iter().map(|v| (v / p98).clamp(0.0, 1.0)).collect()
}

fn group_sentences(words: &[WordItem]) -> Vec<Sentence> {
    let mut out = Vec::new();
    let mut cur: Vec<WordItem> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        cur.push(w.clone());
        let next_gap = if i + 1 < words.len() {
            words[i + 1].start - w.end
        } else {
            9.9
        };
        let t = w.word.trim_end_matches(|c| c == '"' || c == '\'' || c == ')');
        let end_punct = t.ends_with('.') || t.ends_with('!') || t.ends_with('?');
        if end_punct || next_gap >= 0.72 || cur.len() >= 34 {
            let text = cur.iter().map(|x| x.display_word.as_str()).collect::<Vec<_>>().join(" ");
            out.push(Sentence {
                start: cur[0].start,
                end: cur.last().unwrap().end,
                words: std::mem::take(&mut cur),
                text,
            });
        }
    }
    if !cur.is_empty() {
        let text = cur.iter().map(|x| x.display_word.as_str()).collect::<Vec<_>>().join(" ");
        out.push(Sentence {
            start: cur[0].start,
            end: cur.last().unwrap().end,
            words: cur,
            text,
        });
    }
    out
}

fn score_window(
    text: &str,
    win_words: &[WordItem],
    start: f64,
    end: f64,
    rms_curve: &[f32],
    bin_sec: f64,
) -> (u32, HashMap<String, u32>) {
    let dur = (end - start).max(1.0);
    let lower = text.to_lowercase();
    let word_re = Regex::new(r"[a-z0-9']+").unwrap();
    let tokens: Vec<&str> = word_re.find_iter(&lower).map(|m| m.as_str()).collect();
    let opener: String = text
        .split_whitespace()
        .take(16)
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let opener_tokens: HashSet<&str> = word_re.find_iter(&opener).map(|m| m.as_str()).collect();

    // 1. Hook opener (0..35)
    let mut hook: u32 = 12;
    if opener.contains('?') {
        hook += 9;
    }
    let num_re = Regex::new(r"\b(\d+|percent|million|billion|three|two|ten|ninety|hundred)\b").unwrap();
    if num_re.is_match(&opener) {
        hook += 7;
    }
    let trigger_hits = HOOK_TRIGGERS
        .iter()
        .filter(|t| opener_tokens.contains(**t))
        .count() as u32;
    hook += (trigger_hits * 3).min(10);
    if opener_tokens.contains("you") || opener_tokens.contains("your") {
        hook += 4;
    }
    hook = hook.min(35);

    // 2. Energy & vocal dynamics (0..25)
    let b0 = ((start / bin_sec) as usize).min(rms_curve.len().saturating_sub(1));
    let b1 = (((end / bin_sec) as usize).max(b0 + 1)).min(rms_curve.len());
    let seg = &rms_curve[b0..b1];
    let mean_e = if seg.is_empty() {
        0.5
    } else {
        seg.iter().sum::<f32>() / seg.len() as f32
    };
    let var_e = if seg.is_empty() {
        0.02
    } else {
        seg.iter().map(|v| (v - mean_e).powi(2)).sum::<f32>() / seg.len() as f32
    };
    let energy = ((10.0 + 10.0 * mean_e + 18.0 * var_e.sqrt()).round() as u32).min(25);

    // 3. Pacing & flow (0..25)
    let wps = win_words.len() as f64 / dur;
    let mut pace: u32 = 14;
    if (2.1..=3.9).contains(&wps) {
        pace += 7;
    } else if (1.6..=4.4).contains(&wps) {
        pace += 4;
    }
    let trimmed = text.trim_end_matches(|c| c == '"' || c == '\'' || c == ')');
    if trimmed.ends_with('.') || trimmed.ends_with('!') || trimmed.ends_with('?') {
        pace += 4;
    }
    pace = pace.min(25);

    // 4. Vocabulary payoff density (0..15)
    let stop: HashSet<&str> = STOPWORDS.iter().copied().collect();
    let content: Vec<&str> = tokens
        .iter()
        .copied()
        .filter(|t| t.len() > 3 && !stop.contains(t))
        .collect();
    let uniq: HashSet<&str> = content.iter().copied().collect();
    let richness = uniq.len() as f64 / content.len().max(1) as f64;
    let payoff = ((7.0 + 8.0 * richness).round() as u32).min(15);

    let total = hook + energy + pace + payoff;
    let score = (58.0 + total as f64 * 0.41).round().clamp(64.0, 98.0) as u32;
    let mut bd = HashMap::new();
    bd.insert("hook".into(), hook);
    bd.insert("energy".into(), energy);
    bd.insert("pace".into(), pace);
    bd.insert("payoff".into(), payoff);
    (score, bd)
}

fn build_hook_title(text: &str, index: usize) -> String {
    let first = text
        .split(|c| c == '.' || c == '!' || c == '?')
        .next()
        .unwrap_or("")
        .trim();
    let words: Vec<&str> = first.split_whitespace().collect();
    let joined = if words.len() > 9 {
        format!("{}...", words[..9].join(" ").trim_end_matches([',', ';', ':']))
    } else {
        words.join(" ")
    };
    if joined.is_empty() {
        return format!("Highlight Clip #{}", index + 1);
    }
    let mut chars = joined.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
        None => format!("Highlight Clip #{}", index + 1),
    }
}

fn build_hashtags(text: &str) -> Vec<String> {
    let stop: HashSet<&str> = STOPWORDS.iter().copied().collect();
    let re = Regex::new(r"[a-zA-Z]{4,}").unwrap();
    let lower = text.to_lowercase();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for m in re.find_iter(&lower) {
        let w = m.as_str();
        if !stop.contains(w) {
            *counts.entry(w.to_string()).or_insert(0) += 1;
        }
    }
    let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
    pairs.sort_by(|a, b| b.1.cmp(&a.1));
    let mut tags = vec!["#shorts".to_string(), "#viral".to_string()];
    for (w, _) in pairs.into_iter().take(3) {
        tags.push(format!("#{w}"));
    }
    tags
}

fn target_bounds(duration: f64, preferred_length: &str) -> (f64, f64, f64) {
    let (mut min_d, mut ideal_d, mut max_d): (f64, f64, f64) = match preferred_length {
        "short" => (12.0, 22.0, 30.0),
        "long" => (50.0, 70.0, 90.0),
        _ => (26.0, 44.0, 60.0),
    };
    if duration < max_d * 1.45 && preferred_length != "short" {
        if duration >= 36.0 {
            min_d = min_d.min((duration * 0.24).max(12.0));
            ideal_d = ideal_d.min((duration * 0.34).max(16.0));
            max_d = max_d.min((duration * 0.45).max(22.0));
        } else {
            min_d = 8.0;
            ideal_d = (duration * 0.6).max(10.0);
            max_d = duration;
        }
    } else if duration < 45.0 {
        min_d = min_d.min((duration * 0.4).max(8.0));
        ideal_d = ideal_d.min((duration * 0.6).max(12.0));
        max_d = duration;
    }
    (min_d, ideal_d, max_d)
}

fn local_chat_url(base: &str) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(base.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !matches!(url.host_str()?, "localhost" | "127.0.0.1" | "[::1]")
        || !url.username().is_empty() || url.password().is_some()
        || url.query().is_some() || url.fragment().is_some()
    {
        return None;
    }
    if url.path() == "/" {
        url.set_path("/v1");
    }
    url.path_segments_mut().ok()?.pop_if_empty().extend(["chat", "completions"]);
    Some(url)
}

async fn try_llm_refine(
    summary: &str,
    clips: &mut [CuratedClip],
    provider: &str,
    api_key: &str,
    server_url: &str,
    server_model: &str,
) {
    if provider == "local" || clips.is_empty() {
        return;
    }
    let clip_payload: Vec<Value> = clips
        .iter()
        .map(|c| json!({ "index": c.index, "text": c.text.chars().take(420).collect::<String>() }))
        .collect();
    let prompt = format!(
        "You are an expert short-form video producer. Return a JSON array of objects with exact keys: \
\"index\" (int), \"title\" (<=8 words), \"hook_text\" (<=7 words uppercase), \"description\" (1 sentence), \
\"hashtags\" (list of 5 hashtags starting with #).\nContext:\n{}\n\nClips:\n{}",
        summary.chars().take(1800).collect::<String>(),
        serde_json::to_string(&clip_payload).unwrap_or_default()
    );

    let mut builder = reqwest::Client::builder().timeout(std::time::Duration::from_secs(20));
    if provider == "openai-local" {
        builder = builder.no_proxy().redirect(reqwest::redirect::Policy::none());
    }
    let client = match builder.build() {
        Ok(c) => c,
        Err(_) => return,
    };

    let raw_text = match provider {
        "gemini" if !api_key.is_empty() => {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:generateContent?key={api_key}"
            );
            let resp = client
                .post(url)
                .json(&json!({
                    "contents": [{"parts": [{"text": prompt}]}],
                    "generationConfig": {"responseMimeType": "application/json"}
                }))
                .send()
                .await;
            match resp {
                Ok(r) if r.status().is_success() => r
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| v["candidates"][0]["content"]["parts"][0]["text"].as_str().map(String::from))
                    .unwrap_or_default(),
                _ => return,
            }
        }
        "openai" | "openai-local" => {
            let (request, model) = if provider == "openai-local" {
                let Some(url) = local_chat_url(server_url) else { return };
                if server_model.trim().is_empty() {
                    return;
                }
                (client.post(url), server_model.trim())
            } else if !api_key.is_empty() {
                (client.post("https://api.openai.com/v1/chat/completions").bearer_auth(api_key), "gpt-4o-mini")
            } else {
                return;
            };
            let mut body = json!({
                "model": model,
                "messages": [{"role": "user", "content": prompt}]
            });
            if provider == "openai" {
                body["response_format"] = json!({"type": "json_object"});
            }
            let resp = request.json(&body).send().await;
            match resp {
                Ok(r) if r.status().is_success() => r
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| v["choices"][0]["message"]["content"].as_str().map(String::from))
                    .unwrap_or_default(),
                _ => return,
            }
        }
        "ollama" => {
            let url = format!("{}/api/generate", server_url.trim_end_matches('/'));
            let resp = client
                .post(url)
                .json(&json!({
                    "model": server_model,
                    "prompt": prompt,
                    "stream": false,
                    "format": "json"
                }))
                .send()
                .await;
            match resp {
                Ok(r) if r.status().is_success() => r
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| v["response"].as_str().map(String::from))
                    .unwrap_or_default(),
                _ => return,
            }
        }
        _ => return,
    };

    let Ok(parsed) = serde_json::from_str::<Value>(&raw_text) else {
        return;
    };
    let arr = parsed
        .as_array()
        .or_else(|| parsed["clips"].as_array())
        .or_else(|| parsed["results"].as_array());
    let Some(items) = arr else { return };

    for it in items {
        let Some(idx) = it["index"].as_u64() else { continue };
        if let Some(c) = clips.iter_mut().find(|x| x.index as u64 == idx) {
            if let Some(t) = it["title"].as_str() {
                if !t.is_empty() {
                    c.title = t.chars().take(80).collect();
                }
            }
            if let Some(h) = it["hook_text"].as_str() {
                if !h.is_empty() {
                    c.hook_text = h.chars().take(70).collect();
                }
            }
            if let Some(d) = it["description"].as_str() {
                if !d.is_empty() {
                    c.description = d.chars().take(220).collect();
                }
            }
            if let Some(tags) = it["hashtags"].as_array() {
                let mapped: Vec<String> = tags
                    .iter()
                    .filter_map(|v| v.as_str())
                    .take(5)
                    .map(|s| if s.starts_with('#') { s.to_string() } else { format!("#{s}") })
                    .collect();
                if !mapped.is_empty() {
                    c.hashtags = mapped;
                }
            }
        }
    }
}

pub async fn curate_clips(
    words: &[WordItem],
    wav_path: &Path,
    total_duration: f64,
    preferred_length: &str,
    max_clips: usize,
    ai_provider: &str,
    ai_api_key: &str,
    server_url: &str,
    server_model: &str,
) -> Vec<CuratedClip> {
    let rms = compute_rms_curve(wav_path, 0.25);

    if preferred_length == "original" || total_duration <= 24.0 {
        let text = words
            .iter()
            .map(|w| w.display_word.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let display_txt = if text.trim().is_empty() { "Full Video Highlight" } else { text.trim() };
        let (score, bd) = score_window(display_txt, words, 0.0, total_duration.max(1.0), &rms, 0.25);
        return vec![CuratedClip {
            clip_id: short_id(10),
            index: 0,
            title: build_hook_title(display_txt, 0),
            hook_text: build_hook_title(display_txt, 0),
            description: display_txt.chars().take(190).collect(),
            hashtags: build_hashtags(display_txt),
            viral_score: score,
            score_breakdown: bd,
            start: 0.0,
            end: ((total_duration.max(1.0)) * 1000.0).round() / 1000.0,
            words: words.to_vec(),
            text: display_txt.to_string(),
        }];
    }

    let sentences = group_sentences(words);
    if sentences.is_empty() {
        let chunk_dur = (total_duration / (max_clips.clamp(1, 3) as f64)).clamp(12.0, 30.0);
        let mut results = Vec::new();
        let mut t = 0.0;
        let mut idx = 0usize;
        while t < total_duration - 4.0 && idx < max_clips {
            let en = (t + chunk_dur).min(total_duration);
            let mut bd = HashMap::new();
            bd.insert("hook".into(), 20);
            bd.insert("energy".into(), 18);
            bd.insert("pace".into(), 17);
            bd.insert("payoff".into(), 10);
            results.push(CuratedClip {
                clip_id: short_id(10),
                index: idx,
                title: format!("Highlight Moment #{}", idx + 1),
                hook_text: format!("HIGHLIGHT MOMENT #{}", idx + 1),
                description: "Auto-selected visual highlight segment.".into(),
                hashtags: vec!["#shorts".into(), "#viral".into(), "#highlights".into(), "#clips".into(), "#reels".into()],
                viral_score: (86u32).saturating_sub(idx as u32 * 4).max(68),
                score_breakdown: bd,
                start: (t * 1000.0).round() / 1000.0,
                end: (en * 1000.0).round() / 1000.0,
                words: Vec::new(),
                text: String::new(),
            });
            t = en;
            idx += 1;
        }
        return results;
    }

    let (min_d, ideal_d, max_d) = target_bounds(total_duration, preferred_length);
    struct Cand {
        start: f64,
        end: f64,
        score: u32,
        adj_score: f64,
        bd: HashMap<String, u32>,
        words: Vec<WordItem>,
        text: String,
    }
    let mut cands: Vec<Cand> = Vec::new();

    for i in 0..sentences.len() {
        let s_start = sentences[i].start;
        let mut win_words = Vec::new();
        let mut win_texts = Vec::new();
        for j in i..sentences.len() {
            win_words.extend_from_slice(&sentences[j].words);
            win_texts.push(sentences[j].text.as_str());
            let s_end = sentences[j].end;
            let dur = s_end - s_start;
            if dur < min_d {
                continue;
            }
            if dur > max_d && j > i {
                break;
            }
            let text = win_texts.join(" ");
            let (score, bd) = score_window(&text, &win_words, s_start, s_end, &rms, 0.25);
            let dur_bonus = 3.0 - ((dur - ideal_d).abs() / (ideal_d * 0.45).max(6.0) * 3.0).min(3.0);
            let mut adj = score as f64 + dur_bonus;
            if i > 0 && (sentences[i].start - sentences[i - 1].end) >= 0.8 {
                adj += 2.5;
            }
            cands.push(Cand {
                start: (s_start - 0.15).max(0.0),
                end: (s_end + 0.25).min(total_duration),
                score,
                adj_score: adj,
                bd,
                words: win_words.clone(),
                text,
            });
            if dur >= max_d {
                break;
            }
        }
    }

    if cands.is_empty() {
        let text = words.iter().map(|w| w.display_word.as_str()).collect::<Vec<_>>().join(" ");
        let (score, bd) = score_window(&text, words, 0.0, total_duration, &rms, 0.25);
        cands.push(Cand {
            start: (words[0].start - 0.15).max(0.0),
            end: (words.last().unwrap().end + 0.25).min(total_duration),
            score,
            adj_score: score as f64,
            bd,
            words: words.to_vec(),
            text,
        });
    }

    cands.sort_by(|a, b| b.adj_score.partial_cmp(&a.adj_score).unwrap_or(std::cmp::Ordering::Equal));

    let mut selected: Vec<Cand> = Vec::new();
    for cand in cands {
        if selected.len() >= max_clips {
            break;
        }
        let overlaps = selected.iter().any(|s| {
            let inter = (cand.end.min(s.end) - cand.start.max(s.start)).max(0.0);
            let min_len = (cand.end - cand.start).min(s.end - s.start).max(1.0);
            inter > 0.15 * min_len
        });
        if !overlaps {
            selected.push(cand);
        }
    }
    selected.sort_by(|a, b| b.score.cmp(&a.score));

    let mut clips: Vec<CuratedClip> = selected
        .into_iter()
        .enumerate()
        .map(|(idx, c)| {
            let title = build_hook_title(&c.text, idx);
            let desc = if c.text.chars().count() > 190 {
                format!("{}...", c.text.chars().take(187).collect::<String>())
            } else {
                c.text.clone()
            };
            CuratedClip {
                clip_id: short_id(10),
                index: idx,
                hook_text: title.clone(),
                title,
                description: desc,
                hashtags: build_hashtags(&c.text),
                viral_score: c.score,
                score_breakdown: c.bd,
                start: (c.start * 1000.0).round() / 1000.0,
                end: (c.end * 1000.0).round() / 1000.0,
                words: c.words,
                text: c.text,
            }
        })
        .collect();

    if ai_provider != "local" {
        let summary: String = words
            .iter()
            .take(250)
            .map(|w| w.display_word.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        try_llm_refine(&summary, &mut clips, ai_provider, ai_api_key, server_url, server_model).await;
    }

    clips
}

#[cfg(test)]
mod local_server_tests {
    use super::*;
    use crate::models::AppSettings;
    use axum::{
        http::{HeaderMap, StatusCode},
        routing::post,
        Json, Router,
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[test]
    fn old_settings_preserve_ollama_and_leave_the_new_model_unset() {
        let settings: AppSettings =
            serde_json::from_value(json!({"ai_provider":"ollama","ollama_model":"legacy"}))
                .unwrap();
        assert_eq!(settings.ai_provider, "ollama");
        assert_eq!(settings.ollama_model, "legacy");
        assert!(settings.compatible_model.is_empty());
        assert_eq!(AppSettings::default().ai_provider, "local");
    }

    #[test]
    fn normalize_local_chat_paths_only() {
        for raw in ["http://localhost:1234", "http://localhost:1234/v1/"] {
            assert_eq!(
                local_chat_url(raw).unwrap().as_str(),
                "http://localhost:1234/v1/chat/completions"
            );
        }
        assert_eq!(
            local_chat_url("http://[::1]/api/v1").unwrap().path(),
            "/api/v1/chat/completions"
        );
        for raw in [
            "https://example.org",
            "http://user@localhost",
            "http://localhost?key=x",
            "file:///video",
            "http://localhost/#hash",
        ] {
            assert!(local_chat_url(raw).is_none());
        }
    }

    #[tokio::test]
    async fn metadata_only_and_no_cloud_key_or_retry() {
        let count = Arc::new(AtomicUsize::new(0));
        let calls = count.clone();
        let api = Router::new().route(
            "/v1/chat/completions",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    assert!(!headers.contains_key("authorization"));
                    assert!(body["messages"][0]["content"]
                        .as_str()
                        .unwrap()
                        .contains("Bonjour 🌍"));
                    assert!(body.get("response_format").is_none());
                    let answer = match body["model"].as_str() {
                        Some("local/demo") => r#"[{"index":1,"title":"New title","start":99}]"#,
                        Some("invalid") => "not JSON",
                        _ => return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({}))),
                    };
                    (
                        StatusCode::OK,
                        Json(json!({"choices":[{"message":{"content":answer}}]})),
                    )
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/", listener.local_addr().unwrap());
        let task = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
        for model in ["local/demo", "invalid", "unavailable", ""] {
            let mut clips = [CuratedClip {
                clip_id: "clip".into(),
                index: 1,
                title: "Local".into(),
                text: "Bonjour 🌍".into(),
                start: 3.0,
                end: 14.0,
                viral_score: 42,
                words: vec![],
                hashtags: vec![],
                score_breakdown: HashMap::new(),
                hook_text: String::new(),
                description: String::new(),
            }];
            try_llm_refine(
                "summary",
                &mut clips,
                "openai-local",
                "other-provider",
                &url,
                model,
            )
            .await;
            assert_eq!(
                clips[0].title,
                if model == "local/demo" {
                    "New title"
                } else {
                    "Local"
                }
            );
            assert_eq!(
                (clips[0].start, clips[0].end, clips[0].viral_score),
                (3.0, 14.0, 42)
            );
        }
        task.abort();
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }
}
