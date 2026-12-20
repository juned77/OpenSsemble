use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static IO_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static DATA_DIR_CACHE: OnceLock<PathBuf> = OnceLock::new();

fn io_lock() -> &'static Mutex<()> {
    IO_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn now_ts() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn short_id(len: usize) -> String {
    let s = uuid::Uuid::new_v4().simple().to_string();
    s[..len.min(s.len())].to_string()
}

/// Uses `<cwd>/data` when run inside a workspace containing `./data`,
/// otherwise OS app-data dir (`~/Library/Application Support/OpenSsemble/data`,
/// `%APPDATA%/OpenSsemble/data`, or `~/.local/share/OpenSsemble/data`).
pub fn data_dir() -> PathBuf {
    DATA_DIR_CACHE
        .get_or_init(|| {
            if let Ok(env_dir) = std::env::var("OPENSSEMBLE_DATA_DIR") {
                let p = PathBuf::from(env_dir);
                let _ = ensure_subdirs(&p);
                return p;
            }
            let cwd_data = std::env::current_dir()
                .map(|c| c.join("data"))
                .unwrap_or_else(|_| PathBuf::from("data"));
            if cwd_data.is_dir() {
                let _ = ensure_subdirs(&cwd_data);
                return cwd_data;
            }
            let base = dirs::data_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("OpenSsemble")
                .join("data");
            let _ = ensure_subdirs(&base);
            base
        })
        .clone()
}

fn ensure_subdirs(root: &Path) -> std::io::Result<()> {
    for sub in [
        "uploads",
        "downloads",
        "jobs",
        "assets",
        "tools",
        "models",
        "bin",
    ] {
        fs::create_dir_all(root.join(sub))?;
    }
    Ok(())
}

pub fn uploads_dir() -> PathBuf {
    data_dir().join("uploads")
}
pub fn downloads_dir() -> PathBuf {
    data_dir().join("downloads")
}
pub fn jobs_dir() -> PathBuf {
    data_dir().join("jobs")
}
pub fn assets_dir() -> PathBuf {
    data_dir().join("assets")
}
pub fn tools_dir() -> PathBuf {
    data_dir().join("tools")
}
pub fn models_dir() -> PathBuf {
    data_dir().join("models")
}
pub fn local_bin_dir() -> PathBuf {
    data_dir().join("bin")
}
pub fn channels_file() -> PathBuf {
    data_dir().join("channels.json")
}
pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn job_dir(job_id: &str) -> PathBuf {
    let p = jobs_dir().join(job_id);
    let _ = fs::create_dir_all(&p);
    p
}

pub fn resolve_media_url(path: &Path) -> String {
    let root = data_dir().canonicalize().unwrap_or_else(|_| data_dir());
    let abs = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if let Ok(rel) = abs.strip_prefix(&root) {
        let mut s = String::from("/media/");
        let mut first = true;
        for c in rel.components() {
            if !first {
                s.push('/');
            }
            first = false;
            s.push_str(&c.as_os_str().to_string_lossy());
        }
        return s;
    }
    String::new()
}

pub fn aspect_dimensions(aspect: &str) -> (u32, u32) {
    match aspect {
        "1:1" => (1080, 1080),
        "16:9" => (1920, 1080),
        _ => (1080, 1920),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BRollOverlay {
    pub asset_path: String,
    pub asset_url: String,
    pub start: f64,
    pub end: f64,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipStyleConfig {
    pub template: String,
    pub aspect_ratio: String,
    pub crop_mode: String,
    pub facecam_corner: String,
    pub words_per_line: usize,
    pub font_scale: f64,
    pub caption_position: String,
    pub primary_color: String,
    pub highlight_color: String,
    pub ai_emojis: bool,
    pub auto_cut: bool,
    pub auto_zoom: bool,
    pub color_filter: String,
    pub hook_title_overlay: bool,
    pub cta_text: String,
    pub end_screen_text: String,
    pub bg_music: String,
    pub bg_music_volume: f64,
    pub custom_music_path: Option<String>,
    pub underlay_video: String,
    pub custom_underlay_path: Option<String>,
    pub broll_overlays: Vec<BRollOverlay>,
}

impl Default for ClipStyleConfig {
    fn default() -> Self {
        Self {
            template: "hormozi".into(),
            aspect_ratio: "9:16".into(),
            crop_mode: "auto".into(),
            facecam_corner: "auto".into(),
            words_per_line: 3,
            font_scale: 1.0,
            caption_position: "bottom".into(),
            primary_color: "#FFFFFF".into(),
            highlight_color: "#FFE600".into(),
            ai_emojis: true,
            auto_cut: true,
            auto_zoom: true,
            color_filter: "none".into(),
            hook_title_overlay: true,
            cta_text: String::new(),
            end_screen_text: String::new(),
            bg_music: "none".into(),
            bg_music_volume: 0.12,
            custom_music_path: None,
            underlay_video: "none".into(),
            custom_underlay_path: None,
            broll_overlays: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WordItem {
    pub id: String,
    pub word: String,
    pub display_word: String,
    pub start: f64,
    pub end: f64,
    pub probability: f64,
    pub deleted: bool,
}

impl Default for WordItem {
    fn default() -> Self {
        Self {
            id: short_id(8),
            word: String::new(),
            display_word: String::new(),
            start: 0.0,
            end: 0.0,
            probability: 1.0,
            deleted: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipItem {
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
    pub duration: f64,
    pub raw_duration: f64,
    pub words: Vec<WordItem>,
    pub style: ClipStyleConfig,
    pub video_url: String,
    pub srt_url: String,
    pub vtt_url: String,
    pub thumb_url: String,
    pub updated_at: f64,
}

impl Default for ClipItem {
    fn default() -> Self {
        Self {
            clip_id: short_id(10),
            index: 0,
            title: String::new(),
            hook_text: String::new(),
            description: String::new(),
            hashtags: Vec::new(),
            viral_score: 0,
            score_breakdown: HashMap::new(),
            start: 0.0,
            end: 0.0,
            duration: 0.0,
            raw_duration: 0.0,
            words: Vec::new(),
            style: ClipStyleConfig::default(),
            video_url: String::new(),
            srt_url: String::new(),
            vtt_url: String::new(),
            thumb_url: String::new(),
            updated_at: now_ts(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct JobCreateRequest {
    pub source_type: String,
    pub url: Option<String>,
    pub upload_id: Option<String>,
    pub upload_path: Option<String>,
    pub title: Option<String>,
    pub timeframe_start: Option<f64>,
    pub timeframe_end: Option<f64>,
    pub audio_language_track: Option<String>,
    pub video_mode: String,
    pub preferred_length: String,
    pub max_clips: usize,
    pub whisper_model: String,
    pub spoken_language: String,
    pub translate_to: Option<String>,
    pub style: ClipStyleConfig,
    pub ai_provider: Option<String>,
    pub ai_api_key: Option<String>,
}

impl Default for JobCreateRequest {
    fn default() -> Self {
        Self {
            source_type: "demo".into(),
            url: None,
            upload_id: None,
            upload_path: None,
            title: None,
            timeframe_start: None,
            timeframe_end: None,
            audio_language_track: None,
            video_mode: "talking".into(),
            preferred_length: "medium".into(),
            max_clips: 4,
            whisper_model: "base".into(),
            spoken_language: "auto".into(),
            translate_to: None,
            style: ClipStyleConfig::default(),
            ai_provider: None,
            ai_api_key: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ClipUpdateRequest {
    pub title: Option<String>,
    pub hook_text: Option<String>,
    pub description: Option<String>,
    pub hashtags: Option<Vec<String>>,
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub words: Option<Vec<WordItem>>,
    pub style: Option<ClipStyleConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct JobRecord {
    pub job_id: String,
    pub status: String,
    pub stage: String,
    pub progress: u32,
    pub message: String,
    pub error: Option<String>,
    pub created_at: f64,
    pub updated_at: f64,
    pub source_type: String,
    pub source_title: String,
    pub source_url: Option<String>,
    pub source_path: Option<String>,
    pub source_duration: f64,
    pub source_width: u32,
    pub source_height: u32,
    pub source_fps: f64,
    pub detected_language: String,
    pub translated_to: Option<String>,
    pub video_mode: String,
    pub preferred_length: String,
    pub max_clips: usize,
    pub whisper_model: String,
    pub default_style: ClipStyleConfig,
    pub clips: Vec<ClipItem>,
}

impl Default for JobRecord {
    fn default() -> Self {
        Self {
            job_id: short_id(10),
            status: "queued".into(),
            stage: "Queued".into(),
            progress: 0,
            message: "Waiting to start...".into(),
            error: None,
            created_at: now_ts(),
            updated_at: now_ts(),
            source_type: "demo".into(),
            source_title: "Untitled Video".into(),
            source_url: None,
            source_path: None,
            source_duration: 0.0,
            source_width: 0,
            source_height: 0,
            source_fps: 30.0,
            detected_language: "en".into(),
            translated_to: None,
            video_mode: "talking".into(),
            preferred_length: "medium".into(),
            max_clips: 4,
            whisper_model: "base".into(),
            default_style: ClipStyleConfig::default(),
            clips: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChannelVideo {
    pub video_id: String,
    pub title: String,
    pub url: String,
    pub published: String,
    pub thumbnail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ChannelRecord {
    pub channel_id: String,
    pub name: String,
    pub url: String,
    pub feed_url: String,
    pub min_viral_score: u32,
    pub preferred_length: String,
    pub video_mode: String,
    pub template: String,
    pub last_checked: Option<f64>,
    pub latest_videos: Vec<ChannelVideo>,
    pub created_at: f64,
}

impl Default for ChannelRecord {
    fn default() -> Self {
        Self {
            channel_id: short_id(10),
            name: String::new(),
            url: String::new(),
            feed_url: String::new(),
            min_viral_score: 75,
            preferred_length: "medium".into(),
            video_mode: "talking".into(),
            template: "hormozi".into(),
            last_checked: None,
            latest_videos: Vec::new(),
            created_at: now_ts(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub ai_provider: String,
    pub gemini_api_key: String,
    pub openai_api_key: String,
    pub ollama_url: String,
    pub ollama_model: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ai_provider: "local".into(),
            gemini_api_key: String::new(),
            openai_api_key: String::new(),
            ollama_url: "http://localhost:11434".into(),
            ollama_model: "llama3.2".into(),
        }
    }
}

pub fn save_job(job: &mut JobRecord) {
    job.updated_at = now_ts();
    let dir = job_dir(&job.job_id);
    let path = dir.join("job.json");
    let tmp = dir.join("job.json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(job) {
        let _g = io_lock().lock().unwrap_or_else(|e| e.into_inner());
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

pub fn load_job(job_id: &str) -> Option<JobRecord> {
    let path = jobs_dir().join(job_id).join("job.json");
    let _g = io_lock().lock().unwrap_or_else(|e| e.into_inner());
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn list_jobs() -> Vec<JobRecord> {
    let mut records = Vec::new();
    let root = jobs_dir();
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    if let Some(rec) = load_job(name) {
                        records.push(rec);
                    }
                }
            }
        }
    }
    records.sort_by(|a, b| {
        b.created_at
            .partial_cmp(&a.created_at)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    records
}

pub fn delete_job_files(job_id: &str) -> bool {
    let target = jobs_dir().join(job_id);
    if target.is_dir() {
        fs::remove_dir_all(target).is_ok()
    } else {
        false
    }
}

pub fn load_channels() -> Vec<ChannelRecord> {
    let path = channels_file();
    let _g = io_lock().lock().unwrap_or_else(|e| e.into_inner());
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_channels(channels: &[ChannelRecord]) {
    let path = channels_file();
    let tmp = path.with_extension("json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(channels) {
        let _g = io_lock().lock().unwrap_or_else(|e| e.into_inner());
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

pub fn load_settings() -> AppSettings {
    let path = settings_file();
    let _g = io_lock().lock().unwrap_or_else(|e| e.into_inner());
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) {
    let path = settings_file();
    let tmp = path.with_extension("json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _g = io_lock().lock().unwrap_or_else(|e| e.into_inner());
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}
