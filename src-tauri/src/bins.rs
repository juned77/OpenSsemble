use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

use crate::models::{local_bin_dir, models_dir};

fn candidate_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            // macOS bundle: OpenSsemble.app/Contents/MacOS/openssemble -> ../Resources/bin
            dirs.push(exe_dir.join("../Resources/bin"));
            // Windows / Linux portable: <exe_dir>/bin
            dirs.push(exe_dir.join("bin"));
            dirs.push(exe_dir.join("resources").join("bin"));
        }
    }
    dirs.push(local_bin_dir());
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("src-tauri/resources/bin"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
        dirs.push(PathBuf::from("/usr/bin"));
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".deno/bin"));
            dirs.push(home.join(".local/bin"));
            if let Ok(entries) = fs::read_dir(home.join(".nvm/versions/node")) {
                let mut versions: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path().join("bin"))
                    .filter(|p| p.is_dir())
                    .collect();
                versions.sort();
                versions.reverse();
                dirs.extend(versions);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        dirs.push(PathBuf::from(r"C:\Program Files\nodejs"));
        dirs.push(PathBuf::from(r"C:\Program Files\ffmpeg\bin"));
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".deno").join("bin"));
            dirs.push(
                home.join("AppData")
                    .join("Local")
                    .join("Microsoft")
                    .join("WinGet")
                    .join("Links"),
            );
        }
    }
    dirs
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
        #[cfg(target_os = "windows")]
        {
            let pe = dir.join(format!("{name}.exe"));
            if pe.is_file() {
                return Some(pe);
            }
        }
    }
    None
}

pub fn resolve_bin(names: &[&str]) -> Option<PathBuf> {
    let dirs = candidate_bin_dirs();
    for name in names {
        for d in &dirs {
            let p = d.join(name);
            if p.is_file() {
                return Some(p);
            }
            #[cfg(target_os = "windows")]
            {
                let pe = d.join(format!("{name}.exe"));
                if pe.is_file() {
                    return Some(pe);
                }
            }
        }
        if let Some(p) = find_in_path(name) {
            return Some(p);
        }
    }
    None
}

pub fn ffmpeg_bin() -> PathBuf {
    resolve_bin(&["ffmpeg"]).unwrap_or_else(|| PathBuf::from("ffmpeg"))
}

pub fn ffprobe_bin() -> PathBuf {
    resolve_bin(&["ffprobe"]).unwrap_or_else(|| PathBuf::from("ffprobe"))
}

pub fn whisper_bin() -> Option<PathBuf> {
    resolve_bin(&["whisper-cli", "whisper-cpp", "main"])
}

pub fn yt_dlp_bin() -> Option<PathBuf> {
    resolve_bin(&["yt-dlp", "yt-dlp_macos", "yt-dlp_linux", "yt-dlp.exe"])
}

pub fn js_runtime_arg() -> Option<String> {
    if let Some(deno) = resolve_bin(&["deno"]) {
        return Some(format!("deno:{}", deno.display()));
    }
    if let Some(node) = resolve_bin(&["node"]) {
        return Some(format!("node:{}", node.display()));
    }
    None
}

pub fn whisper_model_path(model_size: &str) -> PathBuf {
    let size = match model_size {
        "tiny" | "base" | "small" | "medium" => model_size,
        _ => "base",
    };
    models_dir().join(format!("ggml-{size}.bin"))
}

pub async fn ensure_yt_dlp_bin() -> Result<PathBuf> {
    if let Some(existing) = yt_dlp_bin() {
        return Ok(existing);
    }
    let dir = local_bin_dir();
    fs::create_dir_all(&dir)?;

    let (asset, filename) = if cfg!(target_os = "macos") {
        ("yt-dlp_macos", "yt-dlp")
    } else if cfg!(target_os = "windows") {
        ("yt-dlp.exe", "yt-dlp.exe")
    } else {
        ("yt-dlp_linux", "yt-dlp")
    };
    let url = format!("https://github.com/yt-dlp/yt-dlp/releases/latest/download/{asset}");
    let dest = dir.join(filename);
    download_file_simple(&url, &dest).await?;
    make_executable(&dest);
    Ok(dest)
}

pub async fn ensure_whisper_model<F>(model_size: &str, mut on_progress: F) -> Result<PathBuf>
where
    F: FnMut(u64, u64) + Send,
{
    let size = match model_size {
        "tiny" | "base" | "small" | "medium" => model_size,
        _ => "base",
    };
    let dest = whisper_model_path(size);
    if dest.is_file() && dest.metadata().map(|m| m.len()).unwrap_or(0) > 10_000_000 {
        return Ok(dest);
    }
    fs::create_dir_all(models_dir())?;
    let url = format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{size}.bin"
    );
    let tmp = dest.with_extension("bin.part");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()?;
    let resp = client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("Failed to reach {url}"))?
        .error_for_status()
        .with_context(|| format!("Model download returned error for {url}"))?;
    let total = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(&tmp).await?;
    let mut stream = resp.bytes_stream();
    let mut got: u64 = 0;
    let mut last_report: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        file.write_all(&bytes).await?;
        got += bytes.len() as u64;
        if got - last_report >= 2 * 1024 * 1024 || (total > 0 && got == total) {
            on_progress(got, total);
            last_report = got;
        }
    }
    file.flush().await?;
    drop(file);
    fs::rename(&tmp, &dest)?;
    Ok(dest)
}

async fn download_file_simple(url: &str, dest: &Path) -> Result<()> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .build()?;
    let resp = client
        .get(url)
        .header("User-Agent", "OpenSsemble/2.0")
        .send()
        .await?
        .error_for_status()?;
    let bytes = resp.bytes().await?;
    let tmp = dest.with_extension("download.tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(&bytes)?;
    f.flush()?;
    drop(f);
    fs::rename(&tmp, dest)?;
    Ok(())
}

fn make_executable(_path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(_path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(_path, perms);
        }
    }
}

pub fn has_videotoolbox() -> bool {
    let out = std::process::Command::new(ffmpeg_bin())
        .arg("-encoders")
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).contains("h264_videotoolbox"),
        Err(_) => false,
    }
}

pub fn check_binary_ok(path: &Path) -> bool {
    std::process::Command::new(path)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn check_whisper_ok() -> bool {
    if let Some(wb) = whisper_bin() {
        let mut cmd = std::process::Command::new(&wb);
        cmd.arg("--help")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        apply_whisper_lib_env(&mut cmd, &wb);
        if cmd.status().is_ok() {
            return true;
        }
    }
    false
}

pub fn apply_whisper_lib_env(cmd: &mut std::process::Command, bin_path: &Path) {
    if let Some(parent) = bin_path.parent() {
        #[cfg(target_os = "macos")]
        {
            let mut paths = vec![parent.to_path_buf()];
            if let Some(existing) = std::env::var_os("DYLD_LIBRARY_PATH") {
                paths.extend(std::env::split_paths(&existing));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("DYLD_LIBRARY_PATH", joined);
            }
        }
        #[cfg(target_os = "linux")]
        {
            let mut paths = vec![parent.to_path_buf()];
            if let Some(existing) = std::env::var_os("LD_LIBRARY_PATH") {
                paths.extend(std::env::split_paths(&existing));
            }
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("LD_LIBRARY_PATH", joined);
            }
        }
    }
}

#[allow(dead_code)]
pub fn verify_executable_exists() -> Result<()> {
    let ff = ffmpeg_bin();
    if !check_binary_ok(&ff) {
        return Err(anyhow!(
            "FFmpeg not found. Install ffmpeg or place it in src-tauri/resources/bin/."
        ));
    }
    Ok(())
}
