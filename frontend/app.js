(() => {
  "use strict";

  const state = {
    videoMode: "talking",
    preferredLength: "medium",
    template: "hormozi",
    jobs: [],
    activeJobId: null,
    pollTimer: null,
    editor: {
      jobId: null,
      clip: null,
      words: [],
      broll: [],
    },
  };

  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => Array.from(document.querySelectorAll(sel));

  function toast(msg, isError = false) {
    const el = $("#toast");
    el.textContent = msg;
    el.style.borderColor = isError ? "#ef4444" : "#6366f1";
    el.classList.remove("hidden");
    clearTimeout(toast._t);
    toast._t = setTimeout(() => el.classList.add("hidden"), 3400);
  }

  function fmtDur(sec) {
    const s = Math.max(0, Math.round(sec || 0));
    const m = Math.floor(s / 60);
    const r = s % 60;
    return m > 0 ? `${m}:${String(r).padStart(2, "0")}` : `${r}s`;
  }

  function gatherStyleFromForm() {
    return {
      template: state.template,
      aspect_ratio: $("#cfg-aspect").value,
      crop_mode: $("#opt-crop-mode").value,
      facecam_corner: "auto",
      words_per_line: 3,
      font_scale: 1.0,
      caption_position: "bottom",
      primary_color: "#FFFFFF",
      highlight_color: $("#opt-highlight-color").value || "#FFE600",
      ai_emojis: $("#opt-emojis").checked,
      auto_cut: $("#opt-autocut").checked,
      auto_zoom: $("#opt-autozoom").checked,
      color_filter: $("#opt-filter").value,
      hook_title_overlay: $("#opt-hook").checked,
      cta_text: $("#opt-cta").value.trim(),
      end_screen_text: "",
      bg_music: $("#opt-music").value,
      bg_music_volume: 0.12,
      underlay_video: $("#opt-crop-mode").value === "gameplay_underlay" ? "kinetic_grid" : "none",
      broll_overlays: [],
    };
  }

  // ── Navigation ─────────────────────────────────────────────────────────────
  $$(".nav-tab").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$(".nav-tab").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      const target = btn.dataset.view;
      $$(".view").forEach((v) => v.classList.remove("active"));
      $(`#view-${target}`).classList.add("active");
      if (target === "channels") loadChannels();
    });
  });

  // Mode, Length, Template pickers
  $$("#video-mode-group .mode-card").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$("#video-mode-group .mode-card").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      state.videoMode = btn.dataset.mode;
      if (state.videoMode === "game") {
        $("#opt-crop-mode").value = "game_split";
      } else if ($("#opt-crop-mode").value === "game_split") {
        $("#opt-crop-mode").value = "auto";
      }
    });
  });

  $$("#length-group .pill").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$("#length-group .pill").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      state.preferredLength = btn.dataset.length;
    });
  });

  $$("#template-group .tpl-card").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$("#template-group .tpl-card").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      state.template = btn.dataset.tpl;
    });
  });

  // ── Health Check ───────────────────────────────────────────────────────────
  async function checkHealth() {
    try {
      const res = await fetch("/api/health");
      const data = await res.json();
      const pill = $("#health-indicator");
      pill.classList.add("ok");
      const hw = data.capabilities?.videotoolbox ? "VideoToolbox GPU" : "x264";
      pill.querySelector(".label").textContent = `Local Engine Ready • ${hw}`;
    } catch {
      $("#health-indicator .label").textContent = "Server offline";
    }
  }

  // ── Probe URL ──────────────────────────────────────────────────────────────
  $("#btn-probe-url").addEventListener("click", async () => {
    const url = $("#url-input").value.trim();
    if (!url) return toast("Paste a video URL first.", true);
    const btn = $("#btn-probe-url");
    btn.disabled = true;
    btn.textContent = "Fetching...";
    try {
      const res = await fetch("/api/probe-url", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ url }),
      });
      const data = await res.json();
      if (!res.ok) throw new Error(data.detail || "Failed to fetch URL metadata");
      $("#url-thumb").src = data.thumbnail || "";
      $("#url-title").textContent = data.title || url;
      $("#url-sub").textContent = `${data.extractor || "Video"} • ${data.uploader || ""} • ${fmtDur(data.duration)}`;
      $("#tf-end").value = data.duration ? Math.round(data.duration) : "";

      const wrap = $("#audio-track-wrap");
      const sel = $("#audio-track-select");
      sel.innerHTML = `<option value="auto">Default</option>`;
      if (Array.isArray(data.audio_tracks) && data.audio_tracks.length > 1) {
        data.audio_tracks.forEach((tr) => {
          const opt = document.createElement("option");
          opt.value = tr.code;
          opt.textContent = tr.label;
          sel.appendChild(opt);
        });
        wrap.classList.remove("hidden");
      } else {
        wrap.classList.add("hidden");
      }
      $("#url-preview").classList.remove("hidden");
      toast("Video info loaded!");
    } catch (err) {
      toast(err.message, true);
    } finally {
      btn.disabled = false;
      btn.textContent = "Fetch Info";
    }
  });

  // ── Create Job Helpers ─────────────────────────────────────────────────────
  async function submitJob(extraPayload) {
    const payload = {
      video_mode: state.videoMode,
      preferred_length: state.preferredLength,
      max_clips: Math.max(1, Math.min(12, parseInt($("#max-clips").value || "4", 10))),
      whisper_model: $("#cfg-whisper").value,
      spoken_language: $("#cfg-spoken-lang").value,
      translate_to: $("#cfg-translate-lang").value || null,
      style: gatherStyleFromForm(),
      ...extraPayload,
    };

    const res = await fetch("/api/jobs/create", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const job = await res.json();
    if (!res.ok) throw new Error(job.detail || "Could not create job");
    state.activeJobId = job.job_id;
    showProgressCard(job);
    await loadJobs();
    startPolling(job.job_id);
    return job;
  }

  $("#btn-generate-url").addEventListener("click", async () => {
    const url = $("#url-input").value.trim();
    if (!url) return toast("Paste a YouTube, Twitch, Vimeo, or MP4 URL first.", true);
    const btn = $("#btn-generate-url");
    const tfStart = parseFloat($("#tf-start").value);
    const tfEnd = parseFloat($("#tf-end").value);
    btn.disabled = true;
    btn.textContent = "Starting...";
    try {
      await submitJob({
        source_type: "url",
        url,
        timeframe_start: Number.isFinite(tfStart) && tfStart >= 0 ? tfStart : null,
        timeframe_end: Number.isFinite(tfEnd) && tfEnd > 0 ? tfEnd : null,
        audio_language_track: $("#audio-track-select").value !== "auto" ? $("#audio-track-select").value : null,
      });
      toast("Started clipping job!");
    } catch (err) {
      toast(err.message, true);
    } finally {
      btn.disabled = false;
      btn.textContent = "Get Clips Now →";
    }
  });

  $("#btn-try-demo").addEventListener("click", async () => {
    try {
      const btn = $("#btn-try-demo");
      btn.disabled = true;
      await submitJob({
        source_type: "demo",
        title: "Sample: Viral Shorts & Creator Talk",
        preferred_length: state.preferredLength === "long" ? "short" : state.preferredLength,
      });
      toast("Generating sample spoken video & running AI pipeline...");
      setTimeout(() => (btn.disabled = false), 1500);
    } catch (err) {
      toast(err.message, true);
    }
  });

  // File Upload & Drag-Drop
  const dropzone = $("#dropzone");
  const fileInput = $("#file-input");
  async function handleFileUpload(file) {
    if (!file) return;
    $("#dz-label").innerHTML = `Uploading <strong>${file.name}</strong>...`;
    try {
      const fd = new FormData();
      fd.append("file", file);
      const res = await fetch("/api/upload", { method: "POST", body: fd });
      const data = await res.json();
      if (!res.ok) throw new Error(data.detail || "Upload failed");
      $("#dz-label").innerHTML = `Uploaded <strong>${file.name}</strong> (${fmtDur(data.duration)})`;
      await submitJob({
        source_type: "upload",
        upload_id: data.upload_id,
        upload_path: data.path,
        title: file.name.replace(/\.[^.]+$/, ""),
      });
      toast("Upload complete — AI clipping started!");
    } catch (err) {
      toast(err.message, true);
      $("#dz-label").innerHTML = `<strong>Upload Local Video</strong> (MP4, MOV, WebM)`;
    }
  }
  fileInput.addEventListener("change", (e) => handleFileUpload(e.target.files?.[0]));
  dropzone.addEventListener("dragover", (e) => {
    e.preventDefault();
    dropzone.classList.add("drag");
  });
  dropzone.addEventListener("dragleave", () => dropzone.classList.remove("drag"));
  dropzone.addEventListener("drop", (e) => {
    e.preventDefault();
    dropzone.classList.remove("drag");
    handleFileUpload(e.dataTransfer.files?.[0]);
  });

  // ── Job Progress & Polling ─────────────────────────────────────────────────
  function showProgressCard(job) {
    const card = $("#active-job-card");
    if (job.status === "completed") {
      card.classList.add("hidden");
      return;
    }
    const wasHidden = card.classList.contains("hidden");
    card.classList.remove("hidden");
    $("#job-stage-badge").textContent = job.stage || job.status;
    $("#job-title-label").textContent = job.source_title || "Processing...";
    $("#job-pct").textContent = `${job.progress || 0}%`;
    $("#job-bar").style.width = `${job.progress || 0}%`;
    $("#job-msg").textContent = job.error ? `Error: ${job.error}` : job.message || "";
    $("#job-stage-badge").style.background = job.status === "failed" ? "#ef4444" : "#6366f1";
    if ((wasHidden || (job.progress || 0) <= 10) && (job.status === "queued" || job.status === "running")) {
      card.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  }

  function startPolling(jobId) {
    clearInterval(state.pollTimer);
    state.pollTimer = setInterval(async () => {
      try {
        const res = await fetch(`/api/jobs/${jobId}`);
        if (!res.ok) return;
        const job = await res.json();
        showProgressCard(job);
        const idx = state.jobs.findIndex((j) => j.job_id === job.job_id);
        if (idx >= 0) state.jobs[idx] = job;
        renderJobsList();
        if (state.activeJobId === job.job_id) {
          renderClips(job);
        }
        if (job.status === "completed" || job.status === "failed") {
          clearInterval(state.pollTimer);
          if (job.status === "completed") {
            toast(`Done! Generated ${job.clips.length} clip(s).`);
          } else {
            toast(`Job failed: ${job.error || "Unknown error"}`, true);
          }
        }
      } catch {
        /* ignore transient poll hiccup */
      }
    }, 1800);
  }

  // ── Jobs List & Clips Gallery ──────────────────────────────────────────────
  async function loadJobs() {
    try {
      const res = await fetch("/api/jobs");
      state.jobs = await res.json();
      if (!state.activeJobId && state.jobs.length > 0) {
        state.activeJobId = state.jobs[0].job_id;
      }
      renderJobsList();
      const active = state.jobs.find((j) => j.job_id === state.activeJobId);
      if (active) {
        renderClips(active);
        if (active.status === "running" || active.status === "queued") {
          showProgressCard(active);
          startPolling(active.job_id);
        }
      }
    } catch {
      /* ignore */
    }
  }

  function renderJobsList() {
    const el = $("#jobs-list");
    if (!state.jobs.length) {
      el.innerHTML = `<p class="empty-hint">No projects yet. Paste a link, upload a video, or try the 1-click sample above.</p>`;
      return;
    }
    el.innerHTML = "";
    state.jobs.forEach((job) => {
      const item = document.createElement("div");
      item.className = `job-item ${job.job_id === state.activeJobId ? "active" : ""}`;
      const statusTxt =
        job.status === "completed"
          ? `${job.clips?.length || 0} clips`
          : job.status === "failed"
            ? `<span class="status-failed">Failed</span>`
            : `${job.progress || 0}%`;
      item.innerHTML = `
        <div class="job-item-head">
          <div class="job-item-title">${escapeHtml(job.source_title)}</div>
          <button class="job-del-btn" type="button" title="Delete project">×</button>
        </div>
        <div class="job-item-meta">
          <span>${job.video_mode} • ${fmtDur(job.source_duration)}</span>
          <span>${statusTxt}</span>
        </div>
      `;
      item.querySelector(".job-del-btn").addEventListener("click", async (e) => {
        e.stopPropagation();
        try {
          const res = await fetch(`/api/jobs/${job.job_id}`, { method: "DELETE" });
          if (!res.ok) throw new Error("Failed to delete project");
          state.jobs = state.jobs.filter((j) => j.job_id !== job.job_id);
          if (state.activeJobId === job.job_id) {
            state.activeJobId = state.jobs[0]?.job_id || null;
          }
          renderJobsList();
          const next = state.jobs.find((j) => j.job_id === state.activeJobId);
          if (next) {
            renderClips(next);
            showProgressCard(next);
          } else {
            $("#active-job-card").classList.add("hidden");
            $("#active-project-title").textContent = "Generated Clips";
            $("#active-project-meta").textContent = "Select a project or create one to inspect viral clips.";
            $("#clips-grid").innerHTML = "";
          }
          toast("Project deleted.");
        } catch (err) {
          toast(err.message, true);
        }
      });
      item.addEventListener("click", () => {
        state.activeJobId = job.job_id;
        renderJobsList();
        renderClips(job);
        showProgressCard(job);
        if (job.status === "running" || job.status === "queued") startPolling(job.job_id);
      });
      el.appendChild(item);
    });
  }

  function renderClips(job) {
    $("#active-project-title").textContent = job.source_title || "Generated Clips";
    const metaBits = [
      `${job.clips?.length || 0} clip(s)`,
      job.detected_language ? `Audio: ${job.detected_language.toUpperCase()}` : null,
      job.translated_to ? `Captions → ${job.translated_to.toUpperCase()}` : null,
      job.source_duration ? `Source: ${fmtDur(job.source_duration)}` : null,
      `Mode: ${job.video_mode}`,
    ].filter(Boolean);
    $("#active-project-meta").textContent = metaBits.join("  •  ");

    const grid = $("#clips-grid");
    if (!job.clips || !job.clips.length) {
      grid.innerHTML =
        job.status === "running" || job.status === "queued"
          ? `<p class="muted">Rendering clips — they will appear here live as each finishes...</p>`
          : `<p class="muted">${job.error ? escapeHtml(job.error) : "No clips generated for this project."}</p>`;
      return;
    }

    grid.innerHTML = "";
    job.clips.forEach((clip) => {
      const card = document.createElement("article");
      card.className = "clip-card";
      const bd = clip.score_breakdown || {};
      const tags = (clip.hashtags || []).join(" ");
      card.innerHTML = `
        <div class="clip-media">
          <video src="${clip.video_url}" poster="${clip.thumb_url}" controls preload="metadata" playsinline></video>
          <span class="score-badge">🔥 ${clip.viral_score}</span>
          <span class="dur-badge">${fmtDur(clip.duration)}</span>
        </div>
        <div class="clip-body">
          <h4 class="clip-title">${escapeHtml(clip.title)}</h4>
          <div class="score-pills">
            <span class="score-pill">Hook ${bd.hook ?? "-"}</span>
            <span class="score-pill">Energy ${bd.energy ?? "-"}</span>
            <span class="score-pill">Pace ${bd.pace ?? "-"}</span>
            <span class="score-pill">${clip.style?.template || "hormozi"}</span>
          </div>
          <p class="clip-desc">${escapeHtml(clip.description || "")}</p>
          <div class="clip-tags">${escapeHtml(tags)}</div>
          <div class="clip-actions">
            <button class="btn-primary btn-edit-clip">✏️ Open in Clip Editor</button>
            <div class="clip-dl-row">
              <a class="btn-dl" href="${clip.video_url}" download="${clip.clip_id}.mp4">⬇ MP4</a>
              <a class="btn-dl" href="${clip.srt_url}" download="${clip.clip_id}.srt">SRT</a>
              <a class="btn-dl" href="${clip.vtt_url}" download="${clip.clip_id}.vtt">VTT</a>
              <button class="btn-dl btn-copy-meta" title="Copy title, description & hashtags">Copy</button>
            </div>
          </div>
        </div>
      `;
      card.querySelector(".btn-edit-clip").addEventListener("click", () => openEditor(job.job_id, clip));
      card.querySelector(".btn-copy-meta").addEventListener("click", () => {
        navigator.clipboard?.writeText(`${clip.title}\n\n${clip.description}\n\n${tags}`);
        toast("Copied title, description & hashtags!");
      });
      grid.appendChild(card);
    });
  }

  $("#btn-refresh-jobs").addEventListener("click", loadJobs);

  // ── No-Timeline Clip Editor ────────────────────────────────────────────────
  function openEditor(jobId, clip) {
    state.editor.jobId = jobId;
    state.editor.clip = structuredClone(clip);
    state.editor.words = structuredClone(clip.words || []);
    state.editor.broll = structuredClone(clip.style?.broll_overlays || []);

    $("#ed-clip-title").textContent = clip.title;
    const vid = $("#ed-video");
    vid.src = clip.video_url;
    $("#ed-start").value = clip.start;
    $("#ed-end").value = clip.end;
    $("#ed-hook").value = clip.hook_text || clip.title;
    $("#ed-status").textContent = "";

    const st = clip.style || {};
    $("#ed-template").value = st.template || "hormozi";
    $("#ed-primary").value = st.primary_color || "#FFFFFF";
    $("#ed-highlight").value = st.highlight_color || "#FFE600";
    $("#ed-position").value = st.caption_position || "bottom";
    $("#ed-wpl").value = st.words_per_line || 3;
    $("#ed-wpl-val").textContent = st.words_per_line || 3;
    $("#ed-scale").value = st.font_scale || 1.0;
    $("#ed-scale-val").textContent = st.font_scale || 1.0;
    $("#ed-emojis").checked = st.ai_emojis !== false;
    $("#ed-show-hook").checked = st.hook_title_overlay !== false;
    $("#ed-aspect").value = st.aspect_ratio || "9:16";
    $("#ed-crop").value = st.crop_mode || "auto";
    $("#ed-corner").value = st.facecam_corner || "auto";
    $("#ed-filter").value = st.color_filter || "none";
    $("#ed-autocut").checked = st.auto_cut !== false;
    $("#ed-autozoom").checked = st.auto_zoom !== false;
    $("#ed-music").value = st.bg_music || "none";
    const volPct = Math.round((st.bg_music_volume ?? 0.12) * 100);
    $("#ed-vol").value = volPct;
    $("#ed-vol-val").textContent = volPct;
    $("#ed-cta").value = st.cta_text || "";
    $("#ed-end-screen").value = st.end_screen_text || "";

    renderEditorWords();
    renderEditorBRoll();
    $("#editor-modal").classList.remove("hidden");
  }

  function renderEditorWords() {
    const grid = $("#ed-words-grid");
    grid.innerHTML = "";
    const clipStart = state.editor.clip?.start || 0;
    state.editor.words.forEach((w, idx) => {
      const chip = document.createElement("span");
      chip.className = `word-chip ${w.deleted ? "deleted" : ""}`;
      chip.dataset.idx = idx;
      chip.dataset.relStart = Math.max(0, w.start - clipStart).toFixed(2);
      chip.dataset.relEnd = Math.max(0, w.end - clipStart).toFixed(2);

      const textSpan = document.createElement("span");
      textSpan.textContent = w.display_word;
      textSpan.addEventListener("click", () => {
        const vid = $("#ed-video");
        vid.currentTime = Math.max(0, w.start - clipStart);
      });
      textSpan.addEventListener("dblclick", (e) => {
        e.stopPropagation();
        const next = prompt("Edit caption word:", w.display_word);
        if (next !== null && next.trim()) {
          w.display_word = next.trim();
          w.word = next.trim();
          renderEditorWords();
        }
      });

      const delBtn = document.createElement("span");
      delBtn.className = "wx";
      delBtn.textContent = w.deleted ? "↺" : "×";
      delBtn.title = w.deleted ? "Restore word" : "Cut word out";
      delBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        w.deleted = !w.deleted;
        renderEditorWords();
      });

      chip.appendChild(textSpan);
      chip.appendChild(delBtn);
      grid.appendChild(chip);
    });
  }

  function renderEditorBRoll() {
    const list = $("#ed-broll-list");
    list.innerHTML = "";
    state.editor.broll.forEach((br, i) => {
      const row = document.createElement("div");
      row.className = "broll-item";
      row.innerHTML = `<span>${escapeHtml(br.label || "B-Roll")} (${br.start}s–${br.end}s)</span><button class="btn-icon" type="button">×</button>`;
      row.querySelector("button").addEventListener("click", () => {
        state.editor.broll.splice(i, 1);
        renderEditorBRoll();
      });
      list.appendChild(row);
    });
  }

  // Highlight active word during playback
  $("#ed-video").addEventListener("timeupdate", () => {
    const t = $("#ed-video").currentTime;
    $$("#ed-words-grid .word-chip").forEach((chip) => {
      const st = parseFloat(chip.dataset.relStart);
      const en = parseFloat(chip.dataset.relEnd);
      chip.classList.toggle("active", t >= st && t <= en + 0.08);
    });
  });

  // Inspector tabs & live sliders
  $$(".ins-tab").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$(".ins-tab").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      const pane = btn.dataset.ins;
      $$(".ins-pane").forEach((p) => p.classList.toggle("active", p.dataset.pane === pane));
    });
  });
  $("#ed-wpl").addEventListener("input", (e) => ($("#ed-wpl-val").textContent = e.target.value));
  $("#ed-scale").addEventListener("input", (e) => ($("#ed-scale-val").textContent = e.target.value));
  $("#ed-vol").addEventListener("input", (e) => ($("#ed-vol-val").textContent = e.target.value));

  // Attach B-Roll
  $("#btn-add-broll").addEventListener("click", async () => {
    const file = $("#ed-broll-file").files?.[0];
    if (!file) return toast("Choose an image or video B-Roll file first.", true);
    try {
      const fd = new FormData();
      fd.append("file", file);
      fd.append("kind", "broll");
      const res = await fetch("/api/assets/upload", { method: "POST", body: fd });
      const data = await res.json();
      if (!res.ok) throw new Error(data.detail || "Upload failed");
      state.editor.broll.push({
        asset_path: data.path,
        asset_url: data.url,
        start: parseFloat($("#ed-broll-start").value || "0"),
        end: parseFloat($("#ed-broll-end").value || "3"),
        label: file.name,
      });
      renderEditorBRoll();
      toast("B-Roll attached! Click Save & Re-Render to apply.");
    } catch (err) {
      toast(err.message, true);
    }
  });

  // Save & Re-Render Clip
  $("#btn-ed-rerender").addEventListener("click", async () => {
    const btn = $("#btn-ed-rerender");
    btn.disabled = true;
    btn.textContent = "Rendering...";
    $("#ed-status").textContent = "Re-rendering clip with FFmpeg & Pillow captions...";
    try {
      const body = {
        hook_text: $("#ed-hook").value.trim(),
        start: parseFloat($("#ed-start").value),
        end: parseFloat($("#ed-end").value),
        words: state.editor.words,
        style: {
          template: $("#ed-template").value,
          aspect_ratio: $("#ed-aspect").value,
          crop_mode: $("#ed-crop").value,
          facecam_corner: $("#ed-corner").value,
          words_per_line: parseInt($("#ed-wpl").value, 10),
          font_scale: parseFloat($("#ed-scale").value),
          caption_position: $("#ed-position").value,
          primary_color: $("#ed-primary").value,
          highlight_color: $("#ed-highlight").value,
          ai_emojis: $("#ed-emojis").checked,
          auto_cut: $("#ed-autocut").checked,
          auto_zoom: $("#ed-autozoom").checked,
          color_filter: $("#ed-filter").value,
          hook_title_overlay: $("#ed-show-hook").checked,
          cta_text: $("#ed-cta").value.trim(),
          end_screen_text: $("#ed-end-screen").value.trim(),
          bg_music: $("#ed-music").value,
          bg_music_volume: parseInt($("#ed-vol").value, 10) / 100.0,
          underlay_video: $("#ed-crop").value === "gameplay_underlay" ? "kinetic_grid" : "none",
          broll_overlays: state.editor.broll,
        },
      };

      const res = await fetch(`/api/jobs/${state.editor.jobId}/clips/${state.editor.clip.clip_id}`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      const updated = await res.json();
      if (!res.ok) throw new Error(updated.detail || "Re-render failed");

      state.editor.clip = updated;
      $("#ed-video").src = updated.video_url;
      $("#ed-status").textContent = `Updated! Duration: ${fmtDur(updated.duration)}`;
      await loadJobs();
      toast("Clip re-rendered successfully!");
    } catch (err) {
      $("#ed-status").textContent = `Error: ${err.message}`;
      toast(err.message, true);
    } finally {
      btn.disabled = false;
      btn.textContent = "💾 Save & Re-Render Clip";
    }
  });

  $("#btn-ed-close").addEventListener("click", () => {
    $("#ed-video").pause();
    $("#editor-modal").classList.add("hidden");
  });

  // ── Quick Standalone Tools ─────────────────────────────────────────────────
  function bindToolForm(formId, endpoint, resultId, extraLinks = () => "") {
    $(formId).addEventListener("submit", async (e) => {
      e.preventDefault();
      const form = e.currentTarget;
      const btn = form.querySelector("button[type=submit]");
      const out = $(resultId);
      btn.disabled = true;
      const oldTxt = btn.textContent;
      btn.textContent = "Processing...";
      out.classList.add("hidden");
      try {
        const fd = new FormData(form);
        const res = await fetch(endpoint, { method: "POST", body: fd });
        const data = await res.json();
        if (!res.ok) throw new Error(data.detail || "Processing failed");
        out.innerHTML = `
          <video src="${data.url}" controls playsinline></video>
          <div class="inline-row mt-sm">
            <a class="btn-secondary" href="${data.url}" download>⬇ Download MP4</a>
            ${extraLinks(data)}
          </div>
        `;
        out.classList.remove("hidden");
        toast("Tool finished!");
      } catch (err) {
        toast(err.message, true);
      } finally {
        btn.disabled = false;
        btn.textContent = oldTxt;
      }
    });
  }

  bindToolForm("#form-trim", "/api/tools/trim", "#result-trim");
  bindToolForm("#form-crop", "/api/tools/crop", "#result-crop");
  bindToolForm("#form-caption", "/api/tools/caption", "#result-caption", (d) =>
    `<a class="btn-secondary" href="${d.srt_url}" download>⬇ SRT</a>
     <a class="btn-secondary" href="${d.vtt_url}" download>⬇ VTT</a>`
  );

  // ── Channel Automation ─────────────────────────────────────────────────────
  async function loadChannels() {
    try {
      const res = await fetch("/api/channels");
      const channels = await res.json();
      const el = $("#channels-list");
      if (!channels.length) {
        el.innerHTML = `<p class="empty-hint">No channels watched yet. Add any public YouTube channel URL above.</p>`;
        return;
      }
      el.innerHTML = "";
      channels.forEach((ch) => {
        const card = document.createElement("div");
        card.className = "channel-card";
        const vidsHtml = (ch.latest_videos || [])
          .map(
            (v) => `<div class="ch-vid-row">
              <span>${escapeHtml(v.title)}</span>
              <button class="btn-dl btn-clip-vid" data-url="${escapeAttr(v.url)}" data-title="${escapeAttr(v.title)}" data-mode="${ch.video_mode}" data-tpl="${ch.template}">Clip</button>
            </div>`
          )
          .join("");
        card.innerHTML = `
          <div class="channel-head">
            <div>
              <strong>${escapeHtml(ch.name)}</strong>
              <div class="muted">${ch.video_mode} • ${ch.template} • Min Score ${ch.min_viral_score}</div>
            </div>
            <div class="inline-row">
              <button class="btn-ghost btn-ch-check">Refresh</button>
              <button class="btn-ghost btn-ch-del">Delete</button>
            </div>
          </div>
          <div class="channel-vids">${vidsHtml || '<span class="muted">No recent uploads found.</span>'}</div>
        `;
        card.querySelector(".btn-ch-check").addEventListener("click", async () => {
          await fetch(`/api/channels/${ch.channel_id}/check`, { method: "POST" });
          loadChannels();
          toast("Channel refreshed!");
        });
        card.querySelector(".btn-ch-del").addEventListener("click", async () => {
          await fetch(`/api/channels/${ch.channel_id}`, { method: "DELETE" });
          loadChannels();
        });
        card.querySelectorAll(".btn-clip-vid").forEach((b) => {
          b.addEventListener("click", async () => {
            $$('.nav-tab[data-view="studio"]')[0].click();
            state.videoMode = b.dataset.mode;
            state.template = b.dataset.tpl;
            await submitJob({ source_type: "url", url: b.dataset.url, title: b.dataset.title });
            toast(`Started clipping "${b.dataset.title}"`);
          });
        });
        el.appendChild(card);
      });
    } catch {
      /* ignore */
    }
  }

  $("#form-add-channel").addEventListener("submit", async (e) => {
    e.preventDefault();
    const url = $("#ch-url").value.trim();
    if (!url) return;
    try {
      const res = await fetch("/api/channels", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          url,
          min_viral_score: parseInt($("#ch-score").value || "75", 10),
          video_mode: $("#ch-mode").value,
          template: $("#ch-tpl").value,
        }),
      });
      if (!res.ok) throw new Error("Failed to add channel");
      $("#ch-url").value = "";
      loadChannels();
      toast("Channel added to watchlist!");
    } catch (err) {
      toast(err.message, true);
    }
  });

  // ── Optional AI Settings Modal ─────────────────────────────────────────────
  $("#btn-open-settings").addEventListener("click", async () => {
    try {
      const res = await fetch("/api/settings");
      const s = await res.json();
      $("#set-provider").value = s.ai_provider || "local";
      $("#set-ollama-url").value = s.ollama_url || "http://localhost:11434";
      $("#set-ollama-model").value = s.ollama_model || "llama3.2";
      $("#set-gemini").placeholder = s.has_gemini_key ? "Key saved (leave blank to keep)" : "Optional Gemini API Key";
      $("#set-openai").placeholder = s.has_openai_key ? "Key saved (leave blank to keep)" : "Optional OpenAI API Key";
    } catch { /* ignore */ }
    $("#settings-modal").classList.remove("hidden");
  });
  $("#btn-close-settings").addEventListener("click", () => $("#settings-modal").classList.add("hidden"));
  $("#btn-save-settings").addEventListener("click", async () => {
    try {
      await fetch("/api/settings", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          ai_provider: $("#set-provider").value,
          gemini_api_key: $("#set-gemini").value.trim(),
          openai_api_key: $("#set-openai").value.trim(),
          ollama_url: $("#set-ollama-url").value.trim(),
          ollama_model: $("#set-ollama-model").value.trim(),
        }),
      });
      $("#set-gemini").value = "";
      $("#set-openai").value = "";
      $("#settings-modal").classList.add("hidden");
      toast("AI settings saved!");
    } catch {
      toast("Failed to save settings", true);
    }
  });

  function escapeHtml(s) {
    return String(s || "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  }
  function escapeAttr(s) {
    return escapeHtml(s);
  }

  // Boot
  checkHealth();
  loadJobs();
})();
