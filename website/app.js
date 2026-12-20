(() => {
  const $ = (s) => document.querySelector(s);
  const $$ = (s) => Array.from(document.querySelectorAll(s));
  const RELEASE = "https://github.com/juned77/OpenSsemble/releases/tag/v2.0.0";
  const DMG = "https://github.com/juned77/OpenSsemble/releases/download/v2.0.0/OpenSsemble_2.0.0_aarch64.dmg";
  const EXE = "https://github.com/juned77/OpenSsemble/releases/download/v2.0.0/OpenSsemble_2.0.0_x64-setup.exe";
  const MSI = "https://github.com/juned77/OpenSsemble/releases/download/v2.0.0/OpenSsemble_2.0.0_x64_en-US.msi";

  const toast = (msg) => {
    const el = $("#toast");
    el.textContent = msg;
    el.classList.remove("hidden");
    clearTimeout(toast._t);
    toast._t = setTimeout(() => el.classList.add("hidden"), 2800);
  };

  const ua = navigator.userAgent.toLowerCase();
  const primary = $("#primary-download");
  const exe = $("#exe-link");
  const msi = $("#msi-link");
  primary.href = DMG;
  exe.href = EXE;
  msi.href = MSI;
  if (ua.includes("win")) {
    primary.href = EXE;
    primary.textContent = "Download for Windows (.exe)";
    exe.classList.add("hidden");
  } else if (ua.includes("mac")) {
    primary.href = DMG;
    primary.textContent = "Download for macOS (.dmg)";
  } else {
    primary.href = RELEASE;
    primary.textContent = "View GitHub Releases";
  }

  $("#copy-clone").addEventListener("click", async () => {
    await navigator.clipboard.writeText($("#clone-cmd").textContent);
    toast("Clone command copied");
  });

  const topbar = $(".topbar");
  const navToggle = $("#nav-toggle");
  const closeNav = () => {
    topbar.classList.remove("nav-open");
    navToggle.setAttribute("aria-expanded", "false");
    navToggle.textContent = "Menu";
  };
  navToggle.addEventListener("click", () => {
    const open = !topbar.classList.contains("nav-open");
    topbar.classList.toggle("nav-open", open);
    navToggle.setAttribute("aria-expanded", String(open));
    navToggle.textContent = open ? "Close" : "Menu";
  });
  $$("#site-nav a, .top-actions a").forEach((link) => link.addEventListener("click", closeNav));
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") closeNav();
  });

  fetch("https://api.github.com/repos/juned77/OpenSsemble")
    .then((r) => r.json())
    .then((d) => {
      if (typeof d.stargazers_count === "number") $("#stars-pill").textContent = `★ ${d.stargazers_count} GitHub`;
    })
    .catch(() => {});

  const words = ["MAKE", "CLIPS", "THAT", "HIT", "HARD", "TODAY"];
  const chips = $("#word-chips");
  const paintCaption = () => {
    const live = words.filter((w) => !w.startsWith("~"));
    const mid = live[1] || live[0] || "CLIP";
    $("#caption-live").innerHTML = `${live[0] || ""} <b>${mid}</b> ${live.slice(2).join(" ")}`.trim();
  };
  const renderWords = () => {
    chips.innerHTML = "";
    words.forEach((w, i) => {
      const el = document.createElement("span");
      el.className = `word-chip ${w.startsWith("~") ? "cut" : ""}`;
      el.innerHTML = `${w.replace("~", "")} <button type="button" aria-label="Cut word">×</button>`;
      el.querySelector("button").addEventListener("click", () => {
        words[i] = words[i].startsWith("~") ? words[i].slice(1) : `~${words[i]}`;
        renderWords();
        paintCaption();
      });
      chips.appendChild(el);
    });
  };
  renderWords();
  paintCaption();

  $$("#tpl-row .chip").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$("#tpl-row .chip").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      $("#caption-live").className = `caption-live ${btn.dataset.tpl}`;
    });
  });
  $$("#ratio-row .chip").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$("#ratio-row .chip").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      $("#play-stage").className = `play-stage ratio-${btn.dataset.ratio}`;
    });
  });
  $("#toggle-hook").addEventListener("change", (e) => $("#hook-banner").classList.toggle("hidden", !e.target.checked));
  $("#toggle-badge").addEventListener("change", (e) => $("#keyword-badge").classList.toggle("hidden", !e.target.checked));
  $$("#swatches .swatch").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$("#swatches .swatch").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      document.documentElement.style.setProperty("--accent", btn.dataset.color);
    });
  });

  $$("#doc-tabs .chip").forEach((btn) => {
    btn.addEventListener("click", () => {
      $$("#doc-tabs .chip").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      $$(".doc-pane").forEach((p) => p.classList.toggle("active", p.dataset.pane === btn.dataset.tab));
    });
  });

  const fallback = [
    { title: "Auto-publish drafts", body: "Send finished clips to YouTube Shorts / TikTok drafts.", html_url: "https://github.com/juned77/OpenSsemble/issues/new?labels=feature-request" },
    { title: "Batch folder ingest", body: "Drop a folder of VODs and queue overnight renders.", html_url: "https://github.com/juned77/OpenSsemble/issues/new?labels=feature-request" },
    { title: "Custom caption fonts", body: "Import OFL fonts beyond Montserrat ExtraBold.", html_url: "https://github.com/juned77/OpenSsemble/issues/new?labels=feature-request" },
  ];
  const escapeHtml = (s) => String(s || "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  const renderRoadmap = (items) => {
    $("#roadmap-grid").innerHTML = items.map((it) => `
      <article>
        <h3>${escapeHtml(it.title)}</h3>
        <p class="muted">${escapeHtml((it.body || "Open feature request").slice(0, 140))}</p>
        <a href="${escapeHtml(it.html_url)}" target="_blank" rel="noopener">Open issue →</a>
      </article>
    `).join("");
  };
  renderRoadmap(fallback);
  fetch("https://api.github.com/repos/juned77/OpenSsemble/issues?labels=feature-request&state=open&per_page=12")
    .then((r) => r.json())
    .then((items) => {
      if (Array.isArray(items) && items.length) renderRoadmap(items);
    })
    .catch(() => {});

  const openModal = () => {
    closeNav();
    $("#feature-modal").classList.remove("hidden");
  };
  const closeModal = () => $("#feature-modal").classList.add("hidden");
  $("#open-feature").addEventListener("click", openModal);
  $("#open-feature-2").addEventListener("click", openModal);
  $("#close-feature").addEventListener("click", closeModal);
  const issuePayload = () => {
    const title = ($("#fr-title").value || "Feature request").trim();
    const body = ($("#fr-body").value || "Describe the workflow you want.").trim();
    const text = `### Feature request\n\n${body}\n\n---\nSubmitted from the OpenSsemble website`;
    return {
      title,
      text,
      url: `https://github.com/juned77/OpenSsemble/issues/new?labels=feature-request&title=${encodeURIComponent(title)}&body=${encodeURIComponent(text)}`,
    };
  };
  $("#fr-github").addEventListener("click", () => window.open(issuePayload().url, "_blank", "noopener"));
  $("#fr-copy").addEventListener("click", async () => {
    const issue = issuePayload();
    await navigator.clipboard.writeText(`${issue.title}\n\n${issue.text}`);
    toast("Feature request copied");
  });

  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (!reduceMotion) {
    document.documentElement.classList.add("js-animate");
    const revealSelector = ".section, .steps article, .bento article, .installer-card, details, .roadmap-grid article";
    const io = new IntersectionObserver((entries) => {
      entries.forEach((entry) => {
        if (!entry.isIntersecting) return;
        entry.target.classList.add("in");
        io.unobserve(entry.target);
      });
    }, { threshold: 0.05, rootMargin: "0px 0px -4% 0px" });
    const observeReveals = (root = document) => {
      Array.from(root.querySelectorAll(revealSelector)).forEach((el, i) => {
        if (el.classList.contains("reveal")) return;
        el.classList.add("reveal");
        el.style.setProperty("--reveal-delay", `${Math.min(i % 6, 5) * 55}ms`);
        io.observe(el);
      });
    };
    observeReveals();
    const roadmap = $("#roadmap-grid");
    new MutationObserver(() => observeReveals(roadmap)).observe(roadmap, { childList: true });
  }
})();
