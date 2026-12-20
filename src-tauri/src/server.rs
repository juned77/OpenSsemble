use axum::{
    extract::{DefaultBodyLimit, Multipart, Path as AxumPath},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

use crate::automation::{add_channel, check_channel, remove_channel};
use crate::bins::{
    check_binary_ok, check_whisper_ok, ffmpeg_bin, has_videotoolbox, js_runtime_arg, yt_dlp_bin,
};
use crate::curator::curate_clips;
use crate::ingest::{download_url, ensure_builtin_assets, generate_demo_video, probe_media, probe_url};
use crate::models::{
    data_dir, delete_job_files, downloads_dir, job_dir, list_jobs, load_channels, load_job,
    load_settings, now_ts, resolve_media_url, save_job, save_settings, short_id, tools_dir,
    uploads_dir, AppSettings, ClipItem, ClipStyleConfig, ClipUpdateRequest, JobCreateRequest,
    JobRecord,
};
use crate::renderer::render_clip;
use crate::transcribe::{extract_wav_16k, transcribe_media, translate_words};

const INDEX_HTML: &str = include_str!("../../ui/index.html");
const STYLES_CSS: &str = include_str!("../../ui/styles.css");
const APP_JS: &str = include_str!("../../ui/app.js");
const APP_ICON: &[u8] = include_bytes!("../../ui/assets/app-icon.png");
const HERO_STUDIO: &[u8] = include_bytes!("../../ui/assets/hero-studio.jpg");
const MODE_TALKING: &[u8] = include_bytes!("../../ui/assets/mode-talking.jpg");
const MODE_SPORTS: &[u8] = include_bytes!("../../ui/assets/mode-sports.jpg");
const MODE_GAME: &[u8] = include_bytes!("../../ui/assets/mode-game.jpg");

pub fn build_router() -> Router {
    let media_dir = data_dir();
    Router::new()
        .route("/", get(serve_index))
        .route("/static/styles.css", get(serve_css))
        .route("/static/app.js", get(serve_js))
        .route("/static/assets/app-icon.png", get(serve_icon))
        .route("/static/assets/hero-studio.jpg", get(serve_hero))
        .route("/static/assets/mode-talking.jpg", get(serve_talking))
        .route("/static/assets/mode-sports.jpg", get(serve_sports))
        .route("/static/assets/mode-game.jpg", get(serve_game))
        .route("/favicon.ico", get(serve_icon))
        .route("/api/health", get(api_health))
        .route("/api/probe-url", post(api_probe_url))
        .route("/api/upload", post(api_upload_source))
        .route("/api/assets/upload", post(api_upload_asset))
        .route("/api/jobs/create", post(api_create_job))
        .route("/api/jobs", get(api_list_jobs))
        .route("/api/jobs/{job_id}", get(api_get_job).delete(api_delete_job))
        .route("/api/jobs/{job_id}/clips/{clip_id}", put(api_update_clip))
        .route("/api/tools/trim", post(api_tool_trim))
        .route("/api/tools/crop", post(api_tool_crop))
        .route("/api/tools/caption", post(api_tool_caption))
        .route("/api/channels", get(api_list_channels).post(api_add_channel))
        .route("/api/channels/{channel_id}/check", post(api_check_channel))
        .route("/api/channels/{channel_id}", delete(api_delete_channel))
        .route("/api/settings", get(api_get_settings).put(api_save_settings))
        .route("/api/v1/shorts/create", post(api_v1_create_shorts))
        .route("/api/v1/shorts/{job_id}", get(api_v1_get_shorts))
        .nest_service("/media", ServeDir::new(media_dir))
        .layer(DefaultBodyLimit::max(4 * 1024 * 1024 * 1024)) // up to 4 GB video uploads
        .layer(CorsLayer::permissive())
}

async fn serve_index() -> Html<&'static str> {
    Html(INDEX_HTML)
}
async fn serve_css() -> Response {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], STYLES_CSS).into_response()
}
async fn serve_js() -> Response {
    (
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        APP_JS,
    )
        .into_response()
}

fn bytes_response(content_type: &'static str, bytes: &'static [u8]) -> Response {
    ([(header::CONTENT_TYPE, content_type)], bytes).into_response()
}
async fn serve_icon() -> Response {
    bytes_response("image/png", APP_ICON)
}
async fn serve_hero() -> Response {
    bytes_response("image/jpeg", HERO_STUDIO)
}
async fn serve_talking() -> Response {
    bytes_response("image/jpeg", MODE_TALKING)
}
async fn serve_sports() -> Response {
    bytes_response("image/jpeg", MODE_SPORTS)
}
async fn serve_game() -> Response {
    bytes_response("image/jpeg", MODE_GAME)
}

fn json_err(code: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<Value>) {
    (code, Json(json!({ "detail": msg.into() })))
}

async fn api_health() -> Json<Value> {
    let ff_ok = check_binary_ok(&ffmpeg_bin());
    let vt_ok = ff_ok && has_videotoolbox();
    let w_ok = check_whisper_ok();
    let yt_ok = yt_dlp_bin().is_some();
    let js_ok = js_runtime_arg().is_some();
    Json(json!({
        "status": "ok",
        "version": "2.0.0",
        "engine": "rust",
        "capabilities": {
            "ffmpeg": ff_ok,
            "videotoolbox": vt_ok,
            "whisper_cpp": w_ok,
            "whisper": w_ok,
            "yt_dlp": yt_ok,
            "js_runtime": js_ok,
            "tracker": true,
            "captions": true,
            "translator": true
        }
    }))
}

#[derive(Deserialize)]
struct ProbeUrlReq {
    url: String,
}

async fn api_probe_url(
    Json(payload): Json<ProbeUrlReq>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match probe_url(payload.url.trim()).await {
        Ok(info) => Ok(Json(serde_json::to_value(info).unwrap_or(Value::Null))),
        Err(e) => Err(json_err(StatusCode::BAD_REQUEST, e.to_string())),
    }
}

async fn save_multipart_file(mut mp: Multipart, prefix: &str, out_dir: &Path) -> Result<(PathBuf, String, std::collections::HashMap<String, String>), String> {
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let mut fields = std::collections::HashMap::new();
    let mut saved: Option<(PathBuf, String)> = None;
    while let Some(field) = mp.next_field().await.map_err(|e| e.to_string())? {
        let name = field.name().unwrap_or("").to_string();
        if name == "file" {
            let orig = field.file_name().unwrap_or("video.mp4").to_string();
            let ext = Path::new(&orig)
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| format!(".{}", s.to_lowercase()))
                .unwrap_or_else(|| ".mp4".into());
            let dest = out_dir.join(format!("{prefix}_{}{ext}", short_id(10)));
            let bytes = field.bytes().await.map_err(|e| e.to_string())?;
            fs::write(&dest, &bytes).map_err(|e| e.to_string())?;
            saved = Some((dest, orig));
        } else {
            let val = field.text().await.unwrap_or_default();
            fields.insert(name, val);
        }
    }
    let (path, filename) = saved.ok_or_else(|| "Missing 'file' upload field".to_string())?;
    Ok((path, filename, fields))
}

async fn api_upload_source(mp: Multipart) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let (path, filename, _) = save_multipart_file(mp, "src", &uploads_dir())
        .await
        .map_err(|e| json_err(StatusCode::BAD_REQUEST, e))?;
    let meta = probe_media(&path).map_err(|e| json_err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
    Ok(Json(json!({
        "upload_id": stem,
        "filename": filename,
        "path": path.to_string_lossy(),
        "url": resolve_media_url(&path),
        "width": meta.width,
        "height": meta.height,
        "fps": meta.fps,
        "duration": meta.duration,
        "has_video": meta.has_video,
        "has_audio": meta.has_audio
    })))
}

async fn api_upload_asset(mp: Multipart) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let (path, filename, fields) = save_multipart_file(mp, "asset", &uploads_dir())
        .await
        .map_err(|e| json_err(StatusCode::BAD_REQUEST, e))?;
    let kind = fields.get("kind").cloned().unwrap_or_else(|| "broll".into());
    Ok(Json(json!({
        "asset_id": short_id(10),
        "kind": kind,
        "filename": filename,
        "path": path.to_string_lossy(),
        "url": resolve_media_url(&path)
    })))
}

async fn api_create_job(Json(req): Json<JobCreateRequest>) -> Json<JobRecord> {
    let job_id = short_id(10);
    let title = req.title.clone().unwrap_or_else(|| {
        if req.source_type == "demo" {
            "Sample: Viral Shorts & Creator Talk".into()
        } else {
            "Processing Video...".into()
        }
    });
    let mut job = JobRecord {
        job_id: job_id.clone(),
        status: "queued".into(),
        stage: "Queued".into(),
        progress: 2,
        message: "Job queued...".into(),
        source_type: req.source_type.clone(),
        source_title: title,
        source_url: req.url.clone(),
        video_mode: req.video_mode.clone(),
        preferred_length: req.preferred_length.clone(),
        max_clips: req.max_clips.clamp(1, 12),
        whisper_model: req.whisper_model.clone(),
        default_style: req.style.clone(),
        ..Default::default()
    };
    save_job(&mut job);
    let ret = job.clone();

    tokio::spawn(async move {
        if let Err(err) = run_job_pipeline(&job_id, req).await {
            if let Some(mut j) = load_job(&job_id) {
                j.status = "failed".into();
                j.stage = "Failed".into();
                j.message = err.to_string();
                j.error = Some(err.to_string());
                save_job(&mut j);
            }
        }
    });

    Json(ret)
}

async fn run_job_pipeline(job_id: &str, req: JobCreateRequest) -> anyhow::Result<()> {
    let mut job = load_job(job_id).ok_or_else(|| anyhow::anyhow!("Job disappeared"))?;
    let jdir = job_dir(job_id);
    ensure_builtin_assets();

    // 1. Ingest
    job.status = "running".into();
    job.stage = "Ingesting".into();
    job.progress = 8;
    job.message = "Preparing source video...".into();
    save_job(&mut job);

    let (source_path, source_title) = match req.source_type.as_str() {
        "demo" => {
            job.progress = 12;
            job.message = "Synthesizing sample 16:9 spoken video locally...".into();
            save_job(&mut job);
            let dst = jdir.join("demo_source.mp4");
            let dst_c = dst.clone();
            tokio::task::spawn_blocking(move || generate_demo_video(&dst_c)).await??;
            (dst, req.title.unwrap_or_else(|| "Sample: Viral Shorts & Creator Talk".into()))
        }
        "url" => {
            let url = req.url.clone().ok_or_else(|| anyhow::anyhow!("URL is required"))?;
            job.progress = 14;
            job.message = "Downloading video via yt-dlp...".into();
            save_job(&mut job);
            let (p, t) = download_url(
                &url,
                Some(downloads_dir().join(job_id)),
                req.timeframe_start,
                req.timeframe_end,
                req.audio_language_track.as_deref(),
            )
            .await?;
            (p, req.title.unwrap_or(t))
        }
        _ => {
            let candidate = req
                .upload_path
                .as_deref()
                .map(PathBuf::from)
                .filter(|p| p.is_file())
                .or_else(|| {
                    let uid = req.upload_id.as_deref()?;
                    fs::read_dir(uploads_dir()).ok()?.flatten().find_map(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name.starts_with(uid) {
                            Some(e.path())
                        } else {
                            None
                        }
                    })
                })
                .ok_or_else(|| anyhow::anyhow!("Uploaded source file not found"))?;
            let title = req
                .title
                .clone()
                .unwrap_or_else(|| candidate.file_stem().and_then(|s| s.to_str()).unwrap_or("Upload").into());
            let mut active = candidate;
            if let (Some(st), Some(en)) = (req.timeframe_start, req.timeframe_end) {
                if en > st {
                    let trimmed = jdir.join("source_trimmed.mp4");
                    let out = Command::new(ffmpeg_bin())
                        .args(["-y", "-hide_banner", "-loglevel", "error", "-ss", &format!("{st:.3}"), "-to", &format!("{en:.3}"), "-i"])
                        .arg(&active)
                        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-c:a", "aac", "-b:a", "192k"])
                        .arg(&trimmed)
                        .output()?;
                    if out.status.success() {
                        active = trimmed;
                    }
                }
            }
            (active, title)
        }
    };

    let meta = probe_media(&source_path)?;
    if !meta.has_video || meta.duration <= 0.2 {
        return Err(anyhow::anyhow!("Source does not contain a valid video stream."));
    }

    job.source_title = source_title;
    job.source_path = Some(source_path.to_string_lossy().into());
    job.source_duration = (meta.duration * 100.0).round() / 100.0;
    job.source_width = meta.width;
    job.source_height = meta.height;
    job.source_fps = meta.fps;
    job.stage = "Transcribing".into();
    job.progress = 26;
    job.message = format!("Running whisper.cpp ({}) locally...", req.whisper_model);
    save_job(&mut job);

    // 2. Transcribe
    let wav_path = jdir.join("audio_16k.wav");
    let mut words = Vec::new();
    let mut detected_lang = if req.spoken_language != "auto" {
        req.spoken_language.clone()
    } else {
        "en".into()
    };

    if meta.has_audio {
        extract_wav_16k(&source_path, &wav_path)?;
        let jid_dl = job_id.to_string();
        let (w, lang) = transcribe_media(
            &wav_path,
            &req.whisper_model,
            &req.spoken_language,
            |got, total| {
                if let Some(mut j) = load_job(&jid_dl) {
                    let mb = got as f64 / (1024.0 * 1024.0);
                    if total > 0 {
                        let tmb = total as f64 / (1024.0 * 1024.0);
                        j.message = format!("Downloading whisper model... {mb:.0} / {tmb:.0} MB");
                        j.progress = 26 + ((got as f64 / total as f64) * 14.0) as u32;
                    } else {
                        j.message = format!("Downloading whisper model... {mb:.0} MB");
                    }
                    save_job(&mut j);
                }
            },
        )
        .await?;
        words = w;
        detected_lang = lang;
    } else {
        let _ = Command::new(ffmpeg_bin())
            .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-t", &format!("{:.2}", meta.duration), "-i", "anullsrc=r=16000:cl=mono"])
            .arg(&wav_path)
            .status();
    }

    // 3. Optional Translation
    let mut translated_to = None;
    if let Some(ref tgt) = req.translate_to {
        if !tgt.is_empty() && tgt != "none" && !tgt.eq_ignore_ascii_case(&detected_lang) {
            job.stage = "Translating".into();
            job.progress = 46;
            job.message = format!("Translating captions to {}...", tgt.to_uppercase());
            save_job(&mut job);
            words = translate_words(words, tgt, &detected_lang).await;
            translated_to = Some(tgt.clone());
        }
    }

    // 4. Viral Clip Curation
    job.detected_language = detected_lang;
    job.translated_to = translated_to;
    job.stage = "Scoring".into();
    job.progress = 55;
    job.message = "Scoring hooks, audio energy & pacing...".into();
    save_job(&mut job);

    let settings = load_settings();
    let ai_provider = req.ai_provider.as_deref().unwrap_or(&settings.ai_provider);
    let ai_key = req.ai_api_key.as_deref().unwrap_or(match ai_provider {
        "gemini" => settings.gemini_api_key.as_str(),
        "openai" => settings.openai_api_key.as_str(),
        _ => "",
    });
    let curated = curate_clips(
        &words,
        &wav_path,
        meta.duration,
        &req.preferred_length,
        req.max_clips.clamp(1, 12),
        ai_provider,
        ai_key,
        &settings.ollama_url,
        &settings.ollama_model,
    )
    .await;

    // 5. Render each clip
    let clips_dir = jdir.join("clips");
    fs::create_dir_all(&clips_dir)?;
    let total_c = curated.len().max(1);
    let mut rendered = Vec::new();

    for (idx, c) in curated.into_iter().enumerate() {
        job.stage = "Rendering".into();
        job.progress = 62 + (((idx as f64 / total_c as f64) * 34.0).round() as u32);
        job.message = format!(
            "Rendering clip {} of {}: {}",
            idx + 1,
            total_c,
            c.title.chars().take(42).collect::<String>()
        );
        save_job(&mut job);

        let mut clip_item = ClipItem {
            clip_id: c.clip_id,
            index: idx,
            title: c.title,
            hook_text: c.hook_text,
            description: c.description,
            hashtags: c.hashtags,
            viral_score: c.viral_score,
            score_breakdown: c.score_breakdown,
            start: c.start,
            end: c.end,
            duration: ((c.end - c.start) * 100.0).round() / 100.0,
            raw_duration: ((c.end - c.start) * 100.0).round() / 100.0,
            words: c.words,
            style: req.style.clone(),
            ..Default::default()
        };

        let src_c = source_path.clone();
        let clip_c = clip_item.clone();
        let cdir_c = clips_dir.clone();
        let mode_c = req.video_mode.clone();
        let has_aud = meta.has_audio;
        let out = tokio::task::spawn_blocking(move || {
            render_clip(&src_c, &clip_c, &cdir_c, &mode_c, has_aud)
        })
        .await??;

        clip_item.duration = out.duration;
        clip_item.video_url = resolve_media_url(&out.mp4);
        clip_item.srt_url = resolve_media_url(&out.srt);
        clip_item.vtt_url = resolve_media_url(&out.vtt);
        clip_item.thumb_url = resolve_media_url(&out.thumb);
        clip_item.updated_at = now_ts();
        rendered.push(clip_item);
        job.clips = rendered.clone();
        save_job(&mut job);
    }

    job.status = "completed".into();
    job.stage = "Completed".into();
    job.progress = 100;
    job.message = format!("Ready — generated {} clip(s).", rendered.len());
    job.clips = rendered;
    save_job(&mut job);
    Ok(())
}

async fn api_list_jobs() -> Json<Vec<JobRecord>> {
    Json(list_jobs())
}

async fn api_get_job(
    AxumPath(job_id): AxumPath<String>,
) -> Result<Json<JobRecord>, (StatusCode, Json<Value>)> {
    load_job(&job_id)
        .map(Json)
        .ok_or_else(|| json_err(StatusCode::NOT_FOUND, "Job not found"))
}

async fn api_delete_job(
    AxumPath(job_id): AxumPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if delete_job_files(&job_id) {
        Ok(Json(json!({ "deleted": true, "job_id": job_id })))
    } else {
        Err(json_err(StatusCode::NOT_FOUND, "Job not found"))
    }
}

async fn api_update_clip(
    AxumPath((job_id, clip_id)): AxumPath<(String, String)>,
    Json(payload): Json<ClipUpdateRequest>,
) -> Result<Json<ClipItem>, (StatusCode, Json<Value>)> {
    let mut job = load_job(&job_id).ok_or_else(|| json_err(StatusCode::NOT_FOUND, "Job not found"))?;
    let src = job
        .source_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .ok_or_else(|| json_err(StatusCode::BAD_REQUEST, "Source video missing for re-render"))?;
    let meta = probe_media(&src).map_err(|e| json_err(StatusCode::BAD_REQUEST, e.to_string()))?;

    let pos = job
        .clips
        .iter()
        .position(|c| c.clip_id == clip_id)
        .ok_or_else(|| json_err(StatusCode::NOT_FOUND, "Clip not found"))?;

    let target = &mut job.clips[pos];
    if let Some(t) = payload.title {
        if !t.trim().is_empty() {
            target.title = t.trim().chars().take(100).collect();
        }
    }
    if let Some(h) = payload.hook_text {
        target.hook_text = h.trim().chars().take(90).collect();
    }
    if let Some(d) = payload.description {
        target.description = d.trim().chars().take(260).collect();
    }
    if let Some(tags) = payload.hashtags {
        target.hashtags = tags.into_iter().take(8).collect();
    }
    if let Some(st) = payload.start {
        target.start = st.max(0.0);
    }
    if let Some(en) = payload.end {
        let max_d = if job.source_duration > 0.0 { job.source_duration } else { 99999.0 };
        target.end = en.max(target.start + 1.0).min(max_d);
    }
    if let Some(w) = payload.words {
        target.words = w;
    }
    if let Some(s) = payload.style {
        target.style = s;
    }

    let clip_c = target.clone();
    let cdir = job_dir(&job_id).join("clips");
    let mode = job.video_mode.clone();
    let out = tokio::task::spawn_blocking(move || {
        render_clip(&src, &clip_c, &cdir, &mode, meta.has_audio)
    })
    .await
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let bust = now_ts() as u64;
    let target = &mut job.clips[pos];
    target.duration = out.duration;
    target.video_url = format!("{}?v={bust}", resolve_media_url(&out.mp4));
    target.srt_url = format!("{}?v={bust}", resolve_media_url(&out.srt));
    target.vtt_url = format!("{}?v={bust}", resolve_media_url(&out.vtt));
    target.thumb_url = format!("{}?v={bust}", resolve_media_url(&out.thumb));
    target.updated_at = now_ts();
    let ret = target.clone();
    save_job(&mut job);
    Ok(Json(ret))
}

async fn api_tool_trim(mp: Multipart) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let (src, _, fields) = save_multipart_file(mp, "trim_in", &tools_dir())
        .await
        .map_err(|e| json_err(StatusCode::BAD_REQUEST, e))?;
    let start: f64 = fields.get("start").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let end: f64 = fields.get("end").and_then(|s| s.parse().ok()).unwrap_or(10.0);
    let meta = probe_media(&src).map_err(|e| json_err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let s = start.max(0.0);
    let e = end.max(s + 0.5).min(meta.duration.max(0.5));
    let out = tools_dir().join(format!("trimmed_{}.mp4", short_id(10)));

    let src_c = src.clone();
    let out_c = out.clone();
    let res = tokio::task::spawn_blocking(move || {
        Command::new(ffmpeg_bin())
            .args(["-y", "-hide_banner", "-loglevel", "error", "-ss", &format!("{s:.3}"), "-to", &format!("{e:.3}"), "-i"])
            .arg(&src_c)
            .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
            .arg(&out_c)
            .output()
    })
    .await;
    let _ = fs::remove_file(&src);
    match res {
        Ok(Ok(o)) if o.status.success() => {
            let om = probe_media(&out).ok();
            Ok(Json(json!({
                "url": resolve_media_url(&out),
                "duration": om.map(|m| (m.duration * 100.0).round() / 100.0).unwrap_or(0.0),
                "filename": out.file_name().and_then(|n| n.to_str()).unwrap_or("")
            })))
        }
        _ => Err(json_err(StatusCode::INTERNAL_SERVER_ERROR, "Trim failed")),
    }
}

async fn api_tool_crop(mp: Multipart) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let (src, _, fields) = save_multipart_file(mp, "crop_in", &tools_dir())
        .await
        .map_err(|e| json_err(StatusCode::BAD_REQUEST, e))?;
    let aspect = fields.get("aspect_ratio").cloned().unwrap_or_else(|| "9:16".into());
    let mode = fields.get("crop_mode").cloned().unwrap_or_else(|| "auto".into());
    let meta = probe_media(&src).map_err(|e| json_err(StatusCode::BAD_REQUEST, e.to_string()))?;

    let clip = ClipItem {
        clip_id: format!("crop_{}", short_id(10)),
        start: 0.0,
        end: meta.duration.max(0.5),
        duration: meta.duration,
        style: ClipStyleConfig {
            aspect_ratio: aspect,
            crop_mode: mode,
            auto_cut: false,
            auto_zoom: false,
            hook_title_overlay: false,
            ai_emojis: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let src_c = src.clone();
    let res = tokio::task::spawn_blocking(move || {
        render_clip(&src_c, &clip, &tools_dir(), "talking", meta.has_audio)
    })
    .await;
    let _ = fs::remove_file(&src);
    match res {
        Ok(Ok(o)) => Ok(Json(json!({
            "url": resolve_media_url(&o.mp4),
            "thumb_url": resolve_media_url(&o.thumb),
            "duration": o.duration,
            "filename": o.mp4.file_name().and_then(|n| n.to_str()).unwrap_or("")
        }))),
        Ok(Err(e)) => Err(json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
        Err(e) => Err(json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn api_tool_caption(mp: Multipart) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let (src, _, fields) = save_multipart_file(mp, "cap_in", &tools_dir())
        .await
        .map_err(|e| json_err(StatusCode::BAD_REQUEST, e))?;
    let template = fields.get("template").cloned().unwrap_or_else(|| "hormozi".into());
    let spoken = fields.get("spoken_language").cloned().unwrap_or_else(|| "auto".into());
    let translate_to = fields.get("translate_to").cloned().unwrap_or_default();
    let aspect = fields.get("aspect_ratio").cloned().unwrap_or_else(|| "9:16".into());
    let color = fields.get("highlight_color").cloned().unwrap_or_else(|| "#FFE600".into());

    let meta = probe_media(&src).map_err(|e| json_err(StatusCode::BAD_REQUEST, e.to_string()))?;
    let wav = tools_dir().join(format!("cap_{}.wav", short_id(8)));
    if let Err(e) = extract_wav_16k(&src, &wav) {
        let _ = fs::remove_file(&src);
        return Err(json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
    }
    let transcribed = transcribe_media(&wav, "base", &spoken, |_, _| {}).await;
    let _ = fs::remove_file(&wav);
    let (mut words, det_lang) = match transcribed {
        Ok(x) => x,
        Err(e) => {
            let _ = fs::remove_file(&src);
            return Err(json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()));
        }
    };
    if !translate_to.is_empty() && translate_to != "none" && !translate_to.eq_ignore_ascii_case(&det_lang) {
        words = translate_words(words, &translate_to, &det_lang).await;
    }
    let word_count = words.len();
    let clip = ClipItem {
        clip_id: format!("cap_{}", short_id(10)),
        start: 0.0,
        end: meta.duration.max(0.5),
        duration: meta.duration,
        words,
        style: ClipStyleConfig {
            template,
            aspect_ratio: aspect.clone(),
            crop_mode: if aspect == "16:9" { "fill".into() } else { "fit_blur".into() },
            highlight_color: color,
            auto_cut: false,
            auto_zoom: false,
            hook_title_overlay: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let src_c = src.clone();
    let res = tokio::task::spawn_blocking(move || {
        render_clip(&src_c, &clip, &tools_dir(), "talking", meta.has_audio)
    })
    .await;
    let _ = fs::remove_file(&src);
    match res {
        Ok(Ok(o)) => Ok(Json(json!({
            "url": resolve_media_url(&o.mp4),
            "srt_url": resolve_media_url(&o.srt),
            "vtt_url": resolve_media_url(&o.vtt),
            "detected_language": det_lang,
            "word_count": word_count,
            "duration": o.duration
        }))),
        Ok(Err(e)) => Err(json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
        Err(e) => Err(json_err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn api_list_channels() -> Json<Value> {
    Json(serde_json::to_value(load_channels()).unwrap_or(json!([])))
}

#[derive(Deserialize)]
struct AddChannelReq {
    url: String,
    #[serde(default = "default_score")]
    min_viral_score: u32,
    #[serde(default = "default_len")]
    preferred_length: String,
    #[serde(default = "default_mode")]
    video_mode: String,
    #[serde(default = "default_tpl")]
    template: String,
}
fn default_score() -> u32 { 75 }
fn default_len() -> String { "medium".into() }
fn default_mode() -> String { "talking".into() }
fn default_tpl() -> String { "hormozi".into() }

async fn api_add_channel(Json(req): Json<AddChannelReq>) -> Json<Value> {
    let rec = add_channel(
        req.url.trim().to_string(),
        req.min_viral_score,
        req.preferred_length,
        req.video_mode,
        req.template,
    )
    .await;
    Json(serde_json::to_value(rec).unwrap_or(Value::Null))
}

async fn api_check_channel(
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    check_channel(&id)
        .await
        .map(|r| Json(serde_json::to_value(r).unwrap_or(Value::Null)))
        .ok_or_else(|| json_err(StatusCode::NOT_FOUND, "Channel not found"))
}

async fn api_delete_channel(
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if remove_channel(&id) {
        Ok(Json(json!({ "deleted": true })))
    } else {
        Err(json_err(StatusCode::NOT_FOUND, "Channel not found"))
    }
}

async fn api_get_settings() -> Json<Value> {
    let s = load_settings();
    Json(json!({
        "ai_provider": s.ai_provider,
        "has_gemini_key": !s.gemini_api_key.is_empty(),
        "has_openai_key": !s.openai_api_key.is_empty(),
        "ollama_url": s.ollama_url,
        "ollama_model": s.ollama_model
    }))
}

async fn api_save_settings(Json(payload): Json<AppSettings>) -> Json<Value> {
    let existing = load_settings();
    let merged = AppSettings {
        ai_provider: payload.ai_provider,
        gemini_api_key: if payload.gemini_api_key.is_empty() { existing.gemini_api_key } else { payload.gemini_api_key },
        openai_api_key: if payload.openai_api_key.is_empty() { existing.openai_api_key } else { payload.openai_api_key },
        ollama_url: if payload.ollama_url.is_empty() { existing.ollama_url } else { payload.ollama_url },
        ollama_model: if payload.ollama_model.is_empty() { existing.ollama_model } else { payload.ollama_model },
    };
    save_settings(&merged);
    api_get_settings().await
}

async fn api_v1_create_shorts(Json(req): Json<JobCreateRequest>) -> Json<Value> {
    let Json(created) = api_create_job(Json(req)).await;
    Json(json!({
        "requestId": created.job_id,
        "status": created.status,
        "statusUrl": format!("/api/v1/shorts/{}", created.job_id)
    }))
}

async fn api_v1_get_shorts(
    AxumPath(job_id): AxumPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let job = load_job(&job_id).ok_or_else(|| json_err(StatusCode::NOT_FOUND, "Request not found"))?;
    let clips: Vec<Value> = job
        .clips
        .iter()
        .map(|c| {
            json!({
                "id": c.clip_id,
                "title": c.title,
                "viralScore": c.viral_score,
                "duration": c.duration,
                "videoUrl": c.video_url,
                "srtUrl": c.srt_url,
                "vttUrl": c.vtt_url,
                "hashtags": c.hashtags
            })
        })
        .collect();
    Ok(Json(json!({
        "requestId": job.job_id,
        "status": job.status,
        "stage": job.stage,
        "progress": job.progress,
        "title": job.source_title,
        "clips": clips,
        "error": job.error
    })))
}
