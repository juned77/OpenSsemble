use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::bins::{apply_whisper_lib_env, ensure_whisper_model, ffmpeg_bin, whisper_bin};
use crate::models::{short_id, WordItem};

pub fn extract_wav_16k(video_path: &Path, wav_path: &Path) -> Result<()> {
    if let Some(p) = wav_path.parent() {
        fs::create_dir_all(p)?;
    }
    let out = Command::new(ffmpeg_bin())
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(video_path)
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(wav_path)
        .output()
        .context("Failed to extract 16kHz WAV via ffmpeg")?;
    if !out.status.success() {
        return Err(anyhow!(
            "ffmpeg WAV extraction failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

pub async fn transcribe_media<F>(
    wav_path: &Path,
    model_size: &str,
    spoken_language: &str,
    on_download: F,
) -> Result<(Vec<WordItem>, String)>
where
    F: FnMut(u64, u64) + Send,
{
    let w_bin = whisper_bin().ok_or_else(|| {
        anyhow!("whisper-cli not found. Install whisper-cpp (brew install whisper-cpp) or place it in src-tauri/resources/bin/.")
    })?;
    let model_path = ensure_whisper_model(model_size, on_download).await?;
    let wav_owned = wav_path.to_path_buf();
    let lang = spoken_language.trim().to_string();

    tokio::task::spawn_blocking(move || {
        let out_prefix = wav_owned.with_extension("whisper_out");
        let out_json = std::path::PathBuf::from(format!("{}.json", out_prefix.display()));
        let _ = fs::remove_file(&out_json);

        let mut cmd = Command::new(&w_bin);
        apply_whisper_lib_env(&mut cmd, &w_bin);
        cmd.arg("-m")
            .arg(&model_path)
            .arg("-f")
            .arg(&wav_owned)
            .arg("-ojf")
            .arg("-of")
            .arg(&out_prefix)
            .arg("-np");
        if !lang.is_empty() && lang != "auto" {
            cmd.arg("-l").arg(&lang);
        } else {
            cmd.arg("-l").arg("auto");
        }

        let out = cmd.output().context("Failed to execute whisper-cli")?;
        if !out.status.success() || !out_json.is_file() {
            return Err(anyhow!(
                "whisper-cli failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }

        let raw = fs::read_to_string(&out_json)?;
        let _ = fs::remove_file(&out_json);
        let parsed: Value = serde_json::from_str(&raw).context("Invalid whisper-cli JSON")?;

        let detected = parsed["result"]["language"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(if !lang.is_empty() && lang != "auto" {
                &lang
            } else {
                "en"
            })
            .to_string();

        let words = parse_whisper_words(&parsed);
        Ok((words, detected))
    })
    .await?
}

fn parse_whisper_words(parsed: &Value) -> Vec<WordItem> {
    let mut words: Vec<WordItem> = Vec::new();
    let Some(segments) = parsed["transcription"].as_array() else {
        return words;
    };

    for seg in segments {
        let seg_from = seg["offsets"]["from"].as_f64().unwrap_or(0.0) / 1000.0;
        let seg_to = seg["offsets"]["to"].as_f64().unwrap_or(seg_from + 0.4) / 1000.0;
        let mut seg_words: Vec<WordItem> = Vec::new();

        if let Some(tokens) = seg["tokens"].as_array() {
            for tok in tokens {
                let raw_text = tok["text"].as_str().unwrap_or("");
                if raw_text.is_empty() {
                    continue;
                }
                let trimmed = raw_text.trim();
                // Skip whisper special control tokens like [_BEG_], [_TT_123], <|en|>
                if trimmed.is_empty()
                    || (trimmed.starts_with('[') && trimmed.ends_with(']'))
                    || (trimmed.starts_with('<') && trimmed.ends_with('>'))
                {
                    continue;
                }
                let t_from = tok["offsets"]["from"].as_f64().unwrap_or(seg_from * 1000.0) / 1000.0;
                let t_to = tok["offsets"]["to"].as_f64().unwrap_or(t_from * 1000.0 + 80.0) / 1000.0;
                let prob = tok["p"].as_f64().unwrap_or(1.0);

                let starts_new = raw_text.starts_with(' ')
                    || raw_text.starts_with('\n')
                    || seg_words.is_empty()
                    || matches!(trimmed, "." | "," | "!" | "?" | ";" | ":" | "'s" | "n't" | "'re" | "'ve" | "'ll" | "'d" | "'m")
                        && false;

                if !starts_new && !seg_words.is_empty() {
                    // Join sub-word BPE piece or trailing punctuation onto previous word
                    let prev = seg_words.last_mut().unwrap();
                    prev.word.push_str(trimmed);
                    prev.display_word.push_str(trimmed);
                    prev.end = prev.end.max(t_to).max(prev.start + 0.04);
                } else {
                    let clean = trimmed.to_string();
                    seg_words.push(WordItem {
                        id: short_id(8),
                        word: clean.clone(),
                        display_word: clean,
                        start: round3(t_from.max(0.0)),
                        end: round3(t_to.max(t_from + 0.04)),
                        probability: round3(prob),
                        deleted: false,
                    });
                }
            }
        }

        // Fallback if token timestamps were missing
        if seg_words.is_empty() {
            let txt = seg["text"].as_str().unwrap_or("").trim();
            let toks: Vec<&str> = txt.split_whitespace().collect();
            if !toks.is_empty() {
                let dur = (seg_to - seg_from).max(0.2);
                let step = dur / toks.len() as f64;
                for (i, t) in toks.iter().enumerate() {
                    let st = seg_from + i as f64 * step;
                    seg_words.push(WordItem {
                        id: short_id(8),
                        word: (*t).to_string(),
                        display_word: (*t).to_string(),
                        start: round3(st.max(0.0)),
                        end: round3((st + step).max(st + 0.05)),
                        probability: 1.0,
                        deleted: false,
                    });
                }
            }
        }

        // Filter accidental punctuation-only orphan tokens
        for w in seg_words {
            if w.display_word.chars().any(|c| c.is_alphanumeric()) {
                words.push(w);
            } else if let Some(last) = words.last_mut() {
                last.word.push_str(&w.word);
                last.display_word.push_str(&w.display_word);
            }
        }
    }
    words
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub async fn translate_words(
    words: Vec<WordItem>,
    target_lang: &str,
    source_lang: &str,
) -> Vec<WordItem> {
    let tgt = target_lang.trim();
    if words.is_empty() || tgt.is_empty() || tgt.eq_ignore_ascii_case("none") || tgt.eq_ignore_ascii_case(source_lang) {
        return words;
    }

    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
    {
        Ok(c) => c,
        Err(_) => return words,
    };

    // Group into short phrase chunks (<=7 words or sentence punctuation)
    let mut chunks: Vec<Vec<WordItem>> = Vec::new();
    let mut cur: Vec<WordItem> = Vec::new();
    for w in &words {
        cur.push(w.clone());
        let ends_p = w.word.ends_with('.') || w.word.ends_with('!') || w.word.ends_with('?') || w.word.ends_with(',');
        if cur.len() >= 7 || ends_p {
            chunks.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }

    let mut out: Vec<WordItem> = Vec::new();
    for chunk in chunks {
        let src_text = chunk
            .iter()
            .map(|w| w.display_word.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let encoded = urlencoding::encode(&src_text);
        let url = format!(
            "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={}&dt=t&q={encoded}",
            urlencoding::encode(tgt)
        );

        let translated = match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => match resp.json::<Value>().await {
                Ok(v) => v[0]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|seg| seg[0].as_str())
                            .collect::<String>()
                    })
                    .unwrap_or_default(),
                Err(_) => String::new(),
            },
            _ => String::new(),
        };

        let tr_tokens: Vec<&str> = translated.split_whitespace().collect();
        if tr_tokens.is_empty() {
            out.extend(chunk);
            continue;
        }
        let c_start = chunk[0].start;
        let c_end = chunk.last().map(|w| w.end).unwrap_or(c_start + 0.3).max(c_start + 0.12);
        let total_chars: usize = tr_tokens.iter().map(|t| t.chars().count()).sum::<usize>().max(1);
        let mut cursor = c_start;
        for (i, tok) in tr_tokens.iter().enumerate() {
            let frac = tok.chars().count() as f64 / total_chars as f64;
            let dur = (c_end - c_start) * frac;
            let en = if i + 1 == tr_tokens.len() {
                c_end
            } else {
                (cursor + dur).max(cursor + 0.05).min(c_end)
            };
            out.push(WordItem {
                id: short_id(8),
                word: (*tok).to_string(),
                display_word: (*tok).to_string(),
                start: round3(cursor),
                end: round3(en),
                probability: 1.0,
                deleted: false,
            });
            cursor = en;
        }
    }

    if out.is_empty() {
        words
    } else {
        out
    }
}
