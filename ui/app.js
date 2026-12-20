(() => {
  "use strict";

  const state = {
    videoMode: "talking",
    preferredLength: "medium",
    template: "hormozi",
    jobs: [],
    activeJobId: null,
    pollTimer: null,
    editor: { jobId: null, clip: null, words: [], broll: [] },
  };

  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => Array.from(document.querySelectorAll(sel));

  function toast(msg, isError = false) {
    const el = $("#toast");
    el.textContent = msg;
    el.classList.toggle("error", Boolean(isError));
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

  function escapeHtml(s) {
    return String(s || "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  }

  function gatherStyle() {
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

  // Nav tabs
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

  $("#btn-toggle-params").addEventListener("click", () => {
    $("#params-bar").classList.toggle("hidden");
  });

  function setVideoMode(mode) {
    state.videoMode = mode;
    $$("#video-mode-group .seg").forEach((b) => b.classList.toggle("active", b.dataset.mode === mode));
    $$("#video-mode-cards .mode-card").forEach((b) => b.classList.toggle("active", b.dataset.mode === mode));
    if (state.videoMode === "game") {
      $("#opt-crop-mode").value = "game_split";
    } else if ($("#opt-crop-mode").value === "game_split") {
      $("#opt-crop-mode").value = "auto";
    }
  }

  $$("#video-mode-group .seg, #video-mode-cards .mode-card").forEach((btn) => {
    btn.addEventListener("click", () => setVideoMode(btn.dataset.mode));
  });

  $$("#length-group .seg").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$("#length-group .seg").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      state.preferredLength = btn.dataset.length;
    });
  });

  function setTemplate(tpl) {
    state.template = tpl;
    $$("#template-group .tpl-pill").forEach((b) => b.classList.toggle("active", b.dataset.tpl === tpl));
    $$("#template-cards .phone-card").forEach((b) => b.classList.toggle("active", b.dataset.tpl === tpl));
  }

  $$("#template-group .tpl-pill, #template-cards .phone-card").forEach((btn) => {
    btn.addEventListener("click", () => setTemplate(btn.dataset.tpl));
  });

  async function checkHealth() {
    try {
      const res = await fetch("/api/health");
      const data = await res.json();
      const pill = $("#health-indicator");
      const caps = data.capabilities || {};
      if (caps.ffmpeg && (caps.whisper_cpp || caps.whisper)) {
        pill.classList.add("ok");
        pill.querySelector(".label").textContent = caps.videotoolbox ? "Ready · GPU" : "Ready";
      } else {
        pill.querySelector(".label").textContent = !caps.ffmpeg ? "No FFmpeg" : "No Whisper";
      }
    } catch {
      $("#health-indicator .label").textContent = "Offline";
    }
  }

  $("#btn-probe-url").addEventListener("click", async () => {
    const url = $("#url-input").value.trim();
    if (!url) return toast("Paste a video URL first.", true);
    const btn = $("#btn-probe-url");
    btn.disabled = true;
    btn.textContent = "Inspecting";
    try {
      const res = await fetch("/api/probe-url", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ url }),
      });
      const data = await res.json();
      if (!res.ok) throw new Error(data.detail || "Failed to inspect URL");
      $("#url-thumb").src = data.thumbnail || "";
      $("#url-title").textContent = data.title || url;
      $("#url-sub").textContent = [data.extractor, data.uploader, fmtDur(data.duration)].filter(Boolean).join(" · ");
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
      toast("Metadata loaded");
    } catch (err) {
      toast(err.message, true);
    } finally {
      btn.disabled = false;
      btn.textContent = "Inspect";
    }
  });

  async function submitJob(extra) {
    const payload = {
      video_mode: state.videoMode,
      preferred_length: state.preferredLength,
      max_clips: Math.max(1, Math.min(12, parseInt($("#max-clips").value || "4", 10))),
      whisper_model: $("#cfg-whisper").value,
      spoken_language: $("#cfg-spoken-lang").value,
      translate_to: $("#cfg-translate-lang").value || null,
      style: gatherStyle(),
      ...extra,
    };
    const res = await fetch("/api/jobs/create", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const job = await res.json();
    if (!res.ok) throw new Error(job.detail || "Failed to start job");
    state.activeJobId = job.job_id;
    showProgress(job);
    await loadJobs();
    startPolling(job.job_id);
    return job;
  }

  $("#btn-generate-url").addEventListener("click", async () => {
    const url = $("#url-input").value.trim();
    if (!url) return toast("Paste a video URL first.", true);
    const btn = $("#btn-generate-url");
    btn.disabled = true;
    btn.textContent = "Starting";
    try {
      const s = parseFloat($("#tf-start").value);
      const e = parseFloat($("#tf-end").value);
      await submitJob({
        source_type: "url",
        url,
        timeframe_start: Number.isFinite(s) && s >= 0 ? s : null,
        timeframe_end: Number.isFinite(e) && e > 0 ? e : null,
        audio_language_track: $("#audio-track-select").value !== "auto" ? $("#audio-track-select").value : null,
      });
      toast("Job started");
    } catch (err) {
      toast(err.message, true);
    } finally {
      btn.disabled = false;
      btn.textContent = "Generate Clips";
    }
  });

  $("#btn-try-demo").addEventListener("click", async () => {
    const btn = $("#btn-try-demo");
    btn.disabled = true;
    try {
      await submitJob({
        source_type: "demo",
        title: "Sample: Creator Talk & Shorts Hooks",
        preferred_length: state.preferredLength === "long" ? "short" : state.preferredLength,
      });
      toast("Running sample pipeline");
    } catch (err) {
      toast(err.message, true);
    } finally {
      setTimeout(() => (btn.disabled = false), 1500);
    }
  });

  const dropzone = $("#dropzone");
  const fileInput = $("#file-input");
  async function handleUpload(file) {
    if (!file) return;
    $("#dz-label").textContent = `Uploading ${file.name}...`;
    try {
      const fd = new FormData();
      fd.append("file", file);
      const res = await fetch("/api/upload", { method: "POST", body: fd });
      const data = await res.json();
      if (!res.ok) throw new Error(data.detail || "Upload failed");
      $("#dz-label").textContent = file.name;
      await submitJob({
        source_type: "upload",
        upload_id: data.upload_id,
        upload_path: data.path,
        title: file.name.replace(/\.[^.]+$/, ""),
      });
      toast("Upload complete — processing started");
    } catch (err) {
      toast(err.message, true);
      $("#dz-label").textContent = "Upload video file";
    }
  }
  fileInput.addEventListener("change", (e) => handleUpload(e.target.files?.[0]));
  dropzone.addEventListener("dragover", (e) => { e.preventDefault(); dropzone.classList.add("drag"); });
  dropzone.addEventListener("dragleave", () => dropzone.classList.remove("drag"));
  dropzone.addEventListener("drop", (e) => { e.preventDefault(); dropzone.classList.remove("drag"); handleUpload(e.dataTransfer.files?.[0]); });

  function pipelineIndex(job) {
    const stage = String(job.stage || job.status || "").toLowerCase();
    if (job.status === "completed" || stage === "completed") return 5;
    if (stage.includes("render")) return 3;
    if (stage.includes("scor")) return 2;
    if (stage.includes("transcri") || stage.includes("translat")) return 1;
    return 0;
  }

  function updatePipeline(job) {
    const idx = pipelineIndex(job);
    $$("#pipeline-tracker li").forEach((el, i) => {
      el.classList.toggle("done", i < idx || job.status === "completed");
      el.classList.toggle("active", i === idx && job.status !== "completed" && job.status !== "failed");
    });
  }

  function showProgress(job) {
    const card = $("#active-job-card");
    if (job.status === "completed") {
      card.classList.add("hidden");
      return;
    }
    const wasHidden = card.classList.contains("hidden");
    card.classList.remove("hidden");
    const chip = $("#job-stage-badge");
    chip.textContent = job.stage || job.status;
    chip.classList.toggle("error", job.status === "failed");
    $("#job-title-label").textContent = job.source_title || "Processing";
    $("#job-pct").textContent = `${job.progress || 0}%`;
    $("#job-bar").style.width = `${job.progress || 0}%`;
    $("#job-msg").textContent = job.error ? job.error : job.message || "";
    updatePipeline(job);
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
        showProgress(job);
        const i = state.jobs.findIndex((j) => j.job_id === job.job_id);
        if (i >= 0) state.jobs[i] = job;
        renderJobsList();
        if (state.activeJobId === job.job_id) renderClips(job);
        if (job.status === "completed" || job.status === "failed") {
          clearInterval(state.pollTimer);
          toast(
            job.status === "completed" ? `Generated ${job.clips.length} clip(s)` : `Failed: ${job.error || "Unknown error"}`,
            job.status === "failed"
          );
        }
      } catch {}
    }, 1500);
  }

  async function loadJobs() {
    try {
      const res = await fetch("/api/jobs");
      state.jobs = await res.json();
      if (!state.activeJobId && state.jobs.length > 0) state.activeJobId = state.jobs[0].job_id;
      renderJobsList();
      const active = state.jobs.find((j) => j.job_id === state.activeJobId);
      if (active) {
        renderClips(active);
        if (active.status === "running" || active.status === "queued") {
          showProgress(active);
          startPolling(active.job_id);
        }
      }
    } catch {}
  }

  function renderJobsList() {
    const el = $("#jobs-list");
    if (!state.jobs.length) {
      el.innerHTML = `<p class="empty-note">No projects yet.</p>`;
      return;
    }
    el.innerHTML = "";
    state.jobs.forEach((job) => {
      const item = document.createElement("div");
      item.className = `job-item ${job.job_id === state.activeJobId ? "active" : ""}`;
      const right =
        job.status === "completed"
          ? `${job.clips?.length || 0} clips`
          : job.status === "failed"
            ? `<span class="status-failed">Failed</span>`
            : `${job.progress || 0}%`;
      const thumb = job.clips?.[0]?.thumb_url || "/static/assets/hero-studio.jpg";
      item.innerHTML = `
        <img class="job-thumb" src="${thumb}" alt="" />
        <div>
          <div class="job-item-head">
            <div class="job-item-title">${escapeHtml(job.source_title)}</div>
            <button class="job-del-btn" type="button" title="Delete">×</button>
          </div>
          <div class="job-item-meta mono">
            <span>${job.video_mode} · ${fmtDur(job.source_duration)}</span>
            <span>${right}</span>
          </div>
        </div>
      `;
      item.querySelector(".job-del-btn").addEventListener("click", async (e) => {
        e.stopPropagation();
        await fetch(`/api/jobs/${job.job_id}`, { method: "DELETE" });
        state.jobs = state.jobs.filter((j) => j.job_id !== job.job_id);
        if (state.activeJobId === job.job_id) state.activeJobId = state.jobs[0]?.job_id || null;
        renderJobsList();
        const next = state.jobs.find((j) => j.job_id === state.activeJobId);
        if (next) {
          renderClips(next);
          showProgress(next);
        } else {
          $("#active-job-card").classList.add("hidden");
          $("#active-project-title").textContent = "Clips";
          $("#active-project-meta").textContent = "Select or generate a project";
          $("#clips-grid").innerHTML = "";
        }
        toast("Project deleted");
      });
      item.addEventListener("click", () => {
        state.activeJobId = job.job_id;
        renderJobsList();
        renderClips(job);
        showProgress(job);
        if (job.status === "running" || job.status === "queued") startPolling(job.job_id);
      });
      el.appendChild(item);
    });
  }

  function renderClips(job) {
    $("#active-project-title").textContent = job.source_title || "Clips";
    $("#active-project-meta").textContent = [
      `${job.clips?.length || 0} clips`,
      job.detected_language ? job.detected_language.toUpperCase() : null,
      job.translated_to ? `→ ${job.translated_to.toUpperCase()}` : null,
      job.source_duration ? fmtDur(job.source_duration) : null,
    ].filter(Boolean).join(" · ");

    const grid = $("#clips-grid");
    if (!job.clips || !job.clips.length) {
      grid.innerHTML =
        job.status === "running" || job.status === "queued"
          ? `<p class="muted">Rendering clips...</p>`
          : `<p class="muted">${escapeHtml(job.error || "No clips available.")}</p>`;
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
          <span class="score-badge ${Number(clip.viral_score) >= 80 ? "hot" : ""}">🔥 ${clip.viral_score}</span>
          <span class="dur-badge">${fmtDur(clip.duration)}</span>
        </div>
        <div class="clip-body">
          <h4 class="clip-title">${escapeHtml(clip.title)}</h4>
          <div class="clip-stats">
            <span class="stat-tag">H ${bd.hook ?? "-"}</span>
            <span class="stat-tag">E ${bd.energy ?? "-"}</span>
            <span class="stat-tag">P ${bd.pace ?? "-"}</span>
            <span class="stat-tag">${escapeHtml(clip.style?.template || "hormozi")}</span>
          </div>
          <p class="clip-desc">${escapeHtml(clip.description || "")}</p>
          <div class="clip-actions">
            <button class="btn-secondary btn-edit-clip">Edit clip</button>
            <div class="clip-dl-row">
              <a class="dl-btn" href="${clip.video_url}" download="${clip.clip_id}.mp4">MP4</a>
              <a class="dl-btn" href="${clip.srt_url}" download="${clip.clip_id}.srt">SRT</a>
              <a class="dl-btn" href="${clip.vtt_url}" download="${clip.clip_id}.vtt">VTT</a>
              <button class="dl-btn btn-copy-meta">COPY</button>
            </div>
          </div>
        </div>
      `;
      card.querySelector(".btn-edit-clip").addEventListener("click", () => openEditor(job.job_id, clip));
      card.querySelector(".btn-copy-meta").addEventListener("click", () => {
        navigator.clipboard?.writeText(`${clip.title}\n\n${clip.description}\n\n${tags}`);
        toast("Copied metadata");
      });
      grid.appendChild(card);
    });
  }

  $("#btn-refresh-jobs").addEventListener("click", loadJobs);

  // Editor modal
  function openEditor(jobId, clip) {
    state.editor.jobId = jobId;
    state.editor.clip = structuredClone(clip);
    state.editor.words = structuredClone(clip.words || []);
    state.editor.broll = structuredClone(clip.style?.broll_overlays || []);

    $("#ed-clip-title").textContent = clip.title;
    $("#ed-video").src = clip.video_url;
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
    const vp = Math.round((st.bg_music_volume ?? 0.12) * 100);
    $("#ed-vol").value = vp;
    $("#ed-vol-val").textContent = vp;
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
    state.editor.words.forEach((w) => {
      const chip = document.createElement("span");
      chip.className = `word-chip ${w.deleted ? "deleted" : ""}`;
      chip.dataset.relStart = Math.max(0, w.start - clipStart).toFixed(2);
      chip.dataset.relEnd = Math.max(0, w.end - clipStart).toFixed(2);

      const tSpan = document.createElement("span");
      tSpan.textContent = w.display_word;
      tSpan.addEventListener("click", () => ($("#ed-video").currentTime = Math.max(0, w.start - clipStart)));
      tSpan.addEventListener("dblclick", (e) => {
        e.stopPropagation();
        const next = prompt("Edit word:", w.display_word);
        if (next !== null && next.trim()) {
          w.display_word = next.trim();
          w.word = next.trim();
          renderEditorWords();
        }
      });

      const del = document.createElement("span");
      del.className = "wx";
      del.textContent = w.deleted ? "+" : "×";
      del.addEventListener("click", (e) => {
        e.stopPropagation();
        w.deleted = !w.deleted;
        renderEditorWords();
      });

      chip.appendChild(tSpan);
      chip.appendChild(del);
      grid.appendChild(chip);
    });
  }

  function renderEditorBRoll() {
    const list = $("#ed-broll-list");
    list.innerHTML = "";
    state.editor.broll.forEach((br, i) => {
      const row = document.createElement("div");
      row.className = "broll-item mono";
      row.innerHTML = `<span>${escapeHtml(br.label || "B-Roll")} (${br.start}s–${br.end}s)</span><button class="icon-btn" type="button">×</button>`;
      row.querySelector("button").addEventListener("click", () => {
        state.editor.broll.splice(i, 1);
        renderEditorBRoll();
      });
      list.appendChild(row);
    });
  }

  $("#ed-video").addEventListener("timeupdate", () => {
    const t = $("#ed-video").currentTime;
    $$("#ed-words-grid .word-chip").forEach((chip) => {
      const st = parseFloat(chip.dataset.relStart);
      const en = parseFloat(chip.dataset.relEnd);
      chip.classList.toggle("active", t >= st && t <= en + 0.08);
    });
  });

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

  $("#btn-add-broll").addEventListener("click", async () => {
    const file = $("#ed-broll-file").files?.[0];
    if (!file) return toast("Select an image or video first.", true);
    const fd = new FormData();
    fd.append("file", file);
    fd.append("kind", "broll");
    try {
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
      toast("B-Roll attached");
    } catch (err) {
      toast(err.message, true);
    }
  });

  $("#btn-ed-rerender").addEventListener("click", async () => {
    const btn = $("#btn-ed-rerender");
    btn.disabled = true;
    btn.textContent = "Rendering";
    $("#ed-status").textContent = "Rendering clip...";
    try {
      const res = await fetch(`/api/jobs/${state.editor.jobId}/clips/${state.editor.clip.clip_id}`, {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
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
        }),
      });
      const updated = await res.json();
      if (!res.ok) throw new Error(updated.detail || "Render failed");
      state.editor.clip = updated;
      $("#ed-video").src = updated.video_url;
      $("#ed-status").textContent = `Updated · ${fmtDur(updated.duration)}`;
      await loadJobs();
      toast("Clip updated");
    } catch (err) {
      $("#ed-status").textContent = err.message;
      toast(err.message, true);
    } finally {
      btn.disabled = false;
      btn.textContent = "Save & Render";
    }
  });

  $("#btn-ed-close").addEventListener("click", () => {
    $("#ed-video").pause();
    $("#editor-modal").classList.add("hidden");
  });

  // Quick tools
  function bindTool(formId, endpoint, resultId, extraLinks = () => "") {
    $(formId).addEventListener("submit", async (e) => {
      e.preventDefault();
      const form = e.currentTarget;
      const btn = form.querySelector("button[type=submit]");
      const out = $(resultId);
      const old = btn.textContent;
      btn.disabled = true;
      btn.textContent = "Processing";
      out.classList.add("hidden");
      try {
        const res = await fetch(endpoint, { method: "POST", body: new FormData(form) });
        const data = await res.json();
        if (!res.ok) throw new Error(data.detail || "Failed");
        out.innerHTML = `<video src="${data.url}" controls playsinline></video><div class="dl-strip"><a class="btn-secondary" href="${data.url}" download>Download MP4</a>${extraLinks(data)}</div>`;
        out.classList.remove("hidden");
        toast("Done");
      } catch (err) {
        toast(err.message, true);
      } finally {
        btn.disabled = false;
        btn.textContent = old;
      }
    });
  }
  bindTool("#form-trim", "/api/tools/trim", "#result-trim");
  bindTool("#form-crop", "/api/tools/crop", "#result-crop");
  bindTool("#form-caption", "/api/tools/caption", "#result-caption", (d) =>
    `<a class="btn-secondary" href="${d.srt_url}" download>SRT</a><a class="btn-secondary" href="${d.vtt_url}" download>VTT</a>`
  );

  // Channels
  async function loadChannels() {
    try {
      const res = await fetch("/api/channels");
      const channels = await res.json();
      const el = $("#channels-list");
      if (!channels.length) {
        el.innerHTML = `<p class="empty-note">No channels tracked yet.</p>`;
        return;
      }
      el.innerHTML = "";
      channels.forEach((ch) => {
        const card = document.createElement("div");
        card.className = "channel-card";
        const vids = (ch.latest_videos || [])
          .map((v) => `<div class="ch-vid-row"><span>${escapeHtml(v.title)}</span><button class="dl-btn btn-clip-vid" data-url="${escapeHtml(v.url)}" data-title="${escapeHtml(v.title)}" data-mode="${ch.video_mode}" data-tpl="${ch.template}">CLIP</button></div>`)
          .join("");
        card.innerHTML = `
          <div class="channel-head">
            <div><strong>${escapeHtml(ch.name)}</strong><div class="muted mono">${ch.video_mode} · ${ch.template} · min ${ch.min_viral_score}</div></div>
            <div style="display:flex;gap:4px">
              <button class="btn-secondary btn-ch-check">Refresh</button>
              <button class="icon-btn btn-ch-del" title="Remove">×</button>
            </div>
          </div>
          <div class="ch-vids">${vids || '<span class="muted">No recent uploads.</span>'}</div>
        `;
        card.querySelector(".btn-ch-check").addEventListener("click", async () => {
          await fetch(`/api/channels/${ch.channel_id}/check`, { method: "POST" });
          loadChannels();
        });
        card.querySelector(".btn-ch-del").addEventListener("click", async () => {
          await fetch(`/api/channels/${ch.channel_id}`, { method: "DELETE" });
          loadChannels();
        });
        card.querySelectorAll(".btn-clip-vid").forEach((b) => {
          b.addEventListener("click", async () => {
            $$('.nav-tab[data-view="studio"]')[0].click();
            setVideoMode(b.dataset.mode);
            setTemplate(b.dataset.tpl);
            await submitJob({ source_type: "url", url: b.dataset.url, title: b.dataset.title });
          });
        });
        el.appendChild(card);
      });
    } catch {}
  }

  $("#form-add-channel").addEventListener("submit", async (e) => {
    e.preventDefault();
    const url = $("#ch-url").value.trim();
    if (!url) return;
    await fetch("/api/channels", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        url,
        min_viral_score: parseInt($("#ch-score").value || "75", 10),
        video_mode: $("#ch-mode").value,
        template: $("#ch-tpl").value,
      }),
    });
    $("#ch-url").value = "";
    loadChannels();
    toast("Channel added");
  });

  // Settings
  $("#btn-open-settings").addEventListener("click", async () => {
    try {
      const s = await (await fetch("/api/settings")).json();
      $("#set-provider").value = s.ai_provider || "local";
      $("#set-ollama-url").value = s.ollama_url || "http://localhost:11434";
      $("#set-ollama-model").value = s.ollama_model || "llama3.2";
      $("#set-gemini").placeholder = s.has_gemini_key ? "Saved (leave blank to keep)" : "Optional";
      $("#set-openai").placeholder = s.has_openai_key ? "Saved (leave blank to keep)" : "Optional";
    } catch {}
    $("#settings-modal").classList.remove("hidden");
  });
  $("#btn-close-settings").addEventListener("click", () => $("#settings-modal").classList.add("hidden"));
  $("#btn-save-settings").addEventListener("click", async () => {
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
    toast("Settings saved");
  });

  function featureIssueUrl() {
    const title = ($("#fr-title").value || "Feature request").trim();
    const body = ($("#fr-body").value || "").trim();
    const text = `### Feature request\n\n${body || "Describe the workflow you want."}\n\n---\nSubmitted from OpenSsemble Studio`;
    return {
      title,
      text,
      url: `https://github.com/juned77/OpenSsemble/issues/new?labels=feature-request&title=${encodeURIComponent(title)}&body=${encodeURIComponent(text)}`,
    };
  }

  $("#btn-feature-request").addEventListener("click", () => $("#feature-modal").classList.remove("hidden"));
  $("#btn-close-feature").addEventListener("click", () => $("#feature-modal").classList.add("hidden"));
  $("#btn-fr-github").addEventListener("click", () => {
    const issue = featureIssueUrl();
    window.open(issue.url, "_blank", "noopener");
  });
  $("#btn-fr-copy").addEventListener("click", async () => {
    const issue = featureIssueUrl();
    try {
      await navigator.clipboard.writeText(`${issue.title}\n\n${issue.text}`);
      toast("Feature request copied");
    } catch {
      toast("Copy failed — select the text manually", true);
    }
  });

  checkHealth();
  loadJobs();
})();
