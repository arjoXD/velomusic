  // --- Stage: a custom fullscreen view (press V) ---
  const STAGE_LAYOUTS = ["split", "lyrics", "cover"];
  let stageOpen = false;
  let stageTimer = null;
  let stageIdle = null;
  let stageArt = null;
  let stageLayout = localStorage.getItem("velomusic.stageLayout");
  if (!STAGE_LAYOUTS.includes(stageLayout)) stageLayout = "split";

  const stage = document.createElement("section");
  stage.id = "stage";
  stage.setAttribute("aria-label", "Fullscreen player");
  stage.innerHTML = `
    <canvas class="stage-bg" aria-hidden="true"></canvas>
    <header class="stage-chrome">
      <span class="stage-clock"></span>
      <div>
        <button type="button" data-layout="split">Cover and lyrics</button>
        <button type="button" data-layout="lyrics">Lyrics</button>
        <button type="button" data-layout="cover">Cover</button>
        <button type="button" data-act="exit">Exit</button>
      </div>
    </header>
    <div class="stage-body">
      <div class="stage-left">
        <img class="stage-art" alt="" hidden />
        <div class="stage-title"></div>
        <div class="stage-artist"></div>
      </div>
      <div class="stage-lyrics"><p></p><p class="now"></p><p></p></div>
    </div>
    <footer class="stage-chrome">
      <button type="button" data-act="btn-prev">Previous</button>
      <button type="button" data-act="btn-play">Play</button>
      <button type="button" data-act="btn-next">Next</button>
      <div class="stage-progress"><span></span></div>
      <span class="stage-time"></span>
    </footer>`;
  document.body.appendChild(stage);

  const stageEl = (sel) => stage.querySelector(sel);
  const stageText = (el, text) => {
    if (el.textContent !== text) el.textContent = text;
  };

  function renderStage() {
    const item = state.currentItem;
    stageText(stageEl(".stage-title"), item?.title || "Nothing playing");
    stageText(stageEl(".stage-artist"), item?.artist || "");
    stageText(stageEl(".stage-clock"), new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }));
    stageText(stageEl('[data-act="btn-play"]'), state.status === "Playing" ? "Pause" : "Play");

    const src = item && !coverImg.classList.contains("hidden") ? coverImg.getAttribute("src") : "";
    if (src !== stageArt) {
      stageArt = src;
      stageEl(".stage-art").hidden = stageEl(".stage-bg").hidden = !src;
      if (src) {
        stageEl(".stage-art").src = src;
        window.__veloRenderBlurredBg(stageEl(".stage-bg"), src, { blurPx: 48, brightness: 0.38 });
      }
    }

    const live = state.status === "Playing" && !state.buffering;
    const dur = Math.max(0, state.durationSecs);
    let pos = state.positionSecs + (live ? (performance.now() - lastPosTimeMs) / 1000 : 0);
    if (dur) pos = Math.min(pos, dur);
    stageEl(".stage-progress span").style.width = `${dur ? (pos / dur) * 100 : 0}%`;
    stageText(stageEl(".stage-time"), dur ? `${formatSecs(pos)} / ${formatSecs(dur)}` : "");

    const mine = item && lyricsTrackKey === `${item.title}__${item.artist}`;
    const lines = (mine && currentLyrics?.synced) || [];
    let i = -1;
    while (i + 1 < lines.length && lines[i + 1].time_secs <= pos + lyricsOffsetSecs) i++;
    const shown = lines.length
      ? [lines[i - 1]?.text, i < 0 ? "♪" : lines[i].text || "♪", lines[i + 1]?.text]
      : ["", item ? "No synced lyrics for this song" : "", ""];
    stage.querySelectorAll(".stage-lyrics p").forEach((p, n) => stageText(p, shown[n] || ""));
  }

  function setStageLayout(layout) {
    stageLayout = layout;
    localStorage.setItem("velomusic.stageLayout", layout);
    stage.dataset.layout = layout;
    for (const b of stage.querySelectorAll("[data-layout]")) {
      b.setAttribute("aria-pressed", String(b.dataset.layout === layout));
    }
  }

  // Controls and cursor hide after 3s without the mouse moving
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
      stage.classList.remove("open");
    }
    invoke("set_fullscreen", { fullscreen: open }).catch(() => {});
  }

  stage.addEventListener("mousemove", wakeStage);
  stage.addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    if (b.dataset.layout) setStageLayout(b.dataset.layout);
    else if (b.dataset.act === "exit") setStage(false);
    else document.getElementById(b.dataset.act)?.click();
  });

  // Capture phase, so Esc / F / F11 don't also reach the Now Playing shortcuts
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.ctrlKey || e.altKey || e.metaKey || e.target.closest?.("input, textarea")) return;
      const key = e.key.toLowerCase();
      if (!stageOpen && key !== "v") return;
      if (key === "v") setStage(!stageOpen);
      else if (key === "escape" || key === "f11") setStage(false);
      else if (key === "l") setStageLayout(STAGE_LAYOUTS[(STAGE_LAYOUTS.indexOf(stageLayout) + 1) % 3]);
      else if (!["f", "q", "y", "1", "2"].includes(key)) return;
      e.preventDefault();
      e.stopImmediatePropagation();
    },
    true
  );

  setStageLayout(stageLayout);
