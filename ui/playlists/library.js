  // --- Playlist library overview ---
  let plTab = "all";
  let plFilter = ""; // artist or album picked from their tab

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

  // Four different covers make a mosaic, fewer show the first one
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

  function plCard({ id, name, tracks, pl, cls = "", symbol = "♫" }) {
    const card = plEl("div", `pll-card ${cls}`);
    const open = plEl("button", "pll-open");
    const text = plEl("span", "pll-text");
    text.append(plEl("strong", "", name), plEl("small", "", plCount(tracks.length)));
    open.append(plCover(pl || { tracks }, symbol), text);
    open.addEventListener("click", () => plOpen(id));

    const play = plEl("button", "pll-play", "▶");
    play.setAttribute("aria-label", `Play ${name}`);
    play.disabled = !tracks.length;
    play.addEventListener("click", () => playSavedTrackList(tracks, 0, false));

    const pinned = getPinnedPlaylistIds().includes(id);
    const pin = plEl("button", "pll-pin", pinned ? "Unpin" : "Pin");
    pin.setAttribute("aria-label", `${pinned ? "Unpin" : "Pin"} ${name}`);
    pin.addEventListener("click", () => {
      togglePinPlaylist(id);
      renderPlaylistsUI();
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
    open.append(plCover({ tracks: tracks.slice(0, 1) }, "♫"), text);
    open.addEventListener("click", () => {
      plFilter = name;
      plTab = "songs";
      renderPlaylistsUI();
    });
    card.appendChild(open);
    return card;
  }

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
    for (const [id, label] of [["all", "All"], ["playlists", "Playlists"], ["albums", "Albums"], ["artists", "Artists"], ["songs", "Songs"]]) {
      const b = plEl("button", "", label);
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
        plCard({ id: "__liked__", name: "Liked Songs", tracks: liked, cls: "liked", symbol: "♥" }),
        plCard({ id: "__recent__", name: "Recently Played", tracks: recent, cls: "recent", symbol: "↺" }),
        ...pls.map((pl) => plCard({ id: pl.id, name: pl.name, tracks: pl.tracks, pl }))
      );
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
    playlistsContent.append(tabs, grid);
  }

  // --- Dialogs ---
  function plDialog(title, intro) {
    const dlg = plEl("dialog", "pll-dialog");
    const close = plEl("button", "pll-close", "✕");
    close.setAttribute("aria-label", "Close");
    close.addEventListener("click", () => dlg.close());
    dlg.append(close, plEl("h2", "", title), plEl("p", "", intro));
    dlg.addEventListener("close", () => dlg.remove());
    dlg.addEventListener("keydown", (e) => e.stopPropagation());
    document.body.appendChild(dlg);
    dlg.showModal();
    return dlg;
  }

  function plNewPlaylist() {
    const dlg = plDialog("Create Playlist", "Saved on this computer. No account needed.");
    const input = plEl("input", "settings-input");
    input.maxLength = 48;
    input.placeholder = "My Favorite Tracks";
    input.setAttribute("aria-label", "Playlist name");
    const create = plEl("button", "settings-btn-primary", "Create");
    const submit = async () => {
      const name = input.value.trim();
      if (!name) return input.focus();
      try {
        await invoke("create_playlist", { name, storageKind: "csv" });
      } catch (err) {
        dlg.querySelector("p").textContent = `Couldn't create the playlist: ${err}`;
        return;
      }
      dlg.close();
      await loadAndRenderPlaylists();
    };
    create.addEventListener("click", submit);
    input.addEventListener("keydown", (e) => e.key === "Enter" && submit());
    dlg.append(input, create);
    input.focus();
  }

  // Quoted fields may hold commas, quotes and newlines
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

  function plImport() {
    const dlg = plDialog("Import from Spotify", "Choose a CSV from Exportify, TuneMyMusic or Soundiiz. Each song is matched on YouTube Music.");
    const file = plEl("input");
    file.type = "file";
    file.accept = ".csv";
    file.setAttribute("aria-label", "CSV file");
    const status = dlg.querySelector("p");
    file.addEventListener("change", async () => {
      const chosen = file.files[0];
      if (!chosen) return;
      const wanted = plParseCsv(await chosen.text());
      if (!wanted.length) {
        status.textContent = "No songs found. The file needs a “Track Name” or “Title” column.";
        return;
      }
      file.disabled = true;
      try {
        const pl = await invoke("create_playlist", { name: chosen.name.replace(/\.csv$/i, "").slice(0, 48), storageKind: "csv" });
        let added = 0;
        for (const [i, w] of wanted.entries()) {
          if (!dlg.isConnected) break; // closing the dialog stops the import
          status.textContent = `Matching ${i + 1} of ${wanted.length}: ${w.title}`;
          try {
            const [hit] = await invoke("search_ytmusic", { query: `${w.title} ${w.artist}` });
            if (!hit) continue;
            await invoke("add_track_to_playlist", { playlistId: pl.id, track: { ...hit, source: "youtube" } });
            added++;
          } catch (_) {}
        }
        status.textContent = `Added ${added} of ${wanted.length} songs to “${pl.name}”. Check them, as some matches may be a different version.`;
      } catch (err) {
        status.textContent = `Import failed: ${err}`;
        file.disabled = false;
      }
      await loadAndRenderPlaylists();
    });
    dlg.appendChild(file);
  }

  // Header: "Library" with Import and New Playlist
  (() => {
    const view = document.getElementById("playlists-view");
    view.querySelector(".lib-title").textContent = "Library";
    const importBtn = plEl("button", "settings-btn-ghost", "Import");
    importBtn.addEventListener("click", plImport);
    const newBtn = plEl("button", "settings-btn-ghost", "+ New Playlist");
    newBtn.addEventListener("click", plNewPlaylist);
    view.querySelector(".lib-actions").append(importBtn, newBtn);
  })();
