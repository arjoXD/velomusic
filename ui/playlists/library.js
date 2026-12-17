  // --- Playlist library overview ---
  let plTab = "all";
  let plFilter = "";

  function plEl(tag, cls, text) {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    if (text != null) el.textContent = text;
    if (tag === "button") el.type = "button";
    return el;
  }
  const plCount = (n) => `${n} song${n === 1 ? "" : "s"}`;

  function plOpen(id) {
    activePlaylistId = id;
    playlistFilterText = "";
    renderPlaylistsUI();
  }

  function plCover(pl, symbol) {
    const box = plEl("span", "pll-cover");
    const seen = new Set();
    const tracks = (pl?.tracks || []).filter((t) => t.thumbnail_url && !seen.has(t.thumbnail_url) && seen.add(t.thumbnail_url));
    const picks = pl?.custom_cover ? [{ thumbnail_url: pl.custom_cover }] : tracks.slice(0, tracks.length >= 4 ? 4 : 1);
    if (!picks.length) box.textContent = symbol;
    if (picks.length === 4) box.classList.add("mosaic");
    for (const t of picks) box.appendChild(createCoverImg({ thumbnail_url: t.thumbnail_url, video_id: t.id || null }));
    return box;
  }

  function plCard({ id, name, tracks, pl, cls = "", symbol = "♫", subOverride = "" }) {
    const card = plEl("div", `pll-card ${cls}`);
    const open = plEl("button", "pll-open");
    const text = plEl("span", "pll-text");
    const kindTag = pl?.storage_kind === "ytmusic" ? "YouTube Music · " : pl?.storage_kind === "csv" ? "On this device · " : "";
    const sub = subOverride || `${kindTag}${plCount(tracks.length)}`;
    text.append(plEl("strong", "", name), plEl("small", "", sub));
    open.append(plSleeve(plCover(pl || { tracks }, symbol), tracks), text);
    card.plTracks = tracks;
    open.addEventListener("click", () => plOpen(id));

    const play = plEl("button", "pll-play", "▶");
    play.setAttribute("aria-label", `Play ${name}`);
    play.disabled = !tracks.length;
    play.addEventListener("click", () => playSavedTrackList(tracks, 0, false));

    const pinned = getPinnedPlaylistIds().includes(id);
    const pin = plEl("button", "pll-pin", pinned ? "Unpin" : "Pin");
    pin.setAttribute("aria-label", `${pinned ? "Unpin" : "Pin"} ${name}`);
    pin.addEventListener("click", (e) => {
      e.stopPropagation();
      togglePinPlaylist(id);
      const nowPinned = getPinnedPlaylistIds().includes(id);
      pin.textContent = nowPinned ? "Unpin" : "Pin";
      pin.setAttribute("aria-label", `${nowPinned ? "Unpin" : "Pin"} ${name}`);
    });
    card.append(open, pin, play);
    return card;
  }

  function plGroups(tracks, keyOf) {
    const map = new Map();
    for (const t of tracks) {
      const key = keyOf(t);
      if (!key) continue;
      if (!map.has(key)) map.set(key, []);
      map.get(key).push(t);
    }
    return [...map].sort((a, b) => b[1].length - a[1].length);
  }

  function plGroupCard(name, tracks, round) {
    const card = plEl("div", `pll-card${round ? " round" : ""}`);
    const open = plEl("button", "pll-open");
    const text = plEl("span", "pll-text");
    text.append(plEl("strong", "", name), plEl("small", "", plCount(tracks.length)));
    open.append(plSleeve(plCover({ tracks: tracks.slice(0, 1) }, "♫"), tracks), text);
    card.plTracks = tracks;
    open.addEventListener("click", () => {
      plFilter = name;
      plTab = "songs";
      renderPlaylistsUI();
    });
    card.appendChild(open);
    return card;
  }

  const PL_TABS = [
    ["all", "All", `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><circle cx="8" cy="12" r="4"/><circle cx="16" cy="12" r="4"/></svg>`],
    ["playlists", "Playlists", `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M4 6h12M4 11h12M4 16h8"/></svg>`],
    ["albums", "Albums", `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><rect x="4" y="4" width="16" height="16" rx="2"/><circle cx="12" cy="12" r="3"/></svg>`],
    ["artists", "Artists", `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><circle cx="12" cy="8" r="4"/><path d="M5 20a7 7 0 0 1 14 0"/></svg>`],
    ["songs", "Songs", `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M9 18V5l10-2v13"/><circle cx="6" cy="18" r="3"/></svg>`],
    ["local", "Local", `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><rect x="4" y="4" width="16" height="12" rx="2"/><path d="M8 20h8"/></svg>`],
  ];

  function renderPlaylistLibrary() {
    const liked = userLibraryCache.liked || [];
    const recent = userLibraryCache.recent || [];
    const pls = userLibraryCache.playlists || [];
    const seen = new Set();
    const songs = [...liked, ...pls.flatMap((p) => p.tracks || [])].filter((t) => {
      const key = t.webpage_url || t.id;
      return !seen.has(key) && seen.add(key);
    });

    const tabs = plEl("div", "pll-tabs");
    for (const [id, label, iconSvg] of PL_TABS) {
      const b = plEl("button", "");
      b.innerHTML = `${iconSvg}<span></span>`;
      b.lastChild.textContent = label;
      b.setAttribute("aria-pressed", String(plTab === id));
      b.addEventListener("click", () => {
        plTab = id;
        plFilter = "";
        renderPlaylistsUI();
      });
      tabs.appendChild(b);
    }

    const grid = plEl("div", "pll-grid");
    if (plTab === "all" || plTab === "playlists") {
      grid.append(
        plCard({ id: "__recent__", name: "Recently Played", tracks: recent, cls: "recent", symbol: "↺" }),
        plCard({ id: "__liked__", name: "Liked Music", tracks: liked, cls: "liked", symbol: "👍", subOverride: `Auto playlist · ${plCount(liked.length)}` }),
        ...pls.map((pl) => plCard({ id: pl.id, name: pl.name, tracks: pl.tracks, pl }))
      );
    }
    if (plTab === "local") {
      const localPls = pls.filter((p) => p.storage_kind !== "ytmusic");
      grid.append(...localPls.map((pl) => plCard({ id: pl.id, name: pl.name, tracks: pl.tracks, pl })));
    }
    if (plTab === "albums") {
      grid.append(...plGroups(songs, (t) => t.album).map(([name, list]) => plGroupCard(name, list)));
    }
    if (plTab === "all" || plTab === "artists") {
      grid.append(...plGroups(songs, (t) => t.artist).map(([name, list]) => plGroupCard(name, list, true)));
    }
    if (plTab === "songs") {
      const list = plFilter ? songs.filter((t) => t.artist === plFilter || t.album === plFilter) : songs;
      if (plFilter) grid.appendChild(plEl("h2", "pll-heading", plFilter));
      grid.classList.add("songs");
      list.forEach((t, i) => {
        const row = plEl("button", "pll-song");
        const text = plEl("span", "pll-text");
        text.append(plEl("strong", "", t.title), plEl("small", "", t.artist));
        row.append(plCover({ tracks: [t] }, "♫"), text, plEl("small", "", t.duration_ms ? formatSecs(t.duration_ms / 1000) : ""));
        row.addEventListener("click", () => playSavedTrackList(list, i, false));
        row.addEventListener("contextmenu", (e) => openSongContextMenu(e, t));
        grid.appendChild(row);
      });
    }
    if (!grid.children.length) grid.appendChild(plEl("p", "pll-empty", "Nothing here yet. Like songs or add them to a playlist."));
    [...grid.children].forEach((el, i) => el.style.setProperty("--i", Math.min(i, 14)));
    playlistsContent.append(tabs, grid);
  }

  // --- Dialogs ---
  function plDialog(title, intro, badgeText = "", iconHtml = "") {
    const dlg = plEl("dialog", "pll-dialog");
    const head = plEl("div", "pll-dlg-head");
    const tw = plEl("div", "pll-dlg-title-wrap");
    if (iconHtml) {
      const ic = plEl("span");
      ic.innerHTML = iconHtml;
      tw.appendChild(ic);
    }
    tw.appendChild(plEl("h2", "", title));
    if (badgeText) tw.appendChild(plEl("span", "pll-exp-badge", badgeText));
    const close = plEl("button", "pll-close", "✕");
    close.setAttribute("aria-label", "Close");
    close.addEventListener("click", () => dlg.close());
    head.append(tw, close);

    const p = plEl("p", "pll-dlg-intro", intro);
    dlg.append(head, p);
    dlg.addEventListener("close", () => dlg.remove());
    dlg.addEventListener("keydown", (e) => e.stopPropagation());
    dlg.addEventListener("click", (e) => {
      const r = dlg.getBoundingClientRect();
      if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) {
        dlg.close();
      }
    });
    document.body.appendChild(dlg);
    dlg.showModal();
    return dlg;
  }

  function plNewPlaylist() {
    const dlg = plDialog("Create Playlist", "Create a new playlist to organize your songs.");
    const input = plEl("input", "pll-pill-input");
    input.maxLength = 48;
    input.placeholder = "My Favorite Tracks";
    input.setAttribute("aria-label", "Playlist name");

    let storageKind = "ytmusic";
    const radioList = plEl("div", "pll-radio-list");
    const opts = [
      { kind: "ytmusic", title: "YouTube Music", sub: "On your account, wherever you sign in" },
      { kind: "csv", title: "This device", sub: "No account needed, it stays on this computer" },
    ];
    const cards = [];
    for (const opt of opts) {
      const card = plEl("button", `pll-radio-card${opt.kind === storageKind ? " active" : ""}`);
      const dot = plEl("span", "pll-radio-dot");
      const meta = plEl("span", "pll-radio-meta");
      meta.append(plEl("strong", "", opt.title), plEl("span", "", opt.sub));
      card.append(dot, meta);
      card.addEventListener("click", () => {
        storageKind = opt.kind;
        for (const c of cards) c.classList.toggle("active", c === card);
      });
      cards.push(card);
      radioList.appendChild(card);
    }

    const footer = plEl("div", "pll-dlg-footer");
    const cancel = plEl("button", "pll-btn-ghost", "Cancel");
    cancel.addEventListener("click", () => dlg.close());
    const create = plEl("button", "pll-btn-green", "Create");
    const submit = async () => {
      const name = input.value.trim();
      if (!name) return input.focus();
      create.disabled = true;
      try {
        await invoke("create_playlist", { name, storageKind });
        dlg.close();
        await loadAndRenderPlaylists();
      } catch (err) {
        dlg.querySelector(".pll-dlg-intro").textContent = `Couldn't create the playlist: ${err}`;
        create.disabled = false;
      }
    };
    create.addEventListener("click", submit);
    input.addEventListener("keydown", (e) => e.key === "Enter" && submit());
    footer.append(cancel, create);
    dlg.append(input, radioList, footer);
    input.focus();
  }

  function plParseCsv(text) {
    const rows = [[""]];
    let quoted = false;
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      const row = rows[rows.length - 1];
      if (quoted) {
        if (c !== '"') row[row.length - 1] += c;
        else if (text[i + 1] === '"') row[row.length - 1] += text[i++];
        else quoted = false;
      } else if (c === '"') quoted = true;
      else if (c === ",") row.push("");
      else if (c === "\n") rows.push([""]);
      else if (c !== "\r") row[row.length - 1] += c;
    }
    const head = rows.shift().map((h) => h.replace(/^\uFEFF/, "").trim().toLowerCase());
    const col = (...names) => head.findIndex((h) => names.includes(h));
    const title = col("track name", "title", "name", "song");
    const artist = col("artist name(s)", "artist name", "artist");
    if (title < 0) return [];
    return rows.filter((r) => r[title]).map((r) => ({ title: r[title], artist: r[artist] || "" }));
  }

  async function importMatchedTracks(dlg, statusEl, playlistName, wanted) {
    const pl = await invoke("create_playlist", { name: playlistName.slice(0, 48), storageKind: "csv" });
    let added = 0;
    for (const [i, w] of wanted.entries()) {
      if (!dlg.isConnected) break;
      statusEl.textContent = `Matching ${i + 1} of ${wanted.length}: ${w.title}`;
      try {
        const [hit] = await invoke("search_ytmusic", { query: `${w.title} ${w.artist}` });
        if (!hit) continue;
        await invoke("add_track_to_playlist", { playlistId: pl.id, track: { ...hit, source: "youtube" } });
        added++;
      } catch (_) {}
    }
    statusEl.textContent = `Added ${added} of ${wanted.length} songs to “${pl.name}”.`;
    await loadAndRenderPlaylists();
  }

  function plImport() {
    const spotifySvg = `<svg width="20" height="20" viewBox="0 0 24 24" fill="#1db954"><circle cx="12" cy="12" r="10"/><path d="M7.5 9.8c3.2-.9 6.8-.6 9.6.8M8.2 13c2.6-.7 5.5-.5 7.8.7M8.9 16c2-.5 4.2-.3 6 .5" stroke="#08140b" stroke-width="1.6" stroke-linecap="round" fill="none"/></svg>`;
    const dlg = plDialog(
      "Import from Spotify",
      "Match tracks from Spotify onto YouTube Music locally on your computer.",
      "",
      spotifySvg
    );

    let importTab = "link";
    const segBar = plEl("div", "pll-import-tabs");
    const body = plEl("div", "pll-import-body");
    const status = plEl("div", "pll-import-status");
    const progWrap = plEl("div", "pll-import-prog hidden");
    const progFill = plEl("div", "pll-import-prog-fill");
    progWrap.appendChild(progFill);

    const runImport = async (playlistName, wanted, disableEl) => {
      if (disableEl) disableEl.disabled = true;
      progWrap.classList.remove("hidden");
      progFill.style.width = "0%";
      const pl = await invoke("create_playlist", { name: playlistName.slice(0, 48), storageKind: "csv" });
      let added = 0;
      for (const [i, w] of wanted.entries()) {
        if (!dlg.isConnected) break;
        status.textContent = `Matching ${i + 1} / ${wanted.length}: ${w.title}`;
        progFill.style.width = `${Math.round(((i + 1) / wanted.length) * 100)}%`;
        try {
          const [hit] = await invoke("search_ytmusic", { query: `${w.title} ${w.artist}` });
          if (!hit) continue;
          await invoke("add_track_to_playlist", { playlistId: pl.id, track: { ...hit, source: "youtube" } });
          added++;
        } catch (_) {}
      }
      status.textContent = `Imported ${added} of ${wanted.length} songs into “${pl.name}”.`;
      if (disableEl) disableEl.disabled = false;
      await loadAndRenderPlaylists();
    };

    const renderTab = () => {
      body.textContent = "";
      for (const b of segBar.children) {
        b.setAttribute("aria-pressed", String(b.dataset.tab === importTab));
      }
      if (importTab === "link") {
        const desc = plEl("p", "pll-import-card-desc", "Paste any public Spotify playlist or album link.");
        const row = plEl("div", "pll-import-row");
        const urlInput = plEl("input", "pll-pill-input");
        urlInput.placeholder = "https://open.spotify.com/playlist/...";
        const contBtn = plEl("button", "pll-btn-green", "Import");
        contBtn.addEventListener("click", async () => {
          const url = urlInput.value.trim();
          if (!url) return urlInput.focus();
          contBtn.disabled = true;
          status.textContent = "Reading Spotify playlist...";
          try {
            const res = await invoke("fetch_spotify_playlist_tracks", { url });
            await runImport(res.name || "Spotify Import", res.tracks || [], contBtn);
          } catch (err) {
            status.textContent = String(err);
            contBtn.disabled = false;
          }
        });
        row.append(urlInput, contBtn);
        body.append(desc, row);
      } else if (importTab === "csv") {
        const desc = plEl("p", "pll-import-card-desc", "Drop or pick a CSV exported from Exportify, TuneMyMusic, or Soundiiz.");
        const fileInput = plEl("input");
        fileInput.type = "file";
        fileInput.accept = ".csv";
        fileInput.hidden = true;
        const dropZone = plEl("button", "pll-dropzone");
        dropZone.innerHTML = `<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M12 16V4m0 0l-4 4m4-4l4 4"/><path d="M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/></svg><span>Choose a .csv file</span>`;
        dropZone.addEventListener("click", () => fileInput.click());
        fileInput.addEventListener("change", async () => {
          const chosen = fileInput.files[0];
          if (!chosen) return;
          const wanted = plParseCsv(await chosen.text());
          if (!wanted.length) {
            status.textContent = "No songs found. The CSV needs a “Track Name” or “Title” column.";
            return;
          }
          try {
            await runImport(chosen.name.replace(/\.csv$/i, ""), wanted, dropZone);
          } catch (err) {
            status.textContent = `Import failed: ${err}`;
            dropZone.disabled = false;
          }
        });
        body.append(desc, dropZone, fileInput);
      } else {
        const desc = plEl("p", "pll-import-card-desc", "Request your full Spotify account data archive (including Liked Songs), then import the CSVs here.");
        const reqBtn = plEl("button", "pll-btn-ghost", "Open Spotify Privacy Page");
        reqBtn.addEventListener("click", () => {
          invoke("open_external_url", { url: "https://www.spotify.com/account/privacy/" }).catch(() => {});
        });
        body.append(desc, reqBtn);
      }
    };

    for (const [id, label] of [["link", "Spotify Link"], ["csv", "CSV File"], ["data", "Account Data"]]) {
      const b = plEl("button", "", label);
      b.dataset.tab = id;
      b.addEventListener("click", () => {
        importTab = id;
        renderTab();
      });
      segBar.appendChild(b);
    }

    renderTab();
    dlg.append(segBar, body, progWrap, status);
  }

  // Header: "Library" with Import and + New Playlist
  (() => {
    const view = document.getElementById("playlists-view");
    view.querySelector(".lib-title").textContent = "Library";
    const importBtn = plEl("button", "pll-header-btn");
    importBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><circle cx="12" cy="12" r="9"/><path d="M8 10.5c2.5-.7 5.5-.5 8 .6M8.5 13.5c2-.5 4.5-.4 6.5.5"/></svg><span>Import</span>`;
    importBtn.addEventListener("click", plImport);
    const newBtn = plEl("button", "pll-header-btn", "+ New Playlist");
    newBtn.addEventListener("click", plNewPlaylist);
    view.querySelector(".lib-actions").append(importBtn, newBtn);
  })();

  // --- Limusic-Style Playlist Suggestions Pill ---
  let plSuggestOpen = false;
  const plSuggestCache = new Map();

  function renderPlaylistSuggestionsPill(plObj) {
    if (!plObj || !playlistsContent) return;
    const wrap = plEl("div", "pll-suggest-wrap");

    const panel = plEl("div", "pll-suggest-panel");
    if (!plSuggestOpen) panel.classList.add("hidden");

    const pill = plEl("button", "pll-suggest-pill");
    const thumbs = plEl("span", "pll-suggest-thumbs");
    const previewTracks = (plObj.tracks || []).filter((t) => t.thumbnail_url).slice(0, 2);
    if (previewTracks.length) {
      for (const t of previewTracks) {
        const img = document.createElement("img");
        img.alt = "";
        img.src = t.thumbnail_url;
        thumbs.appendChild(img);
      }
    } else {
      thumbs.appendChild(plEl("span", "", "♫"));
    }
    const label = plEl("span", "", "Suggestions");
    const chev = plEl("span", "", plSuggestOpen ? "⌄" : "⌃");
    pill.append(thumbs, label, chev);

    const loadSuggestions = async () => {
      panel.textContent = "";
      const head = plEl("div", "pll-suggest-head");
      head.append(plEl("span", "", "Recommended for this playlist"));
      const refreshBtn = plEl("button", "pll-suggest-add", "↻");
      refreshBtn.title = "Refresh suggestions";
      refreshBtn.addEventListener("click", async () => {
        plSuggestCache.delete(plObj.id);
        await loadSuggestions();
      });
      head.appendChild(refreshBtn);
      panel.appendChild(head);

      let list = plSuggestCache.get(plObj.id);
      if (!list) {
        const loading = plEl("p", "pll-empty", "Finding songs...");
        panel.appendChild(loading);
        const seed = plObj.tracks?.[0]
          ? `${plObj.tracks[0].artist} ${plObj.tracks[0].title}`
          : plObj.name;
        try {
          const hits = await invoke("search_ytmusic", { query: seed });
          const existing = new Set((plObj.tracks || []).map((t) => t.webpage_url || t.id));
          list = (Array.isArray(hits) ? hits : [])
            .filter((h) => !existing.has(h.webpage_url) && !existing.has(h.id))
            .slice(0, 6);
          plSuggestCache.set(plObj.id, list);
        } catch (_) {
          list = [];
        }
        loading.remove();
      }

      if (!list.length) {
        panel.appendChild(plEl("p", "pll-empty", "No suggestions found."));
        return;
      }

      for (const hit of list) {
        const row = plEl("div", "pll-suggest-row");
        const text = plEl("span", "pll-text");
        text.append(plEl("strong", "", hit.title), plEl("small", "", hit.artist || "YouTube Music"));
        const addBtn = plEl("button", "pll-suggest-add", "+ Add");
        addBtn.addEventListener("click", async () => {
          addBtn.disabled = true;
          addBtn.textContent = "Added";
          try {
            await invoke("add_track_to_playlist", {
              playlistId: plObj.id,
              track: { ...hit, source: "youtube" },
            });
            await refreshUserLibraryCache();
            renderPlaylistsUI();
          } catch (_) {
            addBtn.disabled = false;
            addBtn.textContent = "+ Add";
          }
        });
        row.append(plCover({ tracks: [hit] }, "♫"), text, addBtn);
        panel.appendChild(row);
      }
    };

    if (plSuggestOpen) {
      loadSuggestions();
    }

    pill.addEventListener("click", () => {
      plSuggestOpen = !plSuggestOpen;
      panel.classList.toggle("hidden", !plSuggestOpen);
      chev.textContent = plSuggestOpen ? "⌄" : "⌃";
      if (plSuggestOpen) loadSuggestions();
    });

    wrap.append(panel, pill);
    playlistsContent.appendChild(wrap);
  }

  // --- Record shelf: sleeves, vinyl and motion ---
  function plSleeve(cover, tracks) {
    const sleeve = plEl("span", "pll-sleeve");
    const disc = plEl("span", "pll-disc");
    const art = tracks.find((t) => t.thumbnail_url)?.thumbnail_url;
    if (art) disc.style.setProperty("--label", `url(${JSON.stringify(art)})`);
    sleeve.append(disc, cover);
    return sleeve;
  }

  playlistsContent.addEventListener("pointermove", (e) => {
    const sleeve = e.target.closest(".pll-card")?.querySelector(".pll-sleeve");
    if (!sleeve) return;
    const box = sleeve.getBoundingClientRect();
    sleeve.style.setProperty("--ry", `${((e.clientX - box.left) / box.width - 0.5) * 14}deg`);
    sleeve.style.setProperty("--rx", `${(0.5 - (e.clientY - box.top) / box.height) * 14}deg`);
  });
  playlistsContent.addEventListener("pointerout", (e) => {
    const card = e.target.closest(".pll-card");
    if (!card || card.contains(e.relatedTarget)) return;
    const sleeve = card.querySelector(".pll-sleeve");
    sleeve?.style.removeProperty("--rx");
    sleeve?.style.removeProperty("--ry");
  });

  setInterval(() => {
    const cur = state.currentItem;
    for (const card of playlistsContent.querySelectorAll(".pll-card")) {
      const has = Boolean(cur) && card.plTracks?.some((t) => t.title === cur.title && t.artist === cur.artist);
      card.classList.toggle("current", has);
      card.classList.toggle("playing", has && state.status === "Playing");
    }
  }, 500);
