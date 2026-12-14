  // --- Centered Spotlight Search ---
  const btnSpotlightOpen = document.getElementById("btn-spotlight-open");
  const spotlightOverlay = document.getElementById("spotlight-overlay");
  const spotlightBox = spotlightOverlay?.querySelector(".spotlight-box");
  const spotlightInput = document.getElementById("spotlight-input");
  const spotlightSpinner = document.getElementById("spotlight-spinner");
  const spotlightResults = document.getElementById("spotlight-results");
  let spotlightTimer = null;
  let spotlightSeq = 0;
  let spotlightCloseTimer = null;

  function openSpotlight() {
    if (!spotlightOverlay || !spotlightBox || !welcomeScreen.classList.contains("hidden")) return;
    clearTimeout(spotlightCloseTimer);
    if (btnSpotlightOpen) {
      const r = btnSpotlightOpen.getBoundingClientRect();
      const targetW = Math.min(580, window.innerWidth - 48);
      const fromX = r.left + r.width / 2 - window.innerWidth / 2;
      const fromY = r.top + r.height / 2 - window.innerHeight / 2;
      const fromSx = Math.max(0.2, r.width / targetW);
      const fromSy = Math.max(0.45, r.height / 54);
      spotlightBox.style.setProperty("--from-x", `${fromX}px`);
      spotlightBox.style.setProperty("--from-y", `${fromY}px`);
      spotlightBox.style.setProperty("--from-sx", String(fromSx));
      spotlightBox.style.setProperty("--from-sy", String(fromSy));
    }
    spotlightOverlay.classList.remove("hidden");
    spotlightOverlay.classList.remove("open");
    void spotlightOverlay.offsetWidth;
    requestAnimationFrame(() => {
      spotlightOverlay.classList.add("open");
    });
    spotlightInput.focus();
    spotlightInput.select();
  }

  function closeSpotlight() {
    if (!spotlightOverlay) return;
    spotlightOverlay.classList.remove("open");
    clearTimeout(spotlightCloseTimer);
    spotlightCloseTimer = setTimeout(() => {
      spotlightOverlay.classList.add("hidden");
    }, 340);
  }

  btnSpotlightOpen?.addEventListener("click", openSpotlight);

  spotlightOverlay?.addEventListener("click", (e) => {
    if (e.target === spotlightOverlay) {
      closeSpotlight();
    }
  });

  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (spotlightOverlay.classList.contains("hidden")) {
        openSpotlight();
      } else {
        closeSpotlight();
      }
    } else if (e.key === "Escape" && !spotlightOverlay.classList.contains("hidden")) {
      closeSpotlight();
    }
  });

  async function runSpotlightSearch(query) {
    const trimmed = query.trim();
    if (!trimmed) {
      spotlightResults.classList.add("hidden");
      spotlightResults.innerHTML = "";
      spotlightSpinner.classList.add("hidden");
      return;
    }

    const seq = ++spotlightSeq;
    spotlightSpinner.classList.remove("hidden");
    try {
      const res = await invoke("search_ytmusic_all", { query: trimmed });
      if (seq !== spotlightSeq) return;
      spotlightSpinner.classList.add("hidden");
      spotlightResults.innerHTML = "";
      spotlightResults.classList.remove("hidden");

      const songs = Array.isArray(res?.songs) ? res.songs : [];
      const artists = Array.isArray(res?.artists) ? res.artists : [];
      const hasAny = songs.length > 0 || artists.length > 0;

      if (!hasAny) {
        const empty = document.createElement("div");
        empty.className = "spotlight-empty";
        empty.textContent = "No results found";
        spotlightResults.appendChild(empty);
        return;
      }

      for (const artist of artists.slice(0, 3)) {
        const row = document.createElement("button");
        row.type = "button";
        row.className = "spotlight-result-item";

        if (artist.thumbnail_url) {
          const img = document.createElement("img");
          img.className = "spotlight-result-thumb";
          img.style.borderRadius = "50%";
          img.src = artist.thumbnail_url;
          img.alt = "";
          row.appendChild(img);
        }

        const meta = document.createElement("div");
        meta.className = "spotlight-result-meta";
        const t = document.createElement("div");
        t.className = "spotlight-result-title";
        t.textContent = artist.title;
        const a = document.createElement("div");
        a.className = "spotlight-result-artist";
        a.textContent = artist.subtitle ? `Artist • ${artist.subtitle}` : "Artist";
        meta.appendChild(t);
        meta.appendChild(a);

        row.appendChild(meta);
        row.addEventListener("click", () => {
          openArtistPage(artist.id, artist.title, artist.thumbnail_url);
          closeSpotlight();
        });
        spotlightResults.appendChild(row);
      }

      for (const track of songs) {
        const row = document.createElement("button");
        row.type = "button";
        row.className = "spotlight-result-item";

        if (track.thumbnail_url) {
          const img = document.createElement("img");
          img.className = "spotlight-result-thumb";
          img.src = track.thumbnail_url;
          img.alt = "";
          row.appendChild(img);
        }

        const meta = document.createElement("div");
        meta.className = "spotlight-result-meta";

        const t = document.createElement("div");
        t.className = "spotlight-result-title";
        t.textContent = track.title;
        meta.appendChild(t);

        const a = document.createElement("div");
        a.className = "spotlight-result-artist";
        a.textContent = track.artist || "YouTube Music";
        meta.appendChild(a);

        row.appendChild(meta);
        row.addEventListener("click", () => {
          invoke("play_song_with_radio", { track }).catch(() => {});
          closeSpotlight();
        });
        spotlightResults.appendChild(row);
      }
    } catch (_) {
      if (seq === spotlightSeq) {
        spotlightSpinner.classList.add("hidden");
      }
    }
  }

  // --- Sidebar Search Page ---
  const searchView = document.getElementById("search-view");
  const searchPageInput = document.getElementById("search-page-input");
  const searchPageClear = document.getElementById("search-page-clear");
  const searchFilterPills = Array.from(document.querySelectorAll("#search-filter-pills .mood-chip"));
  const searchPageContent = document.getElementById("search-page-content");
  let searchFilter = "all";
  let searchPageTimer = null;
  let searchPageSeq = 0;
  let lastSearchResult = null;

  const BROWSE_GENRES = [
    { label: "Hip-Hop", bg: "linear-gradient(135deg, #b8421b, #5e1f0d)" },
    { label: "Pop", bg: "linear-gradient(135deg, #1b7db8, #0f3f63)" },
    { label: "Chill", bg: "linear-gradient(135deg, #2b7a5e, #113b2d)" },
    { label: "R&B", bg: "linear-gradient(135deg, #7434a6, #32144d)" },
    { label: "Electronic", bg: "linear-gradient(135deg, #1a9e8b, #0c4740)" },
    { label: "Rock", bg: "linear-gradient(135deg, #a62b38, #4a1219)" },
    { label: "Focus", bg: "linear-gradient(135deg, #3c54a8, #19244d)" },
    { label: "Workout", bg: "linear-gradient(135deg, #c25e1b, #5e2b09)" },
    { label: "Late Night", bg: "linear-gradient(135deg, #27375e, #0e1629)" },
    { label: "Indie", bg: "linear-gradient(135deg, #7d6822, #382e0d)" },
  ];

  function renderBrowseTiles() {
    if (!searchPageContent) return;
    searchPageContent.innerHTML = "";
    const heading = document.createElement("h2");
    heading.className = "feed-shelf-title";
    heading.textContent = "Browse all";
    searchPageContent.appendChild(heading);

    const grid = document.createElement("div");
    grid.className = "browse-grid";
    for (const g of BROWSE_GENRES) {
      const tile = document.createElement("button");
      tile.type = "button";
      tile.className = "browse-tile";
      tile.style.background = g.bg;
      tile.textContent = g.label;
      tile.addEventListener("click", () => {
        searchPageInput.value = g.label;
        searchPageClear?.classList.remove("hidden");
        runSearchPage(g.label);
      });
      grid.appendChild(tile);
    }
    searchPageContent.appendChild(grid);
  }

  function playSearchItem(item) {
    if (activeView === "search" && searchPageInput?.value) {
      saveSearchHistory(searchPageInput.value);
    }
    if (item.kind === "artist") {
      openArtistPage(item.id, item.title, item.thumbnail_url);
    } else if (item.kind === "song") {
      invoke("play_song_with_radio", {
        track: {
          id: item.id,
          title: item.title,
          artist: item.subtitle || "YouTube Music",
          album: null,
          duration_ms: item.duration_ms || 0,
          webpage_url: item.webpage_url,
          thumbnail_url: item.thumbnail_url,
          source: "YouTube Music",
        },
      }).catch(() => {});
    } else if (
      (item.kind === "album" ||
        item.kind === "playlist" ||
        (item.webpage_url &&
          (item.webpage_url.includes("MPRE") ||
            item.webpage_url.includes("list=") ||
            item.webpage_url.includes("browse/VL")))) &&
      typeof openAlbumPage === "function"
    ) {
      openAlbumPage(item);
    } else if (item.webpage_url) {
      invoke("play_online_url", { url: item.webpage_url }).catch(() => {});
    }
  }

  function renderSearchPageResults(res) {
    if (!searchPageContent) return;
    searchPageContent.innerHTML = "";
    if (!res) return;

    const { top_result: top, songs = [], artists = [], albums = [], playlists = [] } = res;
    const nothing =
      !top && songs.length === 0 && artists.length === 0 && albums.length === 0 && playlists.length === 0;
    if (nothing) {
      const empty = document.createElement("div");
      empty.className = "home-feed-loading";
      empty.textContent = "No results found.";
      searchPageContent.appendChild(empty);
      return;
    }

    if (searchFilter === "all" && (top || songs.length > 0)) {
      const grid = document.createElement("div");
      grid.className = "search-top-grid";

      if (top) {
        const card = document.createElement("button");
        card.type = "button";
        card.className = "search-top-card";

        const thumb = document.createElement("div");
        thumb.className = `search-top-thumb${top.kind === "artist" ? " round" : ""}`;
        thumb.appendChild(createCoverImg({ ...top, video_id: top.kind === "song" ? top.id : null }));
        card.appendChild(thumb);

        const info = document.createElement("div");
        const title = document.createElement("div");
        title.className = "search-top-title";
        title.textContent = top.title;
        const meta = document.createElement("div");
        meta.className = "search-top-meta";
        const pill = document.createElement("span");
        pill.className = "search-kind-pill";
        pill.textContent = top.kind;
        const sub = document.createElement("span");
        sub.textContent = top.subtitle || "";
        meta.appendChild(pill);
        if (top.subtitle) meta.appendChild(sub);
        info.appendChild(title);
        info.appendChild(meta);
        card.appendChild(info);

        card.addEventListener("click", () => playSearchItem(top));
        grid.appendChild(card);
      }

      if (songs.length > 0) {
        const col = document.createElement("div");
        col.className = "search-songs-col";
        for (const song of songs.slice(0, 4)) {
          col.appendChild(buildCompactTrackRow(song));
        }
        grid.appendChild(col);
      }

      searchPageContent.appendChild(grid);
    }

    if ((searchFilter === "all" || searchFilter === "songs") && songs.length > 0) {
      const sec = document.createElement("div");
      sec.className = "feed-shelf";
      const h = document.createElement("h2");
      h.className = "feed-shelf-title";
      h.textContent = "Songs";
      sec.appendChild(h);
      const grid = document.createElement("div");
      grid.className = "feed-compact-grid";
      for (const song of songs) {
        grid.appendChild(buildCompactTrackRow(song));
      }
      sec.appendChild(grid);
      searchPageContent.appendChild(sec);
    }

    if ((searchFilter === "all" || searchFilter === "artists") && artists.length > 0) {
      const sec = document.createElement("div");
      sec.className = "feed-shelf";
      const h = document.createElement("h2");
      h.className = "feed-shelf-title";
      h.textContent = "Artists";
      sec.appendChild(h);
      const row = document.createElement("div");
      row.className = "feed-row";
      for (const artist of artists) {
        const card = document.createElement("button");
        card.type = "button";
        card.className = "artist-card";
        const av = document.createElement("div");
        av.className = "artist-avatar-box";
        av.appendChild(createCoverImg(artist));
        const t = document.createElement("div");
        t.className = "feed-card-title";
        t.textContent = artist.title;
        const s = document.createElement("div");
        s.className = "feed-card-sub";
        s.textContent = artist.subtitle || "Artist";
        card.appendChild(av);
        card.appendChild(t);
        card.appendChild(s);
        card.addEventListener("click", () => playSearchItem(artist));
        row.appendChild(card);
      }
      sec.appendChild(row);
      searchPageContent.appendChild(sec);
    }

    const renderCollectionShelf = (headingText, list) => {
      if (list.length === 0) return;
      const sec = document.createElement("div");
      sec.className = "feed-shelf";
      const h = document.createElement("h2");
      h.className = "feed-shelf-title";
      h.textContent = headingText;
      sec.appendChild(h);
      const row = document.createElement("div");
      row.className = "feed-row";
      for (const item of list) {
        const card = document.createElement("button");
        card.type = "button";
        card.className = "feed-card";
        const tw = document.createElement("div");
        tw.className = "feed-thumb-wrap";
        tw.appendChild(createCoverImg(item));
        const fab = document.createElement("span");
        fab.className = "feed-play-fab";
        fab.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.14v14l11-7-11-7z"/></svg>`;
        tw.appendChild(fab);
        card.appendChild(tw);
        const t = document.createElement("div");
        t.className = "feed-card-title";
        t.textContent = item.title;
        const s = document.createElement("div");
        s.className = "feed-card-sub";
        s.textContent = item.subtitle || headingText;
        card.appendChild(t);
        card.appendChild(s);
        card.addEventListener("click", () => playSearchItem(item));
        row.appendChild(card);
      }
      sec.appendChild(row);
      searchPageContent.appendChild(sec);
    };

    if (searchFilter === "all" || searchFilter === "albums") {
      renderCollectionShelf("Albums", albums);
    }
    if (searchFilter === "all" || searchFilter === "playlists") {
      renderCollectionShelf("Playlists", playlists);
    }
  }

  function buildCompactTrackRow(track) {
    const rowBtn = document.createElement("button");
    rowBtn.type = "button";
    rowBtn.className = "feed-compact-row";

    const thumb = document.createElement("div");
    thumb.className = "feed-compact-thumb";
    thumb.appendChild(createCoverImg({ ...track, video_id: track.id }));
    const playOverlay = document.createElement("span");
    playOverlay.className = "feed-compact-play";
    playOverlay.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.14v14l11-7-11-7z"/></svg>`;
    thumb.appendChild(playOverlay);
    rowBtn.appendChild(thumb);

    const meta = document.createElement("div");
    meta.className = "feed-compact-meta";
    const t = document.createElement("div");
    t.className = "feed-compact-title";
    t.textContent = track.title;
    const s = document.createElement("div");
    s.className = "feed-compact-sub";
    s.textContent = track.artist || "YouTube Music";
    meta.appendChild(t);
    meta.appendChild(s);
    rowBtn.appendChild(meta);

    rowBtn.addEventListener("click", () => {
      if (activeView === "search" && searchPageInput?.value) {
        saveSearchHistory(searchPageInput.value);
      }
      invoke("play_song_with_radio", { track }).catch(() => {});
    });
    rowBtn.addEventListener("contextmenu", (e) => {
      if (typeof openSongContextMenu === "function") {
        openSongContextMenu(e, track);
      }
    });
    return rowBtn;
  }

  const SEARCH_HISTORY_KEY = "velomusic.searchHistory";
  try {
    if (!localStorage.getItem("velomusic.searchHistoryCleaned")) {
      localStorage.removeItem(SEARCH_HISTORY_KEY);
      localStorage.setItem("velomusic.searchHistoryCleaned", "1");
    }
  } catch (_) {}
  const searchBarWrap = document.getElementById("search-page-bar-wrap");
  const searchSuggestionsBox = document.getElementById("search-suggestions-box");
  let suggestTimer = null;
  let suggestSeq = 0;
  let activeSuggestIdx = -1;
  let currentSuggestItems = [];

  function loadSearchHistory() {
    try {
      const raw = localStorage.getItem(SEARCH_HISTORY_KEY);
      const parsed = JSON.parse(raw || "[]");
      return Array.isArray(parsed) ? parsed.filter((s) => typeof s === "string" && s.trim()) : [];
    } catch (_) {
      return [];
    }
  }

  function saveSearchHistory(query) {
    const q = query.trim();
    if (q.length < 2) return;
    const prev = loadSearchHistory().filter((item) => item.toLowerCase() !== q.toLowerCase());
    const next = [q, ...prev].slice(0, 10);
    try {
      localStorage.setItem(SEARCH_HISTORY_KEY, JSON.stringify(next));
    } catch (_) {}
  }

  function removeSearchHistoryItem(query) {
    const next = loadSearchHistory().filter((item) => item.toLowerCase() !== query.toLowerCase());
    try {
      localStorage.setItem(SEARCH_HISTORY_KEY, JSON.stringify(next));
    } catch (_) {}
  }

  function clearAllSearchHistory() {
    try {
      localStorage.removeItem(SEARCH_HISTORY_KEY);
    } catch (_) {}
  }

  function closeSuggestions() {
    if (!searchSuggestionsBox) return;
    searchSuggestionsBox.classList.add("hidden");
    activeSuggestIdx = -1;
    currentSuggestItems = [];
  }

  function highlightSuggestItem(idx) {
    activeSuggestIdx = idx;
    if (!searchSuggestionsBox) return;
    const rows = searchSuggestionsBox.querySelectorAll(".search-suggest-item");
    rows.forEach((r, i) => r.classList.toggle("active", i === idx));
  }

  function renderSuggestionsDropdown(historyMatches, remoteSuggestions, isEmptyQuery) {
    if (!searchSuggestionsBox) return;
    searchSuggestionsBox.innerHTML = "";
    activeSuggestIdx = -1;

    const items = [];
    for (const h of historyMatches) {
      items.push({ text: h, isHistory: true });
    }
    for (const s of remoteSuggestions) {
      if (!items.some((x) => x.text.toLowerCase() === s.toLowerCase())) {
        items.push({ text: s, isHistory: false });
      }
    }
    currentSuggestItems = items;

    if (items.length === 0) {
      closeSuggestions();
      return;
    }

    if (isEmptyQuery && historyMatches.length > 0) {
      const hdr = document.createElement("div");
      hdr.className = "search-suggest-header";
      const lbl = document.createElement("span");
      lbl.textContent = "Recent searches";
      const clr = document.createElement("button");
      clr.type = "button";
      clr.className = "search-suggest-clear-all";
      clr.textContent = "Clear all";
      clr.addEventListener("mousedown", (e) => {
        e.preventDefault();
        clearAllSearchHistory();
        closeSuggestions();
      });
      hdr.appendChild(lbl);
      hdr.appendChild(clr);
      searchSuggestionsBox.appendChild(hdr);
    }

    items.forEach((item, idx) => {
      const row = document.createElement("div");
      row.className = "search-suggest-item";
      row.setAttribute("role", "option");

      const icon = document.createElement("span");
      icon.className = "search-suggest-icon";
      icon.innerHTML = item.isHistory
        ? `<svg width="14" height="14" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.8"/><path d="M12 7v5l3 2" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>`
        : `<svg width="14" height="14" viewBox="0 0 24 24" fill="none"><circle cx="11" cy="11" r="7" stroke="currentColor" stroke-width="1.8"/><path d="M20 20l-3.5-3.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>`;
      row.appendChild(icon);

      const textSpan = document.createElement("span");
      textSpan.className = "search-suggest-text";
      textSpan.textContent = item.text;
      row.appendChild(textSpan);

      if (item.isHistory) {
        const rm = document.createElement("button");
        rm.type = "button";
        rm.className = "search-suggest-remove";
        rm.title = "Remove";
        rm.innerHTML = `<svg width="11" height="11" viewBox="0 0 12 12" fill="none"><path d="M2.5 2.5L9.5 9.5M9.5 2.5L2.5 9.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>`;
        rm.addEventListener("mousedown", (e) => {
          e.preventDefault();
          e.stopPropagation();
          removeSearchHistoryItem(item.text);
          refreshSuggestionsNow(searchPageInput?.value || "");
        });
        row.appendChild(rm);
      }

      row.addEventListener("mouseenter", () => highlightSuggestItem(idx));
      row.addEventListener("mousedown", (e) => {
        e.preventDefault();
        if (searchPageInput) searchPageInput.value = item.text;
        searchPageClear?.classList.remove("hidden");
        closeSuggestions();
        runSearchPage(item.text, { saveHistory: true });
      });

      searchSuggestionsBox.appendChild(row);
    });

    searchSuggestionsBox.classList.remove("hidden");
  }

  async function refreshSuggestionsNow(rawQuery) {
    const q = rawQuery.trim();
    const history = loadSearchHistory();
    if (!q) {
      suggestSeq++;
      renderSuggestionsDropdown(history, [], true);
      return;
    }
    const lower = q.toLowerCase();
    const matchingHistory = history.filter((h) => h.toLowerCase().includes(lower));
    renderSuggestionsDropdown(matchingHistory, [], false);

    const mySuggestSeq = ++suggestSeq;
    try {
      const remote = await invoke("search_suggestions", { query: q });
      if (mySuggestSeq !== suggestSeq) return;
      if ((searchPageInput?.value || "").trim() !== q) return;
      renderSuggestionsDropdown(matchingHistory, Array.isArray(remote) ? remote : [], false);
    } catch (_) {}
  }

  async function runSearchPage(query, { saveHistory = false } = {}) {
    const trimmed = query.trim();
    if (!trimmed) {
      lastSearchResult = null;
      renderBrowseTiles();
      return;
    }
    if (saveHistory) {
      saveSearchHistory(trimmed);
    }
    const seq = ++searchPageSeq;
    searchPageContent.innerHTML = `<div class="home-feed-loading">Searching YouTube Music...</div>`;
    try {
      const res = await invoke("search_ytmusic_all", { query: trimmed });
      if (seq !== searchPageSeq) return;
      lastSearchResult = res;
      renderSearchPageResults(res);
    } catch (_) {
      if (seq === searchPageSeq) {
        searchPageContent.innerHTML = `<div class="home-feed-loading">Search failed. Please try again.</div>`;
      }
    }
  }

  searchPageInput?.addEventListener("focus", () => {
    refreshSuggestionsNow(searchPageInput.value);
  });

  searchPageInput?.addEventListener("input", () => {
    const val = searchPageInput.value;
    searchPageClear?.classList.toggle("hidden", val.trim().length === 0);
    clearTimeout(suggestTimer);
    clearTimeout(searchPageTimer);
    if (!val.trim()) {
      refreshSuggestionsNow("");
      lastSearchResult = null;
      renderBrowseTiles();
      return;
    }
    suggestTimer = setTimeout(() => refreshSuggestionsNow(val), 250);
    searchPageTimer = setTimeout(() => runSearchPage(val), 450);
  });

  searchPageInput?.addEventListener("keydown", (e) => {
    const boxOpen = searchSuggestionsBox && !searchSuggestionsBox.classList.contains("hidden");
    if (e.key === "ArrowDown" && boxOpen && currentSuggestItems.length > 0) {
      e.preventDefault();
      const next = (activeSuggestIdx + 1) % currentSuggestItems.length;
      highlightSuggestItem(next);
    } else if (e.key === "ArrowUp" && boxOpen && currentSuggestItems.length > 0) {
      e.preventDefault();
      const prev =
        activeSuggestIdx <= 0 ? currentSuggestItems.length - 1 : activeSuggestIdx - 1;
      highlightSuggestItem(prev);
    } else if (e.key === "Escape") {
      if (boxOpen) {
        e.preventDefault();
        closeSuggestions();
      }
    } else if (e.key === "Enter") {
      e.preventDefault();
      clearTimeout(suggestTimer);
      clearTimeout(searchPageTimer);
      if (boxOpen && activeSuggestIdx >= 0 && currentSuggestItems[activeSuggestIdx]) {
        const chosen = currentSuggestItems[activeSuggestIdx].text;
        searchPageInput.value = chosen;
        searchPageClear?.classList.remove("hidden");
        closeSuggestions();
        runSearchPage(chosen, { saveHistory: true });
      } else {
        closeSuggestions();
        runSearchPage(searchPageInput.value, { saveHistory: true });
      }
    }
  });

  document.addEventListener("mousedown", (e) => {
    if (searchBarWrap && !searchBarWrap.contains(e.target)) {
      closeSuggestions();
    }
  });

  searchPageClear?.addEventListener("click", () => {
    searchPageInput.value = "";
    searchPageClear.classList.add("hidden");
    lastSearchResult = null;
    renderBrowseTiles();
    refreshSuggestionsNow("");
    searchPageInput.focus();
  });

  for (const pill of searchFilterPills) {
    pill.addEventListener("click", () => {
      for (const p of searchFilterPills) p.classList.toggle("active", p === pill);
      searchFilter = pill.dataset.filter || "all";
      if (lastSearchResult) {
        renderSearchPageResults(lastSearchResult);
      }
    });
  }

