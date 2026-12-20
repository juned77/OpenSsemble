use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use serde_json::Value;
use std::process::Command;

use crate::bins::{ensure_yt_dlp_bin, js_runtime_arg};
use crate::models::{load_channels, now_ts, save_channels, short_id, ChannelRecord, ChannelVideo};

fn extract_channel_id(url: &str) -> String {
    Regex::new(r"channel/(UC[\w-]+)")
        .ok()
        .and_then(|re| re.captures(url))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_default()
}

fn parse_rss(xml: &str, limit: usize) -> (String, Vec<ChannelVideo>) {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut channel_title = String::new();
    let mut in_entry = false;
    let mut current_tag = String::new();
    let mut cur_vid = ChannelVideo::default();
    let mut videos = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "entry" {
                    in_entry = true;
                    cur_vid = ChannelVideo::default();
                } else if in_entry && name == "link" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"href" {
                            cur_vid.url = String::from_utf8_lossy(&attr.value).to_string();
                        }
                    }
                }
                current_tag = name;
            }
            Ok(Event::Empty(e)) => {
                if in_entry && e.name().as_ref() == b"link" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"href" {
                            cur_vid.url = String::from_utf8_lossy(&attr.value).to_string();
                        }
                    }
                }
            }
            Ok(Event::Text(e)) => {
                let txt = e.unescape().map(|s| s.to_string()).unwrap_or_default();
                if !in_entry && current_tag == "title" && channel_title.is_empty() {
                    channel_title = txt;
                } else if in_entry {
                    match current_tag.as_str() {
                        "yt:videoId" | "videoId" => cur_vid.video_id = txt,
                        "title" => cur_vid.title = txt,
                        "published" => cur_vid.published = txt,
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if name == "entry" && in_entry {
                    in_entry = false;
                    if cur_vid.url.is_empty() && !cur_vid.video_id.is_empty() {
                        cur_vid.url = format!("https://www.youtube.com/watch?v={}", cur_vid.video_id);
                    }
                    if !cur_vid.video_id.is_empty() {
                        cur_vid.thumbnail = format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", cur_vid.video_id);
                    }
                    if videos.len() < limit {
                        videos.push(cur_vid.clone());
                    }
                }
                current_tag.clear();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    (channel_title, videos)
}

async fn resolve_via_ytdlp(url: &str, limit: usize) -> (String, String, Vec<ChannelVideo>) {
    let Ok(bin) = ensure_yt_dlp_bin().await else {
        return (url.into(), String::new(), Vec::new());
    };
    let mut target = url.trim_end_matches('/').to_string();
    if target.contains("youtube.com/@") && !target.ends_with("/videos") {
        target.push_str("/videos");
    }

    tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(bin);
        cmd.args([
            "--flat-playlist",
            "--playlist-end",
            &limit.to_string(),
            "--dump-single-json",
            "--no-warnings",
        ]);
        if let Some(jsr) = js_runtime_arg() {
            cmd.arg("--js-runtimes").arg(jsr);
        }
        cmd.arg(&target);
        let Ok(out) = cmd.output() else {
            return (target, String::new(), Vec::new());
        };
        if !out.status.success() {
            return (target, String::new(), Vec::new());
        }
        let Ok(info) = serde_json::from_slice::<Value>(&out.stdout) else {
            return (target, String::new(), Vec::new());
        };
        let name = info["channel"]
            .as_str()
            .or_else(|| info["uploader"].as_str())
            .or_else(|| info["title"].as_str())
            .unwrap_or(&target)
            .to_string();
        let cid = info["channel_id"].as_str().unwrap_or("").to_string();
        let feed = if cid.is_empty() {
            String::new()
        } else {
            format!("https://www.youtube.com/feeds/videos.xml?channel_id={cid}")
        };
        let mut videos = Vec::new();
        if let Some(entries) = info["entries"].as_array() {
            for ent in entries.iter().take(limit) {
                let vid = ent["id"].as_str().unwrap_or("").to_string();
                let mut href = ent["url"].as_str().unwrap_or("").to_string();
                if !href.starts_with("http") && !vid.is_empty() {
                    href = format!("https://www.youtube.com/watch?v={vid}");
                }
                videos.push(ChannelVideo {
                    thumbnail: if vid.is_empty() {
                        String::new()
                    } else {
                        format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg")
                    },
                    video_id: vid,
                    title: ent["title"].as_str().unwrap_or("Untitled").to_string(),
                    url: href,
                    published: ent["upload_date"].as_str().unwrap_or("").to_string(),
                });
            }
        }
        (name, feed, videos)
    })
    .await
    .unwrap_or_else(|_| (url.into(), String::new(), Vec::new()))
}

async fn fetch_rss(feed_url: &str, limit: usize) -> Option<(String, Vec<ChannelVideo>)> {
    if feed_url.is_empty() {
        return None;
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()?;
    let resp = client.get(feed_url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let xml = resp.text().await.ok()?;
    let (title, vids) = parse_rss(&xml, limit);
    if vids.is_empty() && title.is_empty() {
        None
    } else {
        Some((title, vids))
    }
}

pub async fn add_channel(
    url: String,
    min_viral_score: u32,
    preferred_length: String,
    video_mode: String,
    template: String,
) -> ChannelRecord {
    let cid = extract_channel_id(&url);
    let mut feed_url = if cid.is_empty() {
        String::new()
    } else {
        format!("https://www.youtube.com/feeds/videos.xml?channel_id={cid}")
    };
    let (name, latest_videos) = if let Some((t, v)) = fetch_rss(&feed_url, 5).await {
        (t, v)
    } else {
        let (n, f, v) = resolve_via_ytdlp(&url, 5).await;
        if !f.is_empty() {
            feed_url = f;
        }
        (n, v)
    };

    let rec = ChannelRecord {
        channel_id: short_id(10),
        name,
        url,
        feed_url,
        min_viral_score,
        preferred_length,
        video_mode,
        template,
        last_checked: Some(now_ts()),
        latest_videos,
        created_at: now_ts(),
    };
    let mut all = load_channels();
    all.insert(0, rec.clone());
    save_channels(&all);
    rec
}

pub async fn check_channel(channel_id: &str) -> Option<ChannelRecord> {
    let mut all = load_channels();
    let idx = all.iter().position(|c| c.channel_id == channel_id)?;
    let url = all[idx].url.clone();
    let feed = all[idx].feed_url.clone();

    if let Some((t, v)) = fetch_rss(&feed, 5).await {
        if !t.is_empty() {
            all[idx].name = t;
        }
        all[idx].latest_videos = v;
    } else {
        let (n, f, v) = resolve_via_ytdlp(&url, 5).await;
        if !n.is_empty() {
            all[idx].name = n;
        }
        if !f.is_empty() {
            all[idx].feed_url = f;
        }
        if !v.is_empty() {
            all[idx].latest_videos = v;
        }
    }
    all[idx].last_checked = Some(now_ts());
    let updated = all[idx].clone();
    save_channels(&all);
    Some(updated)
}

pub fn remove_channel(channel_id: &str) -> bool {
    let all = load_channels();
    let kept: Vec<ChannelRecord> = all
        .into_iter()
        .filter(|c| c.channel_id != channel_id)
        .collect();
    let deleted = kept.len() != load_channels().len();
    if deleted {
        save_channels(&kept);
    }
    deleted
}
