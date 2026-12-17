  // --- Mini Player ---
  // Its own view: mirrors the shared player state and reuses the main bar's
  // buttons, so playback logic lives in one place.
  const btnMiniPlayer = document.getElementById("btn-mini-player");
  let isMiniPlayer = false;
  let savedWinLogicalSize = null;
  let savedWinOuterPos = null;
  let savedWinMaximized = false;
  let miniTimer = null;
  let miniWaveRaf = null;
  let lastMiniWaveMs = 0;
  let miniSeeking = false;
  let miniArtSrc = null;
  let miniVideoTrackKey = "";
  let miniHls = null;

  const miniIcon = (d, size = 18) =>
    `<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="${d}"/></svg>`;
  const miniLine = (d) =>
    `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${d}"/></svg>`;
  const MINI_PLAY = "M8 5v14l11-7z";
  const MINI_PAUSE = "M6 5h4v14H6zM14 5h4v14h-4z";

  const mini = document.createElement("section");
  mini.id = "mini";
  mini.setAttribute("aria-label", "Mini player");
  mini.innerHTML = `
    <canvas class="mini-bg" aria-hidden="true"></canvas>
    <div class="mini-art">
      <img alt="" hidden />
      <video class="mini-art-video" autoplay loop muted playsinline hidden></video>
      ${miniLine("M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zm12-2a3 3 0 1 1-6 0 3 3 0 0 1 6 0z")}
    </div>
    <div class="mini-main">
      <div class="mini-head">
        <div class="mini-meta">
          <div class="mini-title"></div>
          <div class="mini-artist"></div>
        </div>
        <button type="button" data-act="expand" title="Back to full player (Esc)" aria-label="Back to full player">${miniLine("M14 4h6v6M20 4l-7 7M10 20H4v-6M4 20l7-7")}</button>
        <button type="button" data-act="close" title="Close" aria-label="Close">${miniLine("M6 6l12 12M18 6L6 18")}</button>
      </div>
      <div class="mini-lyric" aria-live="off"></div>
      <div class="mini-controls">
        <button type="button" data-act="like" aria-label="Like song">${miniLine("M12 20s-8-4.8-8-10.5A4.5 4.5 0 0 1 12 7a4.5 4.5 0 0 1 8 2.500C20 15.2 12 20 12 20z")}</button>
        <button type="button" data-act="prev" title="Previous" aria-label="Previous">${miniIcon("M6 6h2v12H6zm3.500 6l8.500 6V6z")}</button>
        <button type="button" data-act="play" title="Play / Pause" aria-label="Play or pause">${miniIcon(MINI_PLAY)}</button>
        <button type="button" data-act="next" title="Next" aria-label="Next">${miniIcon("M6 18l8.500-6L6 6zM16 6v12h2V6z")}</button>
        <span class="mini-time"></span>
      </div>
      <div class="seek-wave-wrap mini-seek-wrap">
        <canvas class="seek-wave-canvas mini-seek-wave" aria-hidden="true"></canvas>
        <input class="mini-seek" type="range" min="0" max="100" step="0.1" value="0" aria-label="Seek" />
      </div>
    </div>`;
  document.body.appendChild(mini);

  const miniEl = (sel) => mini.querySelector(sel);
  const miniImg = miniEl(".mini-art img");
  const miniVideo = miniEl(".mini-art-video");
  const miniSeek = miniEl(".mini-seek");
  const miniWaveCanvas = miniEl(".mini-seek-wave");
  const miniPlay = miniEl('[data-act="play"]');
  const miniLike = miniEl('[data-act="like"]');
  const miniLyricEl = miniEl(".mini-lyric");

  function miniSetText(sel, text) {
    const el = miniEl(sel);
    if (el.textContent !== text) el.textContent = text;
  }

  function stopMiniCoverVideo() {
    if (miniHls) {
      try { miniHls.destroy(); } catch (_) {}
      miniHls = null;
    }
    if (miniVideo) {
      miniVideo.classList.remove("ready");
      miniVideo.hidden = true;
      miniVideo.pause();
      miniVideo.removeAttribute("src");
      miniVideo.load();
    }
  }

  function syncMiniCoverVideo(item) {
    if (!item || !isMiniPlayer || localStorage.getItem("velomusic.animCovers") === "0") {
      if (miniVideoTrackKey) {
        miniVideoTrackKey = "";
        stopMiniCoverVideo();
      }
      return;
    }
    const key = `${item.title}__${item.artist}`;
    if (key === miniVideoTrackKey) {
      if (!miniVideo.hidden) {
        if (state.status === "Playing") miniVideo.play().catch(() => {});
        else if (state.status === "Paused" || state.status === "Stopped") miniVideo.pause();
      }
      return;
    }
    miniVideoTrackKey = key;
    stopMiniCoverVideo();

    const applyArt = (art) => {
      if (!isMiniPlayer || miniVideoTrackKey !== key || !art) return;
      const playMp4 = (mp4Url) => {
        if (!mp4Url) return;
        miniVideo.oncanplay = () => {
          if (!isMiniPlayer || miniVideoTrackKey !== key) return;
          miniVideo.hidden = false;
          requestAnimationFrame(() => miniVideo.classList.add("ready"));
          if (state.status === "Playing") miniVideo.play().catch(() => {});
          else miniVideo.pause();
        };
        miniVideo.src = mp4Url;
        miniVideo.load();
      };
      if (art.hls_url && typeof Hls !== "undefined" && Hls.isSupported()) {
        const hls = new Hls({ enableWorker: true });
        miniHls = hls;
        let loaded = false;
        hls.loadSource(art.hls_url);
        hls.attachMedia(miniVideo);
        hls.on(Hls.Events.MANIFEST_PARSED, () => {
          if (!isMiniPlayer || miniVideoTrackKey !== key) return;
          loaded = true;
          miniVideo.hidden = false;
          requestAnimationFrame(() => miniVideo.classList.add("ready"));
          if (state.status === "Playing") miniVideo.play().catch(() => {});
          else miniVideo.pause();
        });
        hls.on(Hls.Events.ERROR, (_, data) => {
          if (data?.fatal && !loaded) {
            try { hls.destroy(); } catch (_) {}
            if (miniHls === hls) miniHls = null;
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

  function miniPosition() {
    const live = state.status === "Playing" && !state.buffering;
    const pos = state.positionSecs + (live ? (performance.now() - lastPosTimeMs) / 1000 : 0);
    return Math.min(pos, state.durationSecs || pos);
  }

  function renderMiniWave(nowMs = performance.now()) {
    if (!isMiniPlayer || !miniWaveCanvas || typeof window.__veloDrawSeekWave !== "function") return;
    const dur = Math.max(0, state.durationSecs);
    const pos = miniSeeking ? Number(miniSeek.value) : miniPosition();
    const pct = dur > 0 ? pos / dur : 0;
    const isPlaying = state.status === "Playing" && !state.buffering;
    window.__veloDrawSeekWave(miniWaveCanvas, pct, nowMs * 0.0032, isPlaying);
  }

  function syncMiniWaveLoop() {
    const shouldAnimate = isMiniPlayer && state.status === "Playing" && !state.buffering;
    if (!shouldAnimate) {
      if (miniWaveRaf !== null) {
        cancelAnimationFrame(miniWaveRaf);
        miniWaveRaf = null;
      }
      renderMiniWave();
      return;
    }
    if (miniWaveRaf !== null) return;
    const tick = (now) => {
      if (!isMiniPlayer || state.status !== "Playing" || state.buffering) {
        miniWaveRaf = null;
        renderMiniWave(now);
        return;
      }
      if (now - lastMiniWaveMs >= 33) {
        lastMiniWaveMs = now;
        renderMiniWave(now);
      }
      miniWaveRaf = requestAnimationFrame(tick);
    };
    miniWaveRaf = requestAnimationFrame(tick);
  }

  function renderMini() {
    const item = state.currentItem;
    miniSetText(".mini-title", item?.title || "Nothing playing");
    miniSetText(".mini-artist", item ? item.artist || "Unknown artist" : "Pick a song in the full player");
    miniEl(".mini-title").title = item?.title || "";

    const src = item && !coverImg.classList.contains("hidden") ? coverImg.getAttribute("src") : "";
    if (src !== miniArtSrc) {
      miniArtSrc = src;
      miniImg.hidden = !src;
      miniEl(".mini-bg").hidden = !src;
      if (src) {
        miniImg.src = src;
        window.__veloRenderBlurredBg(miniEl(".mini-bg"), src, { blurPx: 40, brightness: 0.4 });
      }
    }
    syncMiniCoverVideo(item);

    const playing = state.status === "Playing";
    miniPlay.querySelector("path").setAttribute("d", playing ? MINI_PAUSE : MINI_PLAY);
    miniPlay.classList.toggle("buffering", Boolean(state.buffering));
    const liked = Boolean(document.getElementById("btn-like-track")?.classList.contains("liked"));
    miniLike.classList.toggle("liked", liked);
    miniLike.setAttribute("aria-pressed", String(liked));
    miniLike.title = liked ? "Remove from Liked Songs" : "Like song";

    const dur = Math.max(0, state.durationSecs);
    const pos = miniSeeking ? Number(miniSeek.value) : miniPosition();
    miniSeek.disabled = !dur;
    miniSeek.max = String(dur || 100);
    if (!miniSeeking) miniSeek.value = String(dur ? pos : 0);
    miniSetText(".mini-time", dur ? `${formatSecs(pos)} / ${formatSecs(dur)}` : "");
    syncMiniWaveLoop();

    // Current synced lyric line with smooth change animation
    let line = "";
    if (item && lyricsTrackKey === `${item.title}__${item.artist}`) {
      const t = pos + lyricsOffsetSecs;
      for (const l of currentLyrics?.synced || []) {
        if (l.time_secs > t) break;
        line = l.text;
      }
    }
    if (miniLyricEl.textContent !== line) {
      miniLyricEl.textContent = line;
      miniLyricEl.classList.remove("mini-lyric-anim");
      if (line) {
        void miniLyricEl.offsetWidth;
        miniLyricEl.classList.add("mini-lyric-anim");
      }
    }
  }

  mini.addEventListener("click", (e) => {
    const act = e.target.closest("button")?.dataset.act;
    const target = {
      expand: "btn-mini-player",
      close: "btn-close",
      like: "btn-like-track",
      prev: "btn-prev",
      play: "btn-play",
      next: "btn-next",
    }[act];
    if (target) document.getElementById(target)?.click();
  });

  mini.addEventListener("mousedown", (e) => {
    if (e.button === 0 && !e.target.closest("button, input")) {
      appWindow.startDragging().catch(() => {});
    }
  });

  // Scroll anywhere to change volume
  mini.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      const base = state.muted ? 0 : state.volume;
      const vol = Math.max(0, Math.min(100, Math.round(base + (e.deltaY < 0 ? 5 : -5))));
      state.volume = vol;
      state.muted = vol === 0;
      invoke("set_volume", { volume: vol }).catch(() => {});
      miniSetText(".mini-time", `Volume ${vol}%`);
    },
    { passive: false }
  );

  miniSeek.addEventListener("input", () => {
    miniSeeking = true;
    renderMini();
    renderMiniWave();
  });
  miniSeek.addEventListener("change", () => {
    const secs = Number(miniSeek.value) || 0;
    miniSeeking = false;
    state.positionSecs = secs;
    lastPosTimeMs = performance.now();
    invoke("seek_to", { secs }).catch(() => {});
    renderMiniWave();
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && isMiniPlayer) btnMiniPlayer.click();
  });

  btnMiniPlayer?.addEventListener("click", async () => {
    isMiniPlayer = !isMiniPlayer;
    if (isMiniPlayer) {
      try {
        savedWinMaximized = await appWindow.isMaximized();
        if (!savedWinMaximized) {
          const phys = await appWindow.innerSize();
          const sf = await appWindow.scaleFactor();
          savedWinLogicalSize = { width: phys.width / sf, height: phys.height / sf };
          const pos = await appWindow.outerPosition();
          savedWinOuterPos = { x: pos.x, y: pos.y };
        }
      } catch (_) {}
      await closeNowPlaying(); // stops its video and lyric animation loops
      document.body.classList.add("mini-player");
      if (state.currentItem && !currentLyrics) onTrackChangedForNowPlaying();
      renderMini();
      miniTimer = setInterval(renderMini, 250);
      invoke("set_mini_player", { enabled: true }).catch(() => {});
    } else {
      clearInterval(miniTimer);
      if (miniWaveRaf !== null) {
        cancelAnimationFrame(miniWaveRaf);
        miniWaveRaf = null;
      }
      miniVideoTrackKey = "";
      stopMiniCoverVideo();
      document.body.classList.remove("mini-player");
      await invoke("set_mini_player", {
        enabled: false,
        width: savedWinLogicalSize?.width || 1140,
        height: savedWinLogicalSize?.height || 740,
        posX: savedWinOuterPos?.x ?? null,
        posY: savedWinOuterPos?.y ?? null,
      }).catch(() => {});
      if (savedWinMaximized) {
        appWindow.maximize().catch(() => {});
      }
      if (typeof syncMaximizedIcon === "function") {
        syncMaximizedIcon();
      }
    }
  });
