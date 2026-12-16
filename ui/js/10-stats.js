  // --- Listening Stats Page ---
  const statsViewEl = document.getElementById("stats-view");
  let activeStatsRange = "7d";
  let confirmClearStats = false;

  function formatStatsDuration(totalSecs) {
    const s = Math.max(0, Math.floor(totalSecs || 0));
    if (s < 60) return `${s}s`;
    const mins = Math.floor(s / 60);
    if (mins < 60) return `${mins}m`;
    const hrs = Math.floor(mins / 60);
    const remMins = mins % 60;
    return remMins > 0 ? `${hrs}h ${remMins}m` : `${hrs}h`;
  }

  function makeStatsThumb(coverUrl, fallbackText, round = false) {
    const box = document.createElement("div");
    box.className = `stats-thumb${round ? " round" : ""}`;
    if (coverUrl) {
      const img = document.createElement("img");
      img.alt = "";
      img.loading = "lazy";
      img.decoding = "async";
      img.src = coverUrl;
      img.onerror = () => {
        img.remove();
        box.textContent = (fallbackText || "?").trim().charAt(0).toUpperCase() || "?";
      };
      box.appendChild(img);
    } else {
      box.textContent = (fallbackText || "?").trim().charAt(0).toUpperCase() || "?";
    }
    return box;
  }

  function buildStatsBarChart(titleText, metaText, points, showSparseLabels = false) {
    const panel = document.createElement("div");
    panel.className = "stats-panel";

    const head = document.createElement("div");
    head.className = "stats-panel-head";
    const tEl = document.createElement("div");
    tEl.className = "stats-panel-title";
    tEl.textContent = titleText;
    const mEl = document.createElement("div");
    mEl.className = "stats-panel-meta";
    mEl.textContent = metaText;
    head.appendChild(tEl);
    head.appendChild(mEl);
    panel.appendChild(head);

    const row = document.createElement("div");
    row.className = "stats-bars-row";
    const maxSecs = Math.max(1, ...points.map((p) => p.secs || 0));

    points.forEach((pt, idx) => {
      const col = document.createElement("div");
      col.className = `stats-bar-col${pt.secs > 0 ? "" : " empty"}`;
      col.title = `${pt.label}: ${formatStatsDuration(pt.secs)}`;

      const fill = document.createElement("div");
      fill.className = "stats-bar-fill";
      const pct = pt.secs > 0 ? Math.max(6, Math.round((pt.secs / maxSecs) * 100)) : 2;
      fill.style.height = `${pct}%`;
      col.appendChild(fill);

      const lbl = document.createElement("div");
      lbl.className = "stats-bar-lbl";
      if (!showSparseLabels || idx % 4 === 0 || idx === points.length - 1) {
        lbl.textContent = pt.label;
      } else {
        lbl.textContent = "";
      }
      col.appendChild(lbl);
      row.appendChild(col);
    });

    panel.appendChild(row);
    return panel;
  }

  function buildSummaryCard(label, value, deltaText = "", deltaKind = "") {
    const card = document.createElement("div");
    card.className = "stats-stat-card";
    const lEl = document.createElement("div");
    lEl.className = "stats-stat-label";
    lEl.textContent = label;
    const vEl = document.createElement("div");
    vEl.className = "stats-stat-value";
    vEl.textContent = value;
    card.appendChild(lEl);
    card.appendChild(vEl);
    if (deltaText) {
      const dEl = document.createElement("div");
      dEl.className = `stats-stat-delta${deltaKind ? ` ${deltaKind}` : ""}`;
      dEl.textContent = deltaText;
      card.appendChild(dEl);
    }
    return card;
  }

  function renderStatsData(data) {
    if (!statsViewEl) return;
    statsViewEl.textContent = "";

    // Header
    const header = document.createElement("div");
    header.className = "stats-header";
    const leftHead = document.createElement("div");
    const hTitle = document.createElement("h1");
    hTitle.className = "stats-title";
    hTitle.textContent = "Listening Stats";
    const hSub = document.createElement("p");
    hSub.className = "stats-subtitle";
    hSub.textContent = "Real playback time & play counts saved locally.";
    leftHead.appendChild(hTitle);
    leftHead.appendChild(hSub);
    header.appendChild(leftHead);

    const actions = document.createElement("div");
    actions.className = "stats-header-actions";
    const pills = document.createElement("div");
    pills.className = "stats-range-pills";
    const ranges = [
      { id: "7d", label: "7 days" },
      { id: "30d", label: "30 days" },
      { id: "12m", label: "12 months" },
      { id: "all", label: "All time" },
    ];
    for (const r of ranges) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `stats-range-btn${activeStatsRange === r.id ? " active" : ""}`;
      btn.textContent = r.label;
      btn.addEventListener("click", () => {
        activeStatsRange = r.id;
        confirmClearStats = false;
        loadAndRenderStats();
      });
      pills.appendChild(btn);
    }
    actions.appendChild(pills);

    if (confirmClearStats) {
      const cw = document.createElement("div");
      cw.className = "stats-confirm-wrap";
      const yes = document.createElement("button");
      yes.type = "button";
      yes.className = "stats-confirm-yes";
      yes.textContent = "Confirm Clear";
      yes.addEventListener("click", async () => {
        confirmClearStats = false;
        await invoke("clear_listening_stats").catch(() => {});
        loadAndRenderStats();
      });
      const no = document.createElement("button");
      no.type = "button";
      no.className = "stats-confirm-no";
      no.textContent = "Cancel";
      no.addEventListener("click", () => {
        confirmClearStats = false;
        renderStatsData(data);
      });
      cw.appendChild(yes);
      cw.appendChild(no);
      actions.appendChild(cw);
    } else {
      const clr = document.createElement("button");
      clr.type = "button";
      clr.className = "stats-clear-btn";
      clr.textContent = "Clear Stats";
      clr.addEventListener("click", () => {
        confirmClearStats = true;
        renderStatsData(data);
      });
      actions.appendChild(clr);
    }
    header.appendChild(actions);
    statsViewEl.appendChild(header);

    if (!data || (data.total_secs === 0 && data.total_plays === 0)) {
      const empty = document.createElement("div");
      empty.className = "stats-empty";
      const et = document.createElement("div");
      et.className = "stats-empty-title";
      et.textContent = "No listening stats yet";
      const es = document.createElement("div");
      es.className = "stats-empty-sub";
      es.textContent = "Play some music for at least 30 seconds (or half of a short track) to see your listening time, charts, and top tracks here.";
      empty.appendChild(et);
      empty.appendChild(es);
      statsViewEl.appendChild(empty);
      return;
    }

    // Summary row
    const summaryGrid = document.createElement("div");
    summaryGrid.className = "stats-summary-grid";

    let deltaText = "";
    let deltaKind = "";
    if (typeof data.prev_total_secs === "number") {
      if (data.prev_total_secs > 0) {
        const pct = Math.round(((data.total_secs - data.prev_total_secs) / data.prev_total_secs) * 100);
        deltaText = `${pct >= 0 ? "+" : ""}${pct}% vs previous`;
        deltaKind = pct >= 0 ? "up" : "down";
      } else if (data.total_secs > 0) {
        deltaText = "New activity";
        deltaKind = "up";
      }
    }
    summaryGrid.appendChild(buildSummaryCard("Total Time", formatStatsDuration(data.total_secs), deltaText, deltaKind));
    summaryGrid.appendChild(buildSummaryCard("Plays", String(data.total_plays || 0)));
    summaryGrid.appendChild(buildSummaryCard("Songs", String(data.unique_songs || 0)));
    summaryGrid.appendChild(buildSummaryCard("Artists", String(data.unique_artists || 0)));
    summaryGrid.appendChild(buildSummaryCard("Day Streak", `${data.day_streak || 0}d`));
    statsViewEl.appendChild(summaryGrid);

    // Charts
    const chartsGrid = document.createElement("div");
    chartsGrid.className = "stats-charts-grid";
    const timelinePts = Array.isArray(data.timeline) ? data.timeline : [];
    chartsGrid.appendChild(
      buildStatsBarChart(
        "Listening Over Time",
        formatStatsDuration(data.total_secs),
        timelinePts,
        timelinePts.length > 12,
      ),
    );

    const hoursArr = Array.isArray(data.hours) ? data.hours : new Array(24).fill(0);
    let peakHour = 0;
    for (let h = 1; h < 24; h++) {
      if ((hoursArr[h] || 0) > (hoursArr[peakHour] || 0)) peakHour = h;
    }
    const hourPts = hoursArr.map((secs, h) => ({
      label: `${h}:00`,
      secs: secs || 0,
    }));
    chartsGrid.appendChild(
      buildStatsBarChart("Time of Day", `Peak: ${peakHour}:00`, hourPts, true),
    );
    statsViewEl.appendChild(chartsGrid);

    // Top Songs, Top Artists, Top Albums
    const listsGrid = document.createElement("div");
    listsGrid.className = "stats-lists-grid";

    // Top Songs (click to play)
    const songsPanel = document.createElement("div");
    songsPanel.className = "stats-panel";
    const sHead = document.createElement("div");
    sHead.className = "stats-panel-head";
    const sTitle = document.createElement("div");
    sTitle.className = "stats-panel-title";
    sTitle.textContent = "Top Songs";
    sHead.appendChild(sTitle);
    songsPanel.appendChild(sHead);

    const sList = document.createElement("div");
    sList.className = "stats-list";
    const topSongs = Array.isArray(data.top_songs) ? data.top_songs : [];
    const playableTracks = topSongs
      .filter((s) => s.webpage_url)
      .map((s) => ({
        id: s.webpage_url,
        title: s.title,
        artist: s.artist,
        album: s.album || null,
        duration_ms: 0,
        webpage_url: s.webpage_url,
        thumbnail_url: s.cover_url || null,
        source: "YouTube Music",
      }));

    topSongs.forEach((song, idx) => {
      const row = document.createElement("button");
      row.type = "button";
      row.className = `stats-list-row${song.webpage_url ? " clickable" : ""}`;

      const rank = document.createElement("div");
      rank.className = "stats-rank";
      rank.textContent = String(idx + 1);
      row.appendChild(rank);

      row.appendChild(makeStatsThumb(song.cover_url, song.title, false));

      const meta = document.createElement("div");
      meta.className = "stats-row-meta";
      const rt = document.createElement("div");
      rt.className = "stats-row-title";
      rt.textContent = song.title || "Unknown Title";
      const rs = document.createElement("div");
      rs.className = "stats-row-sub";
      rs.textContent = song.artist || "Unknown Artist";
      meta.appendChild(rt);
      meta.appendChild(rs);
      row.appendChild(meta);

      const rr = document.createElement("div");
      rr.className = "stats-row-right";
      rr.textContent = `${song.plays}p · ${formatStatsDuration(song.secs)}`;
      row.appendChild(rr);

      if (song.webpage_url) {
        row.addEventListener("click", () => {
          const startIdx = playableTracks.findIndex((t) => t.webpage_url === song.webpage_url);
          invoke("play_online_tracks", {
            tracks: playableTracks,
            startIndex: startIdx >= 0 ? startIdx : 0,
          }).catch(() => {});
        });
      }
      sList.appendChild(row);
    });
    songsPanel.appendChild(sList);
    listsGrid.appendChild(songsPanel);

    // Top Artists
    const artistsPanel = document.createElement("div");
    artistsPanel.className = "stats-panel";
    const aHead = document.createElement("div");
    aHead.className = "stats-panel-head";
    const aTitle = document.createElement("div");
    aTitle.className = "stats-panel-title";
    aTitle.textContent = "Top Artists";
    aHead.appendChild(aTitle);
    artistsPanel.appendChild(aHead);

    const aList = document.createElement("div");
    aList.className = "stats-list";
    (data.top_artists || []).forEach((art, idx) => {
      const row = document.createElement("div");
      row.className = "stats-list-row";
      const rank = document.createElement("div");
      rank.className = "stats-rank";
      rank.textContent = String(idx + 1);
      row.appendChild(rank);
      row.appendChild(makeStatsThumb(art.cover_url, art.name, true));

      const meta = document.createElement("div");
      meta.className = "stats-row-meta";
      const rt = document.createElement("div");
      rt.className = "stats-row-title";
      rt.textContent = art.name;
      const rs = document.createElement("div");
      rs.className = "stats-row-sub";
      rs.textContent = `${art.plays} plays`;
      meta.appendChild(rt);
      meta.appendChild(rs);
      row.appendChild(meta);

      const rr = document.createElement("div");
      rr.className = "stats-row-right";
      rr.textContent = formatStatsDuration(art.secs);
      row.appendChild(rr);
      aList.appendChild(row);
    });
    artistsPanel.appendChild(aList);
    listsGrid.appendChild(artistsPanel);

    // Top Albums
    const albumsPanel = document.createElement("div");
    albumsPanel.className = "stats-panel";
    const alHead = document.createElement("div");
    alHead.className = "stats-panel-head";
    const alTitle = document.createElement("div");
    alTitle.className = "stats-panel-title";
    alTitle.textContent = "Top Albums";
    alHead.appendChild(alTitle);
    albumsPanel.appendChild(alHead);

    const alList = document.createElement("div");
    alList.className = "stats-list";
    (data.top_albums || []).forEach((alb, idx) => {
      const row = document.createElement("div");
      row.className = "stats-list-row";
      const rank = document.createElement("div");
      rank.className = "stats-rank";
      rank.textContent = String(idx + 1);
      row.appendChild(rank);
      row.appendChild(makeStatsThumb(alb.cover_url, alb.name, false));

      const meta = document.createElement("div");
      meta.className = "stats-row-meta";
      const rt = document.createElement("div");
      rt.className = "stats-row-title";
      rt.textContent = alb.name;
      const rs = document.createElement("div");
      rs.className = "stats-row-sub";
      rs.textContent = alb.subtitle || "";
      meta.appendChild(rt);
      meta.appendChild(rs);
      row.appendChild(meta);

      const rr = document.createElement("div");
      rr.className = "stats-row-right";
      rr.textContent = formatStatsDuration(alb.secs);
      row.appendChild(rr);
      alList.appendChild(row);
    });
    albumsPanel.appendChild(alList);
    listsGrid.appendChild(albumsPanel);

    statsViewEl.appendChild(listsGrid);
  }

  async function loadAndRenderStats() {
    if (!statsViewEl) return;
    const tzOffsetSecs = -new Date().getTimezoneOffset() * 60;
    try {
      const data = await invoke("get_listening_stats", {
        range: activeStatsRange,
        tzOffsetSecs,
      });
      renderStatsData(data);
    } catch (_) {
      renderStatsData(null);
    }
  }
