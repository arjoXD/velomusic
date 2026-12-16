  const tauri = window.__TAURI__;
  if (!tauri || !tauri.window || !tauri.core || !tauri.event) {
    throw new Error("Tauri API unavailable");
  }

  const appWindow = tauri.window.getCurrentWindow();
  const { invoke } = tauri.core;
  const { listen } = tauri.event;
  const appBootMs = performance.now();

  // Disable browser right-click context menu & DevTools shortcuts (Ctrl+Shift+I/J/C, F12)
  document.addEventListener("contextmenu", (e) => e.preventDefault());
  window.addEventListener(
    "keydown",
    (e) => {
      const k = (e.key || "").toUpperCase();
      if (
        k === "F12" ||
        ((e.ctrlKey || e.metaKey) && e.shiftKey && (k === "I" || k === "J" || k === "C"))
      ) {
        e.preventDefault();
        e.stopPropagation();
      }
    },
    true,
  );

  // --- Titlebar controls ---
  const btnNavBack = document.getElementById("btn-back");
  const btnNavForward = document.getElementById("btn-forward");
  const btnMin = document.getElementById("btn-minimize");
  const btnMax = document.getElementById("btn-maximize");
  const btnClose = document.getElementById("btn-close");
  const iconMax = document.getElementById("icon-max");
  const iconRestore = document.getElementById("icon-restore");

  async function syncMaximizedIcon() {
    try {
      const maximized = await appWindow.isMaximized();
      iconMax.classList.toggle("hidden", maximized);
      iconRestore.classList.toggle("hidden", !maximized);
    } catch (_) {}
  }

  const titlebarEl = document.querySelector(".titlebar");
  titlebarEl?.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    if (e.target.closest("button, input, a")) return;
    if (e.detail === 2) {
      appWindow.toggleMaximize().then(syncMaximizedIcon).catch(() => {});
    } else {
      appWindow.startDragging().catch(() => {});
    }
  });

  const btnMiniPlayer = document.getElementById("btn-mini-player");
  let isMiniPlayer = false;
  let savedWinLogicalSize = null;
  let savedWinMaximized = false;

  btnMiniPlayer?.addEventListener("click", async () => {
    isMiniPlayer = !isMiniPlayer;
    if (isMiniPlayer) {
      try {
        savedWinMaximized = await appWindow.isMaximized();
        if (!savedWinMaximized) {
          const phys = await appWindow.innerSize();
          const sf = await appWindow.scaleFactor();
          savedWinLogicalSize = { width: phys.width / sf, height: phys.height / sf };
        }
      } catch (_) {}
      document.body.classList.add("mini-player");
      invoke("set_mini_player", { enabled: true }).catch(() => {});
    } else {
      document.body.classList.remove("mini-player");
      await invoke("set_mini_player", {
        enabled: false,
        width: savedWinLogicalSize?.width || 1140,
        height: savedWinLogicalSize?.height || 740,
      }).catch(() => {});
      if (savedWinMaximized) {
        appWindow.maximize().catch(() => {});
      }
      syncMaximizedIcon();
    }
  });

  btnMin?.addEventListener("click", () => appWindow.minimize());
  btnMax?.addEventListener("click", async () => {
    await appWindow.toggleMaximize();
    syncMaximizedIcon();
  });
  btnClose?.addEventListener("click", () => {
    invoke("win_close").catch(() => appWindow.close());
  });
  let resizeSyncTimer = null;
  window.addEventListener("resize", () => {
    clearTimeout(resizeSyncTimer);
    resizeSyncTimer = setTimeout(syncMaximizedIcon, 120);
  });
  syncMaximizedIcon();

  // Ambient Color Extraction from cover art
  const ambientColorCache = new Map();
  window.__veloUpdateAmbientAccent = function updateAmbientAccent(src) {
    if (!src) {
      document.documentElement.style.removeProperty("--ambient-accent");
      return;
    }
    if (ambientColorCache.has(src)) {
      const cached = ambientColorCache.get(src);
      if (cached) document.documentElement.style.setProperty("--ambient-accent", cached);
      else document.documentElement.style.removeProperty("--ambient-accent");
      return;
    }
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => {
      try {
        const c = document.createElement("canvas");
        c.width = 20;
        c.height = 20;
        const ctx = c.getContext("2d", { willReadFrequently: true });
        if (!ctx) return;
        ctx.drawImage(img, 0, 0, 20, 20);
        const data = ctx.getImageData(0, 0, 20, 20).data;
        let bestScore = -1;
        let bestRgb = null;
        for (let i = 0; i < data.length; i += 4) {
          const r = data[i];
          const g = data[i + 1];
          const b = data[i + 2];
          const max = Math.max(r, g, b);
          const min = Math.min(r, g, b);
          if (max < 32 || min > 230) continue;
          const sat = max === 0 ? 0 : (max - min) / max;
          const lum = (max + min) / 510;
          const score = sat * 0.75 + (1 - Math.abs(lum - 0.52) * 2) * 0.25;
          if (score > bestScore) {
            bestScore = score;
            bestRgb = [r, g, b];
          }
        }
        if (bestRgb) {
          const lift = (v) => Math.min(245, Math.round(v * 1.12 + 12));
          const colorStr = `rgb(${lift(bestRgb[0])}, ${lift(bestRgb[1])}, ${lift(bestRgb[2])})`;
          ambientColorCache.set(src, colorStr);
          document.documentElement.style.setProperty("--ambient-accent", colorStr);
        } else {
          ambientColorCache.set(src, null);
        }
      } catch (_) {
        ambientColorCache.set(src, null);
      }
    };
    img.onerror = () => ambientColorCache.set(src, null);
    img.src = src;
  };

  // Pre-blurred, downscaled (320px) canvas helper to avoid live GPU blur
  window.__veloRenderBlurredBg = function renderBlurredBg(canvas, src, opts = {}, onReady) {
    if (!canvas || !src) return;
    const blurPx = Number(opts.blurPx ?? 36);
    const saturate = Number(opts.saturate ?? 1.4);
    const brightness = Number(opts.brightness ?? 0.55);
    const renderKey = `${src}|${blurPx}|${saturate}|${brightness}`;
    if (canvas.dataset.veloBlurKey === renderKey) {
      if (typeof onReady === "function") onReady();
      return;
    }
    canvas.dataset.veloBlurKey = renderKey;
    const img = new Image();
    img.decoding = "async";
    img.onload = () => {
      if (canvas.dataset.veloBlurKey !== renderKey) return;
      const nw = img.naturalWidth || 320;
      const nh = img.naturalHeight || 320;
      const w = 320;
      const h = Math.max(180, Math.min(320, Math.round((w * nh) / nw)));
      canvas.width = w;
      canvas.height = h;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      const scaledBlur = Math.max(4, Math.round(blurPx * 0.28));
      const pad = scaledBlur * 2;
      ctx.clearRect(0, 0, w, h);
      ctx.filter = `blur(${scaledBlur}px) saturate(${saturate}) brightness(${brightness})`;
      ctx.drawImage(img, -pad, -pad, w + pad * 2, h + pad * 2);
      ctx.filter = "none";
      if (typeof onReady === "function") onReady();
    };
    img.src = src;
  };

  // --- Player Bar elements ---
  const coverImg = document.getElementById("player-cover-img");
  const coverPlaceholder = document.getElementById("player-cover-placeholder");
  const titleEl = document.getElementById("player-title");
  const artistEl = document.getElementById("player-artist");

  const btnPlay = document.getElementById("btn-play");
  const iconPlay = document.getElementById("icon-play");
  const iconPause = document.getElementById("icon-pause");
  const btnPrev = document.getElementById("btn-prev");
  const btnNext = document.getElementById("btn-next");
  const btnShuffle = document.getElementById("btn-shuffle");
  const btnRepeat = document.getElementById("btn-repeat");
  const repeatOneBadge = document.getElementById("repeat-one-badge");

  const seekSlider = document.getElementById("seek-slider");
  const seekWaveCanvas = document.getElementById("seek-wave-canvas");
  const npSeekWaveCanvas = document.getElementById("np-seek-wave-canvas");
  const timeElapsed = document.getElementById("time-elapsed");
  const timeTotal = document.getElementById("time-total");

  const btnMute = document.getElementById("btn-mute");
  const iconVol = document.getElementById("icon-vol");
  const iconMuted = document.getElementById("icon-muted");
  const volumeSlider = document.getElementById("volume-slider");

  const state = {
    status: "Stopped",
    buffering: false,
    currentItem: null,
    queueIndex: null,
    queueLen: 0,
    positionSecs: 0,
    durationSecs: 0,
    volume: 100,
    muted: false,
    repeat: "Off",
    shuffle: false,
    isSeeking: false,
  };

  // Glowing multi-strand sine-wave seek bar indicator
  let seekWaveRaf = null;
  let lastWaveDrawMs = 0;

  function drawSeekWaveOn(canvas, pct, phase, isPlaying) {
    if (!canvas) return;
    const rect = canvas.getBoundingClientRect();
    const w = Math.round(rect.width);
    const h = Math.round(rect.height);
    if (w < 10 || h < 8) return;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.clearRect(0, 0, w, h);

    const midY = h / 2 + 2;
    const clamped = Math.max(0, Math.min(1, pct));
    const fillX = Math.max(0, Math.min(w - 5, clamped * (w - 10) + 5));
    const accent =
      getComputedStyle(document.documentElement).getPropertyValue("--ambient-accent").trim() ||
      getComputedStyle(document.documentElement).getPropertyValue("--accent").trim() ||
      "#1db954";

    // Unfilled track line
    ctx.strokeStyle = "rgba(255, 255, 255, 0.22)";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(fillX, midY);
    ctx.lineTo(w - 2, midY);
    ctx.stroke();

    if (fillX > 6) {
      if (isPlaying) {
        const strands = [
          { amp: 4.5, freq: 0.042, speed: 1.0, alpha: 0.42, color: accent, lw: 1.3 },
          { amp: 3.6, freq: 0.056, speed: -1.35, alpha: 0.55, color: "#dce6ff", lw: 1.15 },
          { amp: 2.8, freq: 0.032, speed: 0.75, alpha: 0.35, color: "#ffffff", lw: 1.0 },
        ];
        for (const st of strands) {
          ctx.save();
          ctx.globalAlpha = st.alpha;
          ctx.strokeStyle = st.color;
          ctx.lineWidth = st.lw;
          ctx.beginPath();
          const steps = Math.max(12, Math.floor((fillX - 4) / 3));
          for (let i = 0; i <= steps; i++) {
            const u = i / steps;
            const x = 4 + u * (fillX - 4);
            const env = Math.sin(u * Math.PI);
            const wave = Math.sin(x * st.freq + phase * st.speed);
            const y = midY - Math.abs(wave) * st.amp * env - wave * 1.4 * env;
            if (i === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          ctx.stroke();
          ctx.restore();
        }
      }

      // Base filled glowing bar
      ctx.save();
      ctx.shadowColor = "rgba(215, 228, 255, 0.65)";
      ctx.shadowBlur = 6;
      ctx.strokeStyle = "#e6eeff";
      ctx.lineWidth = 2.6;
      ctx.lineCap = "round";
      ctx.beginPath();
      ctx.moveTo(4, midY);
      ctx.lineTo(fillX, midY);
      ctx.stroke();
      ctx.restore();
    }

    // Glowing thumb dot
    ctx.save();
    ctx.shadowColor = "rgba(220, 232, 255, 0.85)";
    ctx.shadowBlur = 8;
    ctx.fillStyle = "#eef4ff";
    ctx.beginPath();
    ctx.arc(fillX, midY, 4.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  }

  function renderSeekWaves(nowMs = performance.now()) {
    const dur = Math.max(0, state.durationSecs);
    const isPlaying = state.status === "Playing" && !state.buffering;
    const pos = state.isSeeking
      ? Number(seekSlider?.value || 0)
      : Math.min(dur || 0, Math.max(0, state.positionSecs));
    const pct = dur > 0 ? pos / dur : 0;
    const phase = nowMs * 0.0032;
    drawSeekWaveOn(seekWaveCanvas, pct, phase, isPlaying);
    if (typeof npOpen !== "undefined" && npOpen && npSeekWaveCanvas) {
      const npPos = typeof npIsSeeking !== "undefined" && npIsSeeking
        ? Number(document.getElementById("np-seek-slider")?.value || 0)
        : pos;
      drawSeekWaveOn(npSeekWaveCanvas, dur > 0 ? npPos / dur : 0, phase, isPlaying);
    }
  }

  function syncSeekWaveLoop() {
    const shouldAnimate = state.status === "Playing" && !state.buffering;
    if (!shouldAnimate) {
      if (seekWaveRaf !== null) {
        cancelAnimationFrame(seekWaveRaf);
        seekWaveRaf = null;
      }
      renderSeekWaves();
      return;
    }
    if (seekWaveRaf !== null) return;
    const tick = (now) => {
      if (state.status !== "Playing" || state.buffering) {
        seekWaveRaf = null;
        renderSeekWaves(now);
        return;
      }
      if (now - lastWaveDrawMs >= 33) {
        lastWaveDrawMs = now;
        renderSeekWaves(now);
      }
      seekWaveRaf = requestAnimationFrame(tick);
    };
    seekWaveRaf = requestAnimationFrame(tick);
  }

  function formatSecs(secs) {
    const total = Math.max(0, Math.floor(secs || 0));
    const m = Math.floor(total / 60);
    const s = total % 60;
    return `${m}:${String(s).padStart(2, "0")}`;
  }

  function updateSliderFill(el, pct) {
    el.style.setProperty("--fill", `${Math.max(0, Math.min(100, pct))}%`);
  }

  function renderSeekOnly() {
    const item = state.currentItem;
    if (!state.isSeeking) {
      const dur = Math.max(0, state.durationSecs);
      const pos = Math.min(dur || 0, Math.max(0, state.positionSecs));
      seekSlider.max = String(dur > 0 ? dur : 100);
      seekSlider.value = String(dur > 0 ? pos : 0);
      updateSliderFill(seekSlider, dur > 0 ? (pos / dur) * 100 : 0);
      timeElapsed.textContent = formatSecs(pos);
      const showRem = localStorage.getItem("velomusic.timeRemaining") === "1";
      timeTotal.textContent = showRem && dur > 0 ? `-${formatSecs(Math.max(0, dur - pos))}` : formatSecs(dur);
      renderSeekWaves();
      if (item && dur > 1) {
        const metaKey = `${item.title}__${item.artist}`;
        if (window.__lastEnrichedMetaKey !== metaKey) {
          window.__lastEnrichedMetaKey = metaKey;
          invoke("enrich_saved_track_meta", {
            title: item.title || "",
            artist: item.artist || "",
            album: item.album || null,
            durationMs: Math.round(dur * 1000),
          }).catch(() => {});
        }
      }
    }
    if (typeof npOpen !== "undefined" && npOpen && typeof npSeekSlider !== "undefined" && !npIsSeeking) {
      const dur = Math.max(0, state.durationSecs);
      const pos = Math.min(dur || 0, Math.max(0, state.positionSecs));
      if (npSeekSlider) {
        npSeekSlider.max = String(dur > 0 ? dur : 100);
        npSeekSlider.value = String(dur > 0 ? pos : 0);
        updateSliderFill(npSeekSlider, dur > 0 ? (pos / dur) * 100 : 0);
      }
      if (npTimeElapsed) npTimeElapsed.textContent = formatSecs(pos);
      const showRem = localStorage.getItem("velomusic.timeRemaining") === "1";
      if (npTimeTotal) {
        npTimeTotal.textContent = showRem && dur > 0 ? `-${formatSecs(Math.max(0, dur - pos))}` : formatSecs(dur);
      }
    }
  }

  function renderPlayer() {
    const item = state.currentItem;
    if (item) {
      titleEl.textContent = item.title || "Unknown Title";
      if (state.buffering) {
        artistEl.textContent = "Buffering...";
      } else if (state.status === "Loading") {
        artistEl.textContent = "Loading...";
      } else {
        artistEl.textContent = item.artist || "Unknown Artist";
      }

      const artKey = `${item.title}__${item.artist}`;
      const bestCover =
        typeof currentArtworkStatic !== "undefined" &&
        currentArtworkStatic &&
        typeof artworkTrackKey !== "undefined" &&
        artworkTrackKey === artKey
          ? currentArtworkStatic
          : item.thumbnail_url;
      if (bestCover) {
        if (coverImg.src !== bestCover) {
          coverImg.style.transform = bestCover.includes("i.ytimg.com") ? "scale(1.36)" : "";
          coverImg.src = bestCover;
          window.__veloUpdateAmbientAccent?.(bestCover);
        }
        coverImg.classList.remove("hidden");
        coverPlaceholder.classList.add("hidden");
      } else {
        coverImg.classList.add("hidden");
        coverPlaceholder.classList.remove("hidden");
      }
    } else {
      titleEl.textContent = "Not Playing";
      artistEl.textContent = "No track selected";
      coverImg.classList.add("hidden");
      coverPlaceholder.classList.remove("hidden");
    }

    const playing = state.status === "Playing" || state.status === "Loading";
    iconPlay.classList.toggle("hidden", playing);
    iconPause.classList.toggle("hidden", !playing);

    btnShuffle.classList.toggle("active", state.shuffle);
    btnRepeat.classList.toggle("active", state.repeat !== "Off");
    repeatOneBadge.classList.toggle("hidden", state.repeat !== "One");

    const hasTrack = Boolean(state.currentItem);
    const hasPrev =
      hasTrack &&
      (state.repeat === "All" ||
        state.positionSecs >= 3 ||
        (state.queueIndex !== null && state.queueIndex > 0));
    const hasNext =
      hasTrack &&
      (state.repeat === "All" ||
        (state.queueIndex !== null && state.queueIndex + 1 < state.queueLen));
    btnPrev.disabled = !hasPrev;
    btnNext.disabled = !hasNext;

    if (!state.isSeeking) {
      const dur = Math.max(0, state.durationSecs);
      const pos = Math.min(dur || 0, Math.max(0, state.positionSecs));
      seekSlider.max = String(dur > 0 ? dur : 100);
      seekSlider.value = String(dur > 0 ? pos : 0);
      updateSliderFill(seekSlider, dur > 0 ? (pos / dur) * 100 : 0);
      timeElapsed.textContent = formatSecs(pos);
      const showRem = localStorage.getItem("velomusic.timeRemaining") === "1";
      timeTotal.textContent = showRem && dur > 0 ? `-${formatSecs(Math.max(0, dur - pos))}` : formatSecs(dur);
      renderSeekWaves();
      if (item && dur > 1) {
        const metaKey = `${item.title}__${item.artist}`;
        if (window.__lastEnrichedMetaKey !== metaKey) {
          window.__lastEnrichedMetaKey = metaKey;
          invoke("enrich_saved_track_meta", {
            title: item.title || "",
            artist: item.artist || "",
            album: item.album || null,
            durationMs: Math.round(dur * 1000),
          }).catch(() => {});
        }
      }
    }

    if (localStorage.getItem("velomusic.windowTitle") !== "0") {
      const nextTitle = item
        ? `${item.title || "Unknown"} — ${item.artist || "VeloMusic"} • VeloMusic`
        : "VeloMusic";
      if (window.__lastWinTitle !== nextTitle) {
        window.__lastWinTitle = nextTitle;
        appWindow.setTitle(nextTitle).catch(() => {});
      }
    }

    const muted = state.muted || state.volume <= 0.1;
    iconVol.classList.toggle("hidden", muted);
    iconMuted.classList.toggle("hidden", !muted);
    const volVal = state.muted ? 0 : Math.min(100, Math.max(0, state.volume));
    volumeSlider.value = String(volVal);
    updateSliderFill(volumeSlider, volVal);
    if (typeof syncNowPlayingControls === "function") {
      syncNowPlayingControls();
    }
    if (typeof syncLikeButton === "function") {
      syncLikeButton();
    }
    syncSeekWaveLoop();
  }

  function nextRepeatMode(mode) {
    if (mode === "Off") return "All";
    if (mode === "All") return "One";
    return "Off";
  }

  // --- Controls ---
  btnPlay?.addEventListener("click", () => invoke("toggle_pause"));
  btnPrev?.addEventListener("click", () => invoke("prev_track"));
  btnNext?.addEventListener("click", () => invoke("next_track"));
  btnShuffle?.addEventListener("click", () => invoke("set_shuffle", { enabled: !state.shuffle }));
  btnRepeat?.addEventListener("click", () =>
    invoke("set_repeat", { mode: nextRepeatMode(state.repeat) })
  );
  btnMute?.addEventListener("click", () => invoke("toggle_mute"));

  seekSlider?.addEventListener("input", () => {
    state.isSeeking = true;
    const dur = Number(seekSlider.max) || 1;
    const val = Number(seekSlider.value) || 0;
    timeElapsed.textContent = formatSecs(val);
    updateSliderFill(seekSlider, (val / dur) * 100);
    renderSeekWaves();
  });

  seekSlider?.addEventListener("change", async () => {
    const val = Number(seekSlider.value) || 0;
    state.isSeeking = false;
    state.positionSecs = val;
    await invoke("seek_to", { secs: val });
  });

  volumeSlider?.addEventListener("input", () => {
    const vol = Number(volumeSlider.value) || 0;
    state.volume = vol;
    state.muted = false;
    updateSliderFill(volumeSlider, vol);
    invoke("set_volume", { volume: vol });
  });

  const playerRight = document.querySelector(".player-right");
  playerRight?.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      const step = e.deltaY < 0 ? 5 : -5;
      const base = state.muted ? 0 : state.volume;
      const nextVol = Math.max(0, Math.min(100, Math.round(base + step)));
      state.volume = nextVol;
      state.muted = nextVol === 0;
      volumeSlider.value = String(nextVol);
      updateSliderFill(volumeSlider, nextVol);
      iconVol.classList.toggle("hidden", state.muted);
      iconMuted.classList.toggle("hidden", !state.muted);
      invoke("set_volume", { volume: nextVol });
    },
    { passive: false }
  );

  // --- Backend event stream ---
  listen("velomusic://event", (event) => {
    const payload = event.payload;
    if (!payload || !payload.type) return;

    switch (payload.type) {
      case "StatusChanged":
        state.status = payload.data;
        break;
      case "TrackChanged":
        state.currentItem = payload.data;
        state.positionSecs = 0;
        state.durationSecs = 0;
        lastPosTimeMs = performance.now();
        invoke("get_snapshot").then((snap) => {
          if (!snap) return;
          state.queueIndex = snap.queue_index;
          state.queueLen = snap.queue_len;
          renderPlayer();
        });
        if (typeof onTrackChangedForNowPlaying === "function") {
          onTrackChangedForNowPlaying();
        }
        if (
          payload.data &&
          performance.now() - appBootMs > 2500 &&
          typeof openNowPlaying === "function" &&
          typeof npOpen !== "undefined" &&
          !npOpen
        ) {
          openNowPlaying("lyrics");
        }
        if (typeof applyAppearancePrefs === "function") {
          applyAppearancePrefs();
        }
        break;
      case "QueueChanged":
        if (payload.data) {
          state.queueIndex = payload.data.current_index;
          state.queueLen = Array.isArray(payload.data.items) ? payload.data.items.length : 0;
          if (typeof renderNowPlayingQueue === "function") {
            renderNowPlayingQueue(payload.data);
          }
        }
        break;
      case "PositionChanged":
        state.positionSecs = payload.data.position_secs;
        state.durationSecs = payload.data.duration_secs;
        lastPosTimeMs = performance.now();
        if (
          typeof maybeRefetchLyricsWithDuration === "function" &&
          state.durationSecs > 1
        ) {
          maybeRefetchLyricsWithDuration();
        }
        renderSeekOnly();
        return;
      case "VolumeChanged":
        state.volume = payload.data.volume;
        state.muted = payload.data.muted;
        break;
      case "RepeatChanged":
        state.repeat = payload.data;
        break;
      case "ShuffleChanged":
        state.shuffle = payload.data;
        break;
      case "BufferingChanged":
        state.buffering = payload.data;
        break;
      default:
        return;
    }
    renderPlayer();
  });

  invoke("get_snapshot").then((snap) => {
    if (!snap) return;
    state.status = snap.status;
    state.currentItem = snap.current_item;
    state.queueIndex = snap.queue_index;
    state.queueLen = snap.queue_len;
    state.positionSecs = snap.position_secs;
    state.durationSecs = snap.duration_secs;
    state.volume = snap.volume;
    state.muted = snap.muted;
    state.repeat = snap.repeat;
    state.shuffle = snap.shuffle;
    state.buffering = snap.buffering;
    renderPlayer();
    if (!snap.current_item && localStorage.getItem("velomusic.resumeLast") !== "0") {
      const autoPlay = localStorage.getItem("velomusic.resumeAutoPlay") === "1";
      invoke("resume_last_session", { autoPlay }).catch(() => {});
    }
    const DEFAULT_DISCORD_APP_ID = "1515050360706830519";
    const discEnabled = localStorage.getItem("velomusic.discordEnabled") !== "0";
    const discAppId = localStorage.getItem("velomusic.discordAppId") || DEFAULT_DISCORD_APP_ID;
    if (discEnabled && discAppId) {
      invoke("set_discord_rpc", { enabled: true, appId: discAppId }).catch(() => {});
    }
  });

