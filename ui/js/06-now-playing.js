  // --- Now Playing View + Word-by-Word Synced Lyrics + Fullscreen ---
  let lastPosTimeMs = performance.now();
  const npView = document.getElementById("now-playing-view");
  const npAmbientBg = document.getElementById("np-ambient-bg");
  const npCoverImg = document.getElementById("np-cover-img");
  const npVinylStage = document.getElementById("np-vinyl-stage");
  const npVinylLabel = document.getElementById("np-vinyl-label");
  const npCoverVideo = document.getElementById("np-cover-video");
  const npCoverPlaceholder = document.getElementById("np-cover-placeholder");
  const npTitleEl = document.getElementById("np-title");
  const npArtistEl = document.getElementById("np-artist");

  const btnOpenNpFromBar = document.getElementById("player-left-open-np");
  const btnQueueTop = document.getElementById("btn-queue");
  const btnNpClose = document.getElementById("btn-np-close");
  const btnNpFullscreen = document.getElementById("btn-np-fullscreen");
  const iconEnterFs = document.getElementById("icon-np-enter-fs");
  const iconExitFs = document.getElementById("icon-np-exit-fs");

  const npTabQueue = document.getElementById("np-tab-queue");
  const npTabLyrics = document.getElementById("np-tab-lyrics");
  const npLyricsPanel = document.getElementById("np-lyrics-panel");
  const npQueuePanel = document.getElementById("np-queue-panel");
  const npLyricsList = document.getElementById("np-lyrics-list");
  const npQueueList = document.getElementById("np-queue-list");

  const npSyncPill = document.getElementById("np-sync-pill");
  const npProviderBadge = document.getElementById("np-provider-badge");
  const npQueueSource = document.getElementById("np-queue-source");
  const npAutoplayCheck = document.getElementById("np-autoplay-check");
  const btnSyncMinus = document.getElementById("btn-sync-minus");
  const btnSyncPlus = document.getElementById("btn-sync-plus");
  const npSyncValue = document.getElementById("np-sync-value");

  const npSeekSlider = document.getElementById("np-seek-slider");
  const npTimeElapsed = document.getElementById("np-time-elapsed");
  const npTimeTotal = document.getElementById("np-time-total");
  const npBtnShuffle = document.getElementById("np-btn-shuffle");
  const npBtnPrev = document.getElementById("np-btn-prev");
  const npBtnPlay = document.getElementById("np-btn-play");
  const npIconPlay = document.getElementById("np-icon-play");
  const npIconPause = document.getElementById("np-icon-pause");
  const npBtnNext = document.getElementById("np-btn-next");
  const npBtnRepeat = document.getElementById("np-btn-repeat");

  let npOpen = false;
  let npFullscreen = false;
  let npActiveTab = "lyrics";
  let lyricsOffsetSecs = 0;
  let currentLyrics = null;
  let lyricsTrackKey = "";
  let artworkTrackKey = "";
  let currentArtworkStatic = null;
  let lyricsFetchedWithDur = false;
  let lyricsLineNodes = [];
  let activeLyricLineIdx = -1;
  let npIsSeeking = false;
  let lyricsRafId = null;

  function setNpTab(tab) {
    npActiveTab = tab;
    const isLyrics = tab === "lyrics";
    npTabLyrics?.classList.toggle("active", isLyrics);
    npTabQueue?.classList.toggle("active", !isLyrics);
    npLyricsPanel?.classList.toggle("hidden", !isLyrics);
    npQueuePanel?.classList.toggle("hidden", isLyrics);
    npSyncPill?.classList.toggle("hidden", !isLyrics);
    npProviderBadge?.classList.toggle("hidden", !isLyrics || !currentLyrics?.provider);
    if (!isLyrics) {
      invoke("get_queue").then(renderNowPlayingQueue).catch(() => {});
    }
  }

  let tiltRaf = 0;
  let tiltX = 0;
  let tiltY = 0;
  npVinylStage?.addEventListener("mousemove", (e) => {
    const r = npVinylStage.getBoundingClientRect();
    if (!r.width || !r.height) return;
    tiltX = (e.clientX - r.left) / r.width - 0.5;
    tiltY = (e.clientY - r.top) / r.height - 0.5;
    if (tiltRaf) return;
    tiltRaf = requestAnimationFrame(() => {
      tiltRaf = 0;
      npVinylStage.classList.add("tilting");
      npVinylStage.style.setProperty("--np-rx", `${(-tiltY * 12).toFixed(2)}deg`);
      npVinylStage.style.setProperty("--np-ry", `${(tiltX * 14).toFixed(2)}deg`);
      npVinylStage.style.setProperty("--np-mx", `${((tiltX + 0.5) * 100).toFixed(1)}%`);
      npVinylStage.style.setProperty("--np-my", `${((tiltY + 0.5) * 100).toFixed(1)}%`);
    });
  });

  npVinylStage?.addEventListener("mouseleave", () => {
    if (tiltRaf) {
      cancelAnimationFrame(tiltRaf);
      tiltRaf = 0;
    }
    npVinylStage.classList.remove("tilting");
    npVinylStage.style.setProperty("--np-rx", "0deg");
    npVinylStage.style.setProperty("--np-ry", "0deg");
  });

  npAutoplayCheck?.addEventListener("change", () => {
    invoke("set_autoplay", { enabled: npAutoplayCheck.checked }).catch(() => {});
  });
  invoke("get_autoplay")
    .then((on) => {
      if (npAutoplayCheck) npAutoplayCheck.checked = Boolean(on);
    })
    .catch(() => {});

  let npCloseTimer = null;
  let ambientVideoTimer = null;

  function stopAmbientVideoSync() {
    if (ambientVideoTimer !== null) {
      clearInterval(ambientVideoTimer);
      ambientVideoTimer = null;
    }
    npAmbientBg?.classList.remove("video-sync");
  }

  function startAmbientVideoSync() {
    if (ambientVideoTimer !== null) return;
    npAmbientBg?.classList.add("video-sync");
    ambientVideoTimer = setInterval(() => {
      if (!npOpen || !npCoverVideo || !npAmbientBg || npCoverVideo.classList.contains("hidden")) {
        stopAmbientVideoSync();
        return;
      }
      if (npCoverVideo.paused || npCoverVideo.readyState < 2) return;
      const w = 48;
      const h = 48;
      if (npAmbientBg.width !== w || npAmbientBg.height !== h) {
        npAmbientBg.width = w;
        npAmbientBg.height = h;
      }
      const ctx = npAmbientBg.getContext("2d");
      if (!ctx) return;
      ctx.drawImage(npCoverVideo, 0, 0, w, h);
      npAmbientBg.classList.remove("hidden");
    }, 350);
  }

  function openNowPlaying(tab) {
    if (!npView || !welcomeScreen.classList.contains("hidden")) return;
    clearTimeout(npCloseTimer);
    npOpen = true;
    npView.classList.remove("hidden", "np-closing");
    if (tab) setNpTab(tab);
    else setNpTab(npActiveTab);
    syncNowPlayingControls();
    onTrackChangedForNowPlaying();
    if (npCoverVideo && !npCoverVideo.classList.contains("hidden") && state.status === "Playing") {
      npCoverVideo.play().then(startAmbientVideoSync).catch(() => {});
    }
    startLyricsLoop();
  }

  async function closeNowPlaying() {
    if (!npView || !npOpen) return;
    if (npFullscreen) {
      await setNowPlayingFullscreen(false);
    }
    npOpen = false;
    stopLyricsLoop();
    stopAmbientVideoSync();
    if (npCoverVideo && !npCoverVideo.paused) {
      npCoverVideo.pause();
    }
    npView.classList.add("np-closing");
    clearTimeout(npCloseTimer);
    npCloseTimer = setTimeout(() => {
      npView.classList.add("hidden");
      npView.classList.remove("np-closing");
    }, 280);
  }

  let fsIdleTimer = null;
  function bumpFullscreenActivity() {
    if (!npFullscreen) return;
    npView?.classList.remove("fullscreen-idle");
    clearTimeout(fsIdleTimer);
    fsIdleTimer = setTimeout(() => {
      if (npFullscreen) npView?.classList.add("fullscreen-idle");
    }, 3000);
  }
  npView?.addEventListener("mousemove", bumpFullscreenActivity, { passive: true });

  async function setNowPlayingFullscreen(enable) {
    npFullscreen = Boolean(enable);
    document.body.classList.toggle("np-fullscreen", npFullscreen);
    npView?.classList.toggle("fullscreen", npFullscreen);
    npView?.classList.remove("fullscreen-idle");
    clearTimeout(fsIdleTimer);
    if (npFullscreen) bumpFullscreenActivity();
    iconEnterFs?.classList.toggle("hidden", npFullscreen);
    iconExitFs?.classList.toggle("hidden", !npFullscreen);
    try {
      await invoke("set_fullscreen", { fullscreen: npFullscreen });
    } catch (_) {}
  }

  playerBar?.addEventListener("click", (e) => {
    if (e.target.closest("button, input")) return;
    if (npOpen) closeNowPlaying();
    else openNowPlaying("lyrics");
  });

  btnOpenNpFromBar?.addEventListener("click", (e) => {
    e.stopPropagation();
    if (npOpen) closeNowPlaying();
    else openNowPlaying("lyrics");
  });

  btnQueueTop?.addEventListener("click", () => {
    if (npOpen && npActiveTab === "queue") closeNowPlaying();
    else openNowPlaying("queue");
  });

  document.getElementById("btn-np-radio")?.addEventListener("click", () => {
    const item = state.currentItem;
    if (!item) return;
    const vid = extractVideoIdFromSource(item);
    invoke("play_song_with_radio", {
      track: {
        id: vid || item.title,
        title: item.title || "Unknown",
        artist: item.artist || "Unknown Artist",
        album: item.album || null,
        duration_ms: Math.round((state.durationSecs || 0) * 1000),
        webpage_url: item.source_url || (vid ? `https://music.youtube.com/watch?v=${vid}` : ""),
        thumbnail_url: item.thumbnail_url || null,
        source: "YouTube Music",
      },
    }).catch(() => {});
  });

  btnNpClose?.addEventListener("click", () => closeNowPlaying());
  btnNpFullscreen?.addEventListener("click", () => {
    if (typeof window.__veloToggleStageFullscreen === "function") {
      window.__veloToggleStageFullscreen(true);
    } else {
      setNowPlayingFullscreen(!npFullscreen);
    }
  });
  npTabLyrics?.addEventListener("click", () => setNpTab("lyrics"));
  npTabQueue?.addEventListener("click", () => setNpTab("queue"));

  btnSyncMinus?.addEventListener("click", () => {
    lyricsOffsetSecs = Math.round((lyricsOffsetSecs - 0.5) * 10) / 10;
    if (npSyncValue) npSyncValue.textContent = `${lyricsOffsetSecs >= 0 ? "" : ""}${lyricsOffsetSecs.toFixed(1)}s`;
  });

  btnSyncPlus?.addEventListener("click", () => {
    lyricsOffsetSecs = Math.round((lyricsOffsetSecs + 0.5) * 10) / 10;
    if (npSyncValue) npSyncValue.textContent = `${lyricsOffsetSecs.toFixed(1)}s`;
  });

  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && npFullscreen) {
      setNowPlayingFullscreen(false);
    }
  });

  npBtnPlay?.addEventListener("click", () => invoke("toggle_pause"));
  npCoverImg?.parentElement?.addEventListener("click", () => invoke("toggle_pause"));
  npBtnPrev?.addEventListener("click", () => invoke("prev_track"));
  npBtnNext?.addEventListener("click", () => invoke("next_track"));
  npBtnShuffle?.addEventListener("click", () => invoke("set_shuffle", { enabled: !state.shuffle }));
  npBtnRepeat?.addEventListener("click", () =>
    invoke("set_repeat", { mode: nextRepeatMode(state.repeat) })
  );

  npSeekSlider?.addEventListener("input", () => {
    npIsSeeking = true;
    const dur = Number(npSeekSlider.max) || 1;
    const val = Number(npSeekSlider.value) || 0;
    if (npTimeElapsed) npTimeElapsed.textContent = formatSecs(val);
    updateSliderFill(npSeekSlider, (val / dur) * 100);
  });

  npSeekSlider?.addEventListener("change", async () => {
    const val = Number(npSeekSlider.value) || 0;
    npIsSeeking = false;
    state.positionSecs = val;
    lastPosTimeMs = performance.now();
    await invoke("seek_to", { secs: val });
  });

  function upgradeHighResCover(raw, videoId) {
    if (raw && raw.startsWith("http") && !raw.includes("pixel")) {
      if (!raw.includes("sqp=")) {
        if (/=w\d+-h\d+[^&?]*/.test(raw)) {
          return raw.replace(/=w\d+-h\d+[^&?]*/, "=w1200-h1200-l90-rj");
        }
        if (/=s\d+[^&?]*/.test(raw)) {
          return raw.replace(/=s\d+[^&?]*/, "=s1200-c-k-c0x00ffffff-no-rj");
        }
      }
      return raw;
    }
    if (videoId) {
      return `https://i.ytimg.com/vi/${videoId}/maxresdefault.jpg`;
    }
    return null;
  }

  function syncNowPlayingControls() {
    if (!npView) return;
    const item = state.currentItem;
    const npCoverWrap = npCoverImg?.parentElement;
    if (item) {
      npTitleEl.textContent = item.title || "Unknown Title";
      npArtistEl.textContent = item.artist || "Unknown Artist";
      const vid = extractVideoIdFromSource(item);
      const rawThumb = item.thumbnail_url || null;
      const thumb = currentArtworkStatic || upgradeHighResCover(rawThumb, vid);
      if (thumb) {
        npCoverImg.onerror = () => {
          if (rawThumb && npCoverImg.src !== rawThumb) {
            npCoverImg.src = rawThumb;
          } else if (vid) {
            npCoverImg.src = `https://i.ytimg.com/vi/${vid}/hqdefault.jpg`;
          }
        };
        if (npCoverImg.src !== thumb) {
          npCoverImg.src = thumb;
        }
        if (npVinylLabel) {
          if (npVinylLabel.src !== thumb) npVinylLabel.src = thumb;
          npVinylLabel.classList.remove("hidden");
        }
        npCoverImg.classList.remove("hidden");
        npCoverPlaceholder.classList.add("hidden");
        const ambientSrc = rawThumb || thumb;
        window.__veloRenderBlurredBg?.(npAmbientBg, ambientSrc, {
          blurPx: 36,
          saturate: 1.6,
          brightness: 0.45,
        });
        npAmbientBg.classList.remove("hidden");
      } else {
        npCoverImg.classList.add("hidden");
        npVinylLabel?.classList.add("hidden");
        npCoverPlaceholder.classList.remove("hidden");
        npAmbientBg.classList.add("hidden");
      }
    } else {
      npTitleEl.textContent = "Not Playing";
      npArtistEl.textContent = "No track selected";
      npCoverImg.classList.add("hidden");
      npVinylLabel?.classList.add("hidden");
      npCoverPlaceholder.classList.remove("hidden");
      npAmbientBg.classList.add("hidden");
      if (npCoverVideo) {
        npCoverVideo.classList.remove("ready");
        npCoverVideo.classList.add("hidden");
      }
    }

    const playing = state.status === "Playing" || state.status === "Loading";
    npCoverWrap?.classList.toggle("playing", state.status === "Playing");
    npVinylStage?.classList.toggle("playing", state.status === "Playing");
    if (npCoverVideo && !npCoverVideo.classList.contains("hidden")) {
      if (state.status === "Playing" && npOpen) {
        npCoverVideo.play().then(startAmbientVideoSync).catch(() => {});
      } else if (state.status === "Paused" || state.status === "Stopped") {
        npCoverVideo.pause();
        stopAmbientVideoSync();
      }
    }
    npIconPlay?.classList.toggle("hidden", playing);
    npIconPause?.classList.toggle("hidden", !playing);
    npBtnShuffle?.classList.toggle("active", state.shuffle);
    npBtnRepeat?.classList.toggle("active", state.repeat !== "Off");
    if (npBtnPrev) npBtnPrev.disabled = btnPrev?.disabled ?? false;
    if (npBtnNext) npBtnNext.disabled = btnNext?.disabled ?? false;

    if (!npIsSeeking && npSeekSlider) {
      const dur = Math.max(0, state.durationSecs);
      const pos = Math.min(dur || 0, Math.max(0, state.positionSecs));
      npSeekSlider.max = String(dur > 0 ? dur : 100);
      npSeekSlider.value = String(dur > 0 ? pos : 0);
      updateSliderFill(npSeekSlider, dur > 0 ? (pos / dur) * 100 : 0);
      if (npTimeElapsed) npTimeElapsed.textContent = formatSecs(pos);
      if (npTimeTotal) npTimeTotal.textContent = formatSecs(dur);
    }
  }

  function renderNowPlayingQueue(qSnap) {
    if (!npQueueList) return;
    npQueueList.innerHTML = "";
    const items = qSnap?.items || [];
    const curIdx = qSnap?.current_index;
    if (npQueueSource) {
      npQueueSource.textContent = state.currentItem?.artist || "VeloMusic";
    }
    if (items.length === 0) {
      const empty = document.createElement("div");
      empty.className = "np-empty-state";
      empty.textContent = "Queue is empty.";
      npQueueList.appendChild(empty);
      return;
    }

    items.forEach((it, idx) => {
      if (curIdx !== null && curIdx !== undefined && idx === curIdx + 1) {
        const sep = document.createElement("div");
        sep.className = "np-queue-section-label";
        sep.textContent = "\u221e Autoplay";
        npQueueList.appendChild(sep);
      }
      const row = document.createElement("button");
      row.type = "button";
      row.className = `np-queue-item${idx === curIdx ? " current" : ""}`;

      const idxEl = document.createElement("span");
      idxEl.className = "np-queue-idx";
      idxEl.textContent = idx === curIdx ? "\u25b6" : String(idx + 1);
      row.appendChild(idxEl);

      const thumb = document.createElement("div");
      thumb.className = "np-queue-thumb";
      thumb.appendChild(createCoverImg({ ...it, video_id: null }));
      row.appendChild(thumb);

      const meta = document.createElement("div");
      meta.className = "np-queue-meta";
      const t = document.createElement("div");
      t.className = "np-queue-title";
      t.textContent = it.title;
      const a = document.createElement("div");
      a.className = "np-queue-artist";
      a.textContent = it.artist || "YouTube Music";
      meta.appendChild(t);
      meta.appendChild(a);
      row.appendChild(meta);

      if (it.duration_ms > 0) {
        const dur = document.createElement("span");
        dur.className = "np-queue-dur";
        dur.textContent = formatSecs(it.duration_ms / 1000);
        row.appendChild(dur);
      }

      row.addEventListener("click", () => {
        invoke("play_queue_index", { index: idx }).catch(() => {});
      });
      npQueueList.appendChild(row);
    });
  }

  function extractVideoIdFromSource(item) {
    const u = item?.source?.value;
    if (typeof u !== "string") return null;
    const m = u.match(/[?&]v=([a-zA-Z0-9_-]{11})/);
    return m ? m[1] : null;
  }

  function maybeRefetchLyricsWithDuration() {
    const item = state.currentItem;
    if (!item || lyricsFetchedWithDur || state.durationSecs <= 1) return;
    const key = `${item.title}__${item.artist}`;
    if (key !== lyricsTrackKey) return;
    lyricsFetchedWithDur = true;
    const videoId = extractVideoIdFromSource(item);
    invoke("get_lyrics", {
      title: item.title,
      artist: item.artist || "",
      durationSecs: state.durationSecs,
      videoId,
    })
      .then((res) => {
        if (lyricsTrackKey === key && res) {
          currentLyrics = res;
          renderLyricsContent(res);
        }
      })
      .catch(() => {});
  }

  async function onTrackChangedForNowPlaying() {
    syncNowPlayingControls();
    if (npOpen && npActiveTab === "queue") {
      invoke("get_queue").then(renderNowPlayingQueue).catch(() => {});
    }
    const item = state.currentItem;
    if (!item) {
      lyricsTrackKey = "";
      lyricsFetchedWithDur = false;
      currentLyrics = null;
      renderLyricsContent(null);
      return;
    }
    const key = `${item.title}__${item.artist}`;
    if (key !== artworkTrackKey) {
      artworkTrackKey = key;
      currentArtworkStatic = null;
      if (window.__veloHls) {
        try {
          window.__veloHls.destroy();
        } catch (_) {}
        window.__veloHls = null;
      }
      if (npCoverVideo) {
        stopAmbientVideoSync();
        npCoverVideo.classList.remove("ready");
        npCoverVideo.classList.add("hidden");
        npCoverVideo.removeAttribute("src");
        npCoverVideo.load();
      }

      const playDirectMp4 = (mp4Url) => {
        if (!mp4Url || !npCoverVideo) return;
        npCoverVideo.oncanplay = () => {
          if (artworkTrackKey !== key) return;
          npCoverVideo.classList.remove("hidden");
          requestAnimationFrame(() => npCoverVideo.classList.add("ready"));
          if (state.status === "Paused" || state.status === "Stopped") {
            npCoverVideo.pause();
            stopAmbientVideoSync();
          } else {
            npCoverVideo.play().then(startAmbientVideoSync).catch(() => {});
          }
        };
        npCoverVideo.onerror = () => {
          npCoverVideo.classList.remove("ready");
          npCoverVideo.classList.add("hidden");
        };
        npCoverVideo.src = mp4Url;
        npCoverVideo.load();
      };

      const applyArtworkResult = (art) => {
        if (artworkTrackKey !== key || !art) return;
        const rawThumb = item.thumbnail_url || "";
        const hasOfficialYtmArt =
          rawThumb.includes("googleusercontent.com") || rawThumb.includes("ggpht.com");
        if (art.static_url && !hasOfficialYtmArt) {
          currentArtworkStatic = art.static_url;
          npCoverImg.src = art.static_url;
          if (npVinylLabel) {
            npVinylLabel.src = art.static_url;
            npVinylLabel.classList.remove("hidden");
          }
          window.__veloRenderBlurredBg?.(npAmbientBg, art.static_url, {
            blurPx: 36,
            saturate: 1.6,
            brightness: 0.45,
          });
          npCoverImg.classList.remove("hidden");
          npCoverPlaceholder.classList.add("hidden");
          npAmbientBg.classList.remove("hidden");
          if (coverImg) {
            coverImg.style.transform = "";
            coverImg.src = art.static_url;
            coverImg.classList.remove("hidden");
            coverPlaceholder?.classList.add("hidden");
          }
        }
        if (!npCoverVideo) return;
        const startCover = () => {
        if (artworkTrackKey !== key) return;
        if (art.hls_url && typeof Hls !== "undefined" && Hls.isSupported()) {
          const hls = new Hls({ enableWorker: true });
          window.__veloHls = hls;
          let hlsLoaded = false;
          hls.loadSource(art.hls_url);
          hls.attachMedia(npCoverVideo);
          hls.on(Hls.Events.MANIFEST_PARSED, () => {
            if (artworkTrackKey !== key) return;
            hlsLoaded = true;
            npCoverVideo.classList.remove("hidden");
            requestAnimationFrame(() => npCoverVideo.classList.add("ready"));
            if (state.status === "Paused" || state.status === "Stopped") {
              npCoverVideo.pause();
              stopAmbientVideoSync();
            } else {
              npCoverVideo.play().then(startAmbientVideoSync).catch(() => {});
            }
          });
          hls.on(Hls.Events.ERROR, (_, data) => {
            if (data?.fatal && !hlsLoaded) {
              try {
                hls.destroy();
              } catch (_) {}
              if (window.__veloHls === hls) window.__veloHls = null;
              playDirectMp4(art.video_url);
            }
          });
        } else if (art.video_url) {
          playDirectMp4(art.video_url);
        }
        };
        // hls.js is deferred, so wait for it if it is still loading before playing an HLS cover
        if (!window.__veloEnsureHls) {
          window.__veloEnsureHls = () => {
            if (typeof Hls !== "undefined") return Promise.resolve();
            const existing = document.querySelector('script[src*="hls.min.js"]');
            if (existing) {
              return new Promise((resolve) => {
                existing.addEventListener("load", () => resolve(), { once: true });
                existing.addEventListener("error", () => resolve(), { once: true });
                setTimeout(resolve, 2500);
              });
            }
            return Promise.resolve();
          };
        }
        if (art.hls_url && window.__veloEnsureHls) window.__veloEnsureHls().then(startCover);
        else startCover();
      };

      let cachedArt = null;
      try {
        localStorage.removeItem("velomusic.artworkCache");
        localStorage.removeItem("velomusic.artworkCache.v2");
        const artMap = JSON.parse(localStorage.getItem("velomusic.artworkCache.v3") || "{}");
        if (artMap && artMap[key]) cachedArt = artMap[key];
      } catch (_) {}

      if (localStorage.getItem("velomusic.animCovers") === "0") {
        // Animated covers disabled in Settings
      } else if (cachedArt) {
        applyArtworkResult(cachedArt);
      } else invoke("get_animated_artwork", {
        title: item.title,
        artist: item.artist || "",
        album: item.album || null,
      })
        .then((art) => {
          if (art && (art.static_url || art.hls_url || art.video_url)) {
            try {
              const artMap = JSON.parse(localStorage.getItem("velomusic.artworkCache.v3") || "{}");
              artMap[key] = art;
              const keys = Object.keys(artMap);
              if (keys.length > 60) delete artMap[keys[0]];
              localStorage.setItem("velomusic.artworkCache.v3", JSON.stringify(artMap));
            } catch (_) {}
          }
          applyArtworkResult(art);
        })
        .catch(() => {});
    }

    if (key === lyricsTrackKey) return;
    lyricsTrackKey = key;
    lyricsOffsetSecs = 0;
    if (npSyncValue) npSyncValue.textContent = "0.0s";
    if (npLyricsList) {
      npLyricsList.innerHTML = `<div class="np-empty-state">Searching lyrics...</div>`;
    }
    const dur =
      state.durationSecs > 1
        ? state.durationSecs
        : item.duration_ms > 0
          ? item.duration_ms / 1000
          : null;
    lyricsFetchedWithDur = dur !== null;
    try {
      const lyrMap = JSON.parse(localStorage.getItem("velomusic.lyricsCache") || "{}");
      if (lyrMap && lyrMap[key]) {
        currentLyrics = lyrMap[key];
        renderLyricsContent(currentLyrics);
        return;
      }
    } catch (_) {}

    const videoId = extractVideoIdFromSource(item);
    try {
      const res = await invoke("get_lyrics", {
        title: item.title,
        artist: item.artist || "",
        durationSecs: dur,
        videoId,
      });
      if (lyricsTrackKey !== key) return;
      if (res) {
        try {
          const lyrMap = JSON.parse(localStorage.getItem("velomusic.lyricsCache") || "{}");
          lyrMap[key] = res;
          const keys = Object.keys(lyrMap);
          if (keys.length > 50) delete lyrMap[keys[0]];
          localStorage.setItem("velomusic.lyricsCache", JSON.stringify(lyrMap));
        } catch (_) {}
      }
      currentLyrics = res;
      renderLyricsContent(res);
    } catch (_) {
      if (lyricsTrackKey === key) {
        renderLyricsContent(null);
      }
    }
  }

