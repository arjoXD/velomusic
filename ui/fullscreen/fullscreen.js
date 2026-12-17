  // --- Limusic-Style Stage Fullscreen View (press V) ---
  const STAGE_LAYOUTS = ["split", "lyrics", "cover"];
  let stageOpen = false;
  let stageTimer = null;
  let stageWaveRaf = null;
  let lastStageWaveMs = 0;
  let stageIdle = null;
  let stageArt = null;
  let stageSeeking = false;
  let stageVideoKey = "";
  let stageHls = null;
  let lastStageLyricIdx = -999;
  let stageLayout = localStorage.getItem("velomusic.stageLayout");
  if (!STAGE_LAYOUTS.includes(stageLayout)) stageLayout = "split";

  const stage = document.createElement("section");
  stage.id = "stage";
  stage.setAttribute("aria-label", "Fullscreen player");
  stage.innerHTML = `
    <canvas class="stage-bg" aria-hidden="true"></canvas>
    <div class="stage-scrim" aria-hidden="true"></div>
    <header class="stage-chrome">
      <span class="stage-clock"></span>
      <div class="stage-top-actions">
        <div class="stage-layout-pills">
          <button type="button" data-layout="split" title="Cover & Lyrics" aria-label="Cover and Lyrics">
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <rect x="3" y="5" width="8" height="14" rx="2"/>
              <path d="M15 8h6M15 12h6M15 16h4"/>
            </svg>
          </button>
          <button type="button" data-layout="lyrics" title="Lyrics Only" aria-label="Lyrics Only">
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round">
              <path d="M5 7h14M5 12h14M5 17h9"/>
            </svg>
          </button>
          <button type="button" data-layout="cover" title="Cover Only" aria-label="Cover Only">
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round">
              <rect x="4" y="4" width="16" height="16" rx="3"/>
              <circle cx="12" cy="12" r="3.5"/>
            </svg>
          </button>
        </div>
        <button type="button" class="stage-exit-btn" data-act="exit" title="Exit Fullscreen (Esc)" aria-label="Exit Fullscreen">
          <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
            <path d="M18 6L6 18M6 6l12 12"/>
          </svg>
        </button>
      </div>
    </header>
    <div class="stage-body">
      <div class="stage-left">
        <div class="stage-art-wrap" hidden>
          <img class="stage-art" alt="" hidden />
          <video class="stage-art-video" autoplay loop muted playsinline hidden></video>
        </div>
        <div class="stage-title"></div>
        <div class="stage-artist"></div>
      </div>
      <div class="stage-lyrics">
        <p></p><p class="near"></p><p class="now"></p><p class="near"></p><p></p>
      </div>
    </div>
    <footer class="stage-chrome stage-footer">
      <div class="stage-seek-row">
        <span class="stage-time stage-elapsed">0:00</span>
        <div class="seek-wave-wrap stage-seek-wrap">
          <canvas class="seek-wave-canvas stage-seek-wave" aria-hidden="true"></canvas>
          <input class="stage-seek" type="range" min="0" max="100" step="0.1" value="0" aria-label="Seek" />
        </div>
        <span class="stage-time stage-total">0:00</span>
      </div>
      <div class="stage-transport">
        <button type="button" class="stage-ctrl-btn" data-act="btn-prev" title="Previous" aria-label="Previous">
          <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><path d="M6 6h2v12H6zm3.5 6l8.5 6V6z"/></svg>
        </button>
        <button type="button" class="stage-play-btn" data-act="btn-play" title="Play / Pause" aria-label="Play or Pause">
          <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5v14l11-7z"/></svg>
        </button>
        <button type="button" class="stage-ctrl-btn" data-act="btn-next" title="Next" aria-label="Next">
          <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><path d="M6 18l8.5-6L6 6zM16 6v12h2V6z"/></svg>
        </button>
      </div>
    </footer>`;
  document.body.appendChild(stage);

  const stageEl = (sel) => stage.querySelector(sel);
  const stageArtWrap = stageEl(".stage-art-wrap");
  const stageArtImg = stageEl(".stage-art");
  const stageArtVideo = stageEl(".stage-art-video");
  const stageSeek = stageEl(".stage-seek");
  const stageWaveCanvas = stageEl(".stage-seek-wave");
  const stagePlayPath = stageEl(".stage-play-btn path");
  const stageLineEls = Array.from(stage.querySelectorAll(".stage-lyrics p"));
  const stageLineTimes = new Array(5).fill(null);

  const STAGE_PLAY_D = "M8 5v14l11-7z";
  const STAGE_PAUSE_D = "M6 5h4v14H6zM14 5h4v14h-4z";

  const stageText = (el, text) => {
    if (el && el.textContent !== text) el.textContent = text;
  };

  function stopStageVideo() {
    if (stageHls) {
      try { stageHls.destroy(); } catch (_) {}
      stageHls = null;
    }
    if (stageArtVideo) {
      stageArtVideo.classList.remove("ready");
      stageArtVideo.hidden = true;
      stageArtVideo.pause();
      stageArtVideo.removeAttribute("src");
      stageArtVideo.load();
    }
  }

  function syncStageVideo(item) {
    if (!item || !stageOpen || localStorage.getItem("velomusic.animCovers") === "0") {
      if (stageVideoKey) {
        stageVideoKey = "";
        stopStageVideo();
      }
      return;
    }
    const key = `${item.title}__${item.artist}`;
    if (key === stageVideoKey) {
      if (!stageArtVideo.hidden) {
        if (state.status === "Playing") stageArtVideo.play().catch(() => {});
        else if (state.status === "Paused" || state.status === "Stopped") stageArtVideo.pause();
      }
      return;
    }
    stageVideoKey = key;
    stopStageVideo();

    const applyArt = (art) => {
      if (!stageOpen || stageVideoKey !== key || !art) return;
      const playMp4 = (mp4Url) => {
        if (!mp4Url) return;
        stageArtVideo.oncanplay = () => {
          if (!stageOpen || stageVideoKey !== key) return;
          stageArtVideo.hidden = false;
          requestAnimationFrame(() => stageArtVideo.classList.add("ready"));
          if (state.status === "Playing") stageArtVideo.play().catch(() => {});
          else stageArtVideo.pause();
        };
        stageArtVideo.src = mp4Url;
        stageArtVideo.load();
      };
      if (art.hls_url && typeof Hls !== "undefined" && Hls.isSupported()) {
        const hls = new Hls({ enableWorker: true });
        stageHls = hls;
        let loaded = false;
        hls.loadSource(art.hls_url);
        hls.attachMedia(stageArtVideo);
        hls.on(Hls.Events.MANIFEST_PARSED, () => {
          if (!stageOpen || stageVideoKey !== key) return;
          loaded = true;
          stageArtVideo.hidden = false;
          requestAnimationFrame(() => stageArtVideo.classList.add("ready"));
          if (state.status === "Playing") stageArtVideo.play().catch(() => {});
          else stageArtVideo.pause();
        });
        hls.on(Hls.Events.ERROR, (_, data) => {
          if (data?.fatal && !loaded) {
            try { hls.destroy(); } catch (_) {}
            if (stageHls === hls) stageHls = null;
            playMp4(art.video_url);
          }
        });
      } else if (art.video_url) {
        playMp4(art.video_url);
      }
    };

    try {
      const artMap = JSON.parse(localStorage.getItem("velomusic.artworkCache.v3") || "{}");
      if (artMap && artMap[key]) {
        applyArt(artMap[key]);
        return;
      }
    } catch (_) {}

    invoke("get_animated_artwork", {
      title: item.title,
      artist: item.artist || "",
      album: item.album || null,
    })
      .then(applyArt)
      .catch(() => {});
  }

  function stagePosition() {
    const live = state.status === "Playing" && !state.buffering;
    const dur = Math.max(0, state.durationSecs);
    let pos = state.positionSecs + (live ? (performance.now() - lastPosTimeMs) / 1000 : 0);
    if (dur) pos = Math.min(pos, dur);
    return pos;
  }

  function renderStageWave(nowMs = performance.now()) {
    if (!stageOpen || !stageWaveCanvas || typeof window.__veloDrawSeekWave !== "function") return;
    const dur = Math.max(0, state.durationSecs);
    const pos = stageSeeking ? Number(stageSeek.value) : stagePosition();
    const pct = dur > 0 ? pos / dur : 0;
    const isPlaying = state.status === "Playing" && !state.buffering;
    window.__veloDrawSeekWave(stageWaveCanvas, pct, nowMs * 0.0032, isPlaying);
  }

  function syncStageWaveLoop() {
    const shouldAnimate = stageOpen && state.status === "Playing" && !state.buffering;
    if (!shouldAnimate) {
      if (stageWaveRaf !== null) {
        cancelAnimationFrame(stageWaveRaf);
        stageWaveRaf = null;
      }
      renderStageWave();
      return;
    }
    if (stageWaveRaf !== null) return;
    const tick = (now) => {
      if (!stageOpen || state.status !== "Playing" || state.buffering) {
        stageWaveRaf = null;
        renderStageWave(now);
        return;
      }
      if (now - lastStageWaveMs >= 33) {
        lastStageWaveMs = now;
        renderStageWave(now);
      }
      stageWaveRaf = requestAnimationFrame(tick);
    };
    stageWaveRaf = requestAnimationFrame(tick);
  }

  function renderStage() {
    const item = state.currentItem;
    stageText(stageEl(".stage-title"), item?.title || "Nothing playing");
    stageText(stageEl(".stage-artist"), item?.artist || "");
    stageText(stageEl(".stage-clock"), new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }));
    if (stagePlayPath) {
      stagePlayPath.setAttribute("d", state.status === "Playing" ? STAGE_PAUSE_D : STAGE_PLAY_D);
    }

    const src = item && !coverImg.classList.contains("hidden") ? coverImg.getAttribute("src") : "";
    if (src !== stageArt) {
      stageArt = src;
      stageArtWrap.hidden = !src;
      stageArtImg.hidden = stageEl(".stage-bg").hidden = !src;
      if (src) {
        stageArtImg.src = src;
        window.__veloRenderBlurredBg(stageEl(".stage-bg"), src, { blurPx: 48, brightness: 0.36 });
      }
    }
    syncStageVideo(item);

    const dur = Math.max(0, state.durationSecs);
    const pos = stageSeeking ? Number(stageSeek.value) : stagePosition();
    stageSeek.disabled = !dur;
    stageSeek.max = String(dur || 100);
    if (!stageSeeking) stageSeek.value = String(dur ? pos : 0);
    stageText(stageEl(".stage-elapsed"), formatSecs(pos));
    stageText(stageEl(".stage-total"), dur ? formatSecs(dur) : "0:00");
    syncStageWaveLoop();

    const mine = item && lyricsTrackKey === `${item.title}__${item.artist}`;
    const lines = (mine && currentLyrics?.synced) || [];
    let i = -1;
    while (i + 1 < lines.length && lines[i + 1].time_secs <= pos + lyricsOffsetSecs) i++;

    const lyricContainer = stageEl(".stage-lyrics");
    if (lines.length && i !== lastStageLyricIdx) {
      lastStageLyricIdx = i;
      lyricContainer?.classList.remove("stage-lyrics-shift");
      void lyricContainer?.offsetWidth;
      lyricContainer?.classList.add("stage-lyrics-shift");
    } else if (!lines.length) {
      lastStageLyricIdx = -999;
    }

    const offsets = [-2, -1, 0, 1, 2];
    offsets.forEach((off, slot) => {
      const p = stageLineEls[slot];
      if (!p) return;
      if (!lines.length) {
        stageLineTimes[slot] = null;
        p.classList.remove("clickable");
        stageText(p, slot === 2 ? (item ? "No synced lyrics for this song" : "") : "");
        return;
      }
      const idx = i + off;
      if (idx < 0) {
        stageLineTimes[slot] = null;
        p.classList.remove("clickable");
        stageText(p, off === 0 ? "♪ ♪ ♪" : "");
      } else if (idx < lines.length) {
        stageLineTimes[slot] = lines[idx].time_secs;
        p.classList.add("clickable");
        stageText(p, lines[idx].text || "♪");
      } else {
        stageLineTimes[slot] = null;
        p.classList.remove("clickable");
        stageText(p, "");
      }
    });
  }

  stageLineEls.forEach((p, slot) => {
    p.addEventListener("click", () => {
      const t = stageLineTimes[slot];
      if (typeof t === "number") {
        state.positionSecs = Math.max(0, t);
        lastPosTimeMs = performance.now();
        invoke("seek_to", { secs: Math.max(0, t) }).catch(() => {});
        renderStage();
      }
    });
  });

  function setStageLayout(layout) {
    stageLayout = layout;
    localStorage.setItem("velomusic.stageLayout", layout);
    stage.dataset.layout = layout;
    for (const b of stage.querySelectorAll("[data-layout]")) {
      b.setAttribute("aria-pressed", String(b.dataset.layout === layout));
    }
  }

  function wakeStage() {
    stage.classList.remove("idle");
    clearTimeout(stageIdle);
    stageIdle = setTimeout(() => stage.classList.add("idle"), 3000);
  }

  async function setStage(open) {
    if (open === stageOpen || (open && isMiniPlayer)) return;
    stageOpen = open;
    if (open) {
      await closeNowPlaying();
      if (state.currentItem && !currentLyrics) onTrackChangedForNowPlaying();
      stage.classList.add("open");
      renderStage();
      stageTimer = setInterval(renderStage, 200);
      wakeStage();
    } else {
      clearInterval(stageTimer);
      clearTimeout(stageIdle);
      if (stageWaveRaf !== null) {
        cancelAnimationFrame(stageWaveRaf);
        stageWaveRaf = null;
      }
      stageVideoKey = "";
      stopStageVideo();
      stage.classList.remove("open");
    }
    invoke("set_fullscreen", { fullscreen: open }).catch(() => {});
  }

  window.__veloToggleStageFullscreen = (open) =>
    setStage(typeof open === "boolean" ? open : !stageOpen);

  stageSeek.addEventListener("input", () => {
    stageSeeking = true;
    renderStage();
    renderStageWave();
  });
  stageSeek.addEventListener("change", () => {
    const secs = Number(stageSeek.value) || 0;
    stageSeeking = false;
    state.positionSecs = secs;
    lastPosTimeMs = performance.now();
    invoke("seek_to", { secs }).catch(() => {});
    renderStageWave();
  });

  stageArtWrap?.addEventListener("click", () => invoke("toggle_pause").catch(() => {}));

  stage.addEventListener("mousemove", wakeStage, { passive: true });
  stage.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    if (b.dataset.layout) setStageLayout(b.dataset.layout);
    else if (b.dataset.act === "exit") setStage(false);
    else document.getElementById(b.dataset.act)?.click();
  });

  window.addEventListener(
    "keydown",
    (e) => {
      if (e.ctrlKey || e.altKey || e.metaKey || e.target.closest?.("input, textarea")) return;
      const key = e.key.toLowerCase();
      if (!stageOpen && key !== "v" && key !== "f11") return;
      if (key === "v" || key === "f11") setStage(!stageOpen);
      else if (key === "escape") setStage(false);
      else if (key === "l") setStageLayout(STAGE_LAYOUTS[(STAGE_LAYOUTS.indexOf(stageLayout) + 1) % 3]);
      else if (!["f", "q", "y", "1", "2"].includes(key)) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    },
    true
  );

  setStageLayout(stageLayout);
