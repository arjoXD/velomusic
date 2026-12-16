  // --- Playlists (Reworked), Likes, Recent & Song Context Menu ---
  let userLibraryCache = (() => {
    try {
      const raw = localStorage.getItem("velomusic.cachedLibrary");
      if (raw) {
        const parsed = JSON.parse(raw);
        if (parsed && typeof parsed === "object") {
          return {
            liked: Array.isArray(parsed.liked) ? parsed.liked : [],
            recent: Array.isArray(parsed.recent) ? parsed.recent : [],
            playlists: Array.isArray(parsed.playlists) ? parsed.playlists : [],
          };
        }
      }
    } catch (_) {}
    return { liked: [], recent: [], playlists: [] };
  })();
  let activePlaylistId = null;
  let playlistFilterText = "";
  let activeAlbumData = null;
  const albumTracksCache = new Map();
  let albumSeq = 0;

  async function openAlbumPage(item) {
    if (!item || !item.webpage_url) return;
    const isPlaylist =
      item.kind === "playlist" ||
      item.webpage_url.includes("list=") ||
      item.webpage_url.includes("browse/VL");
    activeAlbumData = {
      kindLabel: isPlaylist ? "PLAYLIST" : "ALBUM",
      title: item.title || (isPlaylist ? "Playlist" : "Album"),
      subtitle: item.subtitle || "YouTube Music",
      thumbnail_url: item.thumbnail_url || null,
      webpage_url: item.webpage_url,
      tracks: albumTracksCache.get(item.webpage_url) || null,
    };
    playlistFilterText = "";
    switchView("album");
    renderPlaylistsUI();

    if (activeAlbumData.tracks) return;
    const seq = ++albumSeq;
    try {
      const tracks = await invoke("get_album_tracks", { url: item.webpage_url });
      if (seq !== albumSeq || !activeAlbumData || activeAlbumData.webpage_url !== item.webpage_url) {
        return;
      }
      const list = Array.isArray(tracks) ? tracks : [];
      albumTracksCache.set(item.webpage_url, list);
      activeAlbumData.tracks = list;
      renderPlaylistsUI();
    } catch (_) {
      if (seq === albumSeq && activeAlbumData) {
        activeAlbumData.tracks = [];
        renderPlaylistsUI();
      }
    }
  }

  const playlistsContent = document.getElementById("playlists-content");
  const playlistNewInput = document.getElementById("playlist-new-input");
  const playlistCreateBtn = document.getElementById("playlist-create-btn");
  const btnLikeTrack = document.getElementById("btn-like-track");
  const btnAddToPlaylist = document.getElementById("btn-add-to-playlist");
  const playlistPickerPopover = document.getElementById("playlist-picker-popover");
  const songContextMenu = document.getElementById("song-context-menu");

  function currentQueueItemToSavedTrack(item) {
    if (!item) return null;
    const url =
      (typeof item.source === "string" ? item.source : item.source?.value || item.source?.OnlineUrl || item.source?.url) ||
      "";
    const vid = extractVideoIdFromSource(item) || url;
    return {
      id: vid || item.title || "unknown",
      title: item.title || "Unknown Title",
      artist: item.artist || "Unknown Artist",
      album: item.album || null,
      duration_ms: item.duration_ms || 0,
      thumbnail_url: item.thumbnail_url || null,
      webpage_url: url || (vid ? `https://music.youtube.com/watch?v=${vid}` : ""),
      source: "youtube",
    };
  }

  function isCurrentTrackLiked() {
    const cur = currentQueueItemToSavedTrack(state.currentItem);
    if (!cur) return false;
    return userLibraryCache.liked.some(
      (t) =>
        (cur.webpage_url && t.webpage_url === cur.webpage_url) ||
        (cur.id && t.id === cur.id),
    );
  }

  function syncLikeButton() {
    if (!btnLikeTrack) return;
    const liked = isCurrentTrackLiked();
    btnLikeTrack.classList.toggle("liked", liked);
    btnLikeTrack.title = liked ? "Remove from Liked Songs" : "Like Song";
  }

  const PINNED_PLS_KEY = "velomusic.pinnedPlaylists";
  const sidebarPinnedContainer = document.getElementById("sidebar-pinned-playlists");

  function getPinnedPlaylistIds() {
    try {
      const arr = JSON.parse(localStorage.getItem(PINNED_PLS_KEY) || "[]");
      return Array.isArray(arr) ? arr : [];
    } catch (_) {
      return [];
    }
  }

  function togglePinPlaylist(id) {
    if (!id) return;
    const cur = getPinnedPlaylistIds();
    const next = cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id];
    localStorage.setItem(PINNED_PLS_KEY, JSON.stringify(next));
    renderSidebarPinnedPlaylists();
  }

  function resolvePlaylistById(id) {
    if (id === "__liked__") {
      return { id, name: "Liked Songs", smartClass: "smart-liked", symbol: "♥", tracks: userLibraryCache.liked || [] };
    }
    if (id === "__recent__") {
      return { id, name: "Recently Played", smartClass: "smart-recent", symbol: "⏱", tracks: userLibraryCache.recent || [] };
    }
    const pl = (userLibraryCache.playlists || []).find((p) => p.id === id);
    if (!pl) return null;
    return {
      id: pl.id,
      name: pl.name,
      cover: pl.custom_cover || pl.tracks[0]?.thumbnail_url || null,
      videoId: pl.tracks[0]?.id || null,
      tracks: pl.tracks || [],
    };
  }

  function renderSidebarPinnedPlaylists() {
    if (!sidebarPinnedContainer) return;
    sidebarPinnedContainer.innerHTML = "";
    const pinnedIds = getPinnedPlaylistIds();
    const items = pinnedIds.map(resolvePlaylistById).filter(Boolean);
    if (items.length === 0) return;

    const lbl = document.createElement("div");
    lbl.className = "sidebar-pinned-label";
    lbl.textContent = "PINNED";
    sidebarPinnedContainer.appendChild(lbl);

    for (const item of items) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "sidebar-pinned-item";
      btn.title = `${item.name} (Click: open, Double-click: play)`;

      const thumb = document.createElement("div");
      thumb.className = `sidebar-pinned-thumb${item.smartClass ? ` ${item.smartClass}` : ""}`;
      if (item.smartClass) {
        thumb.textContent = item.symbol;
      } else if (item.cover) {
        thumb.appendChild(createCoverImg({ thumbnail_url: item.cover, video_id: item.videoId }));
      } else {
        thumb.textContent = "♫";
      }
      const nameSpan = document.createElement("span");
      nameSpan.textContent = item.name;
      btn.appendChild(thumb);
      btn.appendChild(nameSpan);

      btn.addEventListener("click", () => {
        activeAlbumData = null;
        playlistFilterText = "";
        switchView("playlists", { pushHistory: false });
        activePlaylistId = item.id;
        renderPlaylistsUI();
      });

      btn.addEventListener("dblclick", (e) => {
        e.preventDefault();
        if (item.tracks.length > 0) {
          playSavedTrackList(item.tracks, 0, false);
        }
      });

      sidebarPinnedContainer.appendChild(btn);
    }
  }

  async function refreshUserLibraryCache() {
    try {
      const store = await invoke("get_user_library");
      if (store) {
        userLibraryCache = store;
        try {
          localStorage.setItem("velomusic.cachedLibrary", JSON.stringify(store));
        } catch (_) {}
      }
      syncLikeButton();
      renderSidebarPinnedPlaylists();
    } catch (_) {}
  }

  btnLikeTrack?.addEventListener("click", async (e) => {
    e.stopPropagation();
    const track = currentQueueItemToSavedTrack(state.currentItem);
    if (!track || !track.webpage_url) return;
    try {
      await invoke("toggle_like_track", { track });
      await refreshUserLibraryCache();
      if (activeView === "playlists") renderPlaylistsUI();
    } catch (_) {}
  });

  btnAddToPlaylist?.addEventListener("click", async (e) => {
    e.stopPropagation();
    if (!playlistPickerPopover) return;
    const isOpen = !playlistPickerPopover.classList.contains("hidden");
    if (isOpen) {
      playlistPickerPopover.classList.add("hidden");
      return;
    }
    await refreshUserLibraryCache();
    const track = currentQueueItemToSavedTrack(state.currentItem);
    if (!track || !track.webpage_url) return;
    playlistPickerPopover.innerHTML = "";
    if (userLibraryCache.playlists.length === 0) {
      const msg = document.createElement("button");
      msg.type = "button";
      msg.className = "playlist-picker-item";
      msg.textContent = "+ Create a playlist first";
      msg.addEventListener("click", () => {
        playlistPickerPopover.classList.add("hidden");
        switchView("playlists");
      });
      playlistPickerPopover.appendChild(msg);
    } else {
      for (const pl of userLibraryCache.playlists) {
        const b = document.createElement("button");
        b.type = "button";
        b.className = "playlist-picker-item";
        b.textContent = `Add to "${pl.name}"`;
        b.addEventListener("click", async () => {
          playlistPickerPopover.classList.add("hidden");
          await invoke("add_track_to_playlist", { playlistId: pl.id, track }).catch(() => {});
          await refreshUserLibraryCache();
          if (activeView === "playlists") renderPlaylistsUI();
        });
        playlistPickerPopover.appendChild(b);
      }
    }
    playlistPickerPopover.classList.remove("hidden");
  });

  document.addEventListener("click", (e) => {
    if (
      playlistPickerPopover &&
      !playlistPickerPopover.classList.contains("hidden") &&
      !playlistPickerPopover.contains(e.target) &&
      e.target !== btnAddToPlaylist
    ) {
      playlistPickerPopover.classList.add("hidden");
    }
  });

  function playSavedTrackList(tracks, startIdx = 0, shuffleFirst = false) {
    if (!Array.isArray(tracks) || tracks.length === 0) return;
    let list = tracks.slice();
    if (shuffleFirst && list.length > 1) {
      for (let i = list.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [list[i], list[j]] = [list[j], list[i]];
      }
      startIdx = 0;
    }
    invoke("play_online_tracks", { tracks: list, startIndex: startIdx }).catch(() => {});
  }

  function renderSavedTracksList(container, tracks, { onRemove } = {}) {
    if (!container) return;
    container.innerHTML = "";
    if (!tracks || tracks.length === 0) {
      container.innerHTML = `<div class="home-feed-loading">No tracks here yet.</div>`;
      return;
    }

    const bar = document.createElement("div");
    bar.className = "lib-play-bar";
    const playAll = document.createElement("button");
    playAll.type = "button";
    playAll.className = "settings-btn-primary";
    playAll.textContent = "Play All";
    playAll.addEventListener("click", () => playSavedTrackList(tracks, 0, false));
    const shufBtn = document.createElement("button");
    shufBtn.type = "button";
    shufBtn.className = "settings-btn-ghost";
    shufBtn.textContent = "Shuffle";
    shufBtn.addEventListener("click", () => playSavedTrackList(tracks, 0, true));
    bar.appendChild(playAll);
    bar.appendChild(shufBtn);
    container.appendChild(bar);

    const listEl = document.createElement("div");
    listEl.className = "lib-track-list";
    tracks.forEach((tr, idx) => {
      const row = document.createElement("div");
      row.className = "lib-track-row";

      const num = document.createElement("span");
      num.className = "lib-track-num";
      num.textContent = String(idx + 1);
      row.appendChild(num);

      const thumb = document.createElement("div");
      thumb.className = "lib-track-thumb";
      thumb.appendChild(createCoverImg({ ...tr, video_id: tr.id }));
      row.appendChild(thumb);

      const meta = document.createElement("div");
      meta.className = "lib-track-meta";
      const t = document.createElement("div");
      t.className = "lib-track-title";
      t.textContent = tr.title;
      const a = document.createElement("div");
      a.className = "lib-track-artist";
      a.textContent = tr.artist;
      meta.appendChild(t);
      meta.appendChild(a);
      row.appendChild(meta);

      if (tr.duration_ms > 0) {
        const dur = document.createElement("span");
        dur.className = "lib-track-dur";
        dur.textContent = formatSecs(tr.duration_ms / 1000);
        row.appendChild(dur);
      }

      if (onRemove) {
        const rm = document.createElement("button");
        rm.type = "button";
        rm.className = "lib-row-rm";
        rm.title = "Remove";
        rm.innerHTML = `<svg width="12" height="12" viewBox="0 0 12 12" fill="none"><path d="M2.5 2.5L9.5 9.5M9.5 2.5L2.5 9.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>`;
        rm.addEventListener("click", (e) => {
          e.stopPropagation();
          onRemove(tr);
        });
        row.appendChild(rm);
      }

      row.addEventListener("click", () => playSavedTrackList(tracks, idx, false));
      row.addEventListener("contextmenu", (e) => {
        if (typeof openSongContextMenu === "function") {
          openSongContextMenu(e, tr);
        }
      });
      listEl.appendChild(row);
    });
    container.appendChild(listEl);
  }

  function normalizeSavedTrack(raw) {
    if (!raw) return null;
    const vid = raw.id || raw.video_id || "";
    const url =
      raw.webpage_url ||
      (vid ? `https://music.youtube.com/watch?v=${vid}` : "");
    if (!url) return null;
    return {
      id: vid || url,
      title: raw.title || "Unknown Title",
      artist: raw.artist || raw.subtitle || "Unknown Artist",
      album: raw.album || null,
      duration_ms: raw.duration_ms || 0,
      thumbnail_url: raw.thumbnail_url || null,
      webpage_url: url,
      source: raw.source || "youtube",
    };
  }

  function closeSongContextMenu() {
    songContextMenu?.classList.add("hidden");
  }

  function openSongContextMenu(e, rawTrack) {
    e.preventDefault();
    e.stopPropagation();
    const track = normalizeSavedTrack(rawTrack);
    if (!track || !songContextMenu) return;

    songContextMenu.innerHTML = "";
    const hdr = document.createElement("div");
    hdr.className = "ctx-header";
    hdr.textContent = `${track.title} — ${track.artist}`;
    songContextMenu.appendChild(hdr);

    const addCtxItem = (label, onClick) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "ctx-item";
      btn.textContent = label;
      btn.addEventListener("click", () => {
        closeSongContextMenu();
        onClick();
      });
      songContextMenu.appendChild(btn);
    };

    addCtxItem("Play Now", () => {
      invoke("play_song_with_radio", { track }).catch(() => {});
    });

    addCtxItem("Start Radio", () => {
      invoke("play_song_with_radio", { track }).catch(() => {});
    });

    addCtxItem("Add to Queue", () => {
      invoke("enqueue_track", { track }).catch(() => {});
    });

    const liked = userLibraryCache.liked.some(
      (t) => t.webpage_url === track.webpage_url || t.id === track.id,
    );
    addCtxItem(liked ? "Remove from Liked Songs" : "Add to Liked Songs", async () => {
      await invoke("toggle_like_track", { track }).catch(() => {});
      await refreshUserLibraryCache();
      if (activeView === "playlists") renderPlaylistsUI();
    });

    if (userLibraryCache.playlists.length > 0) {
      const div = document.createElement("div");
      div.className = "ctx-divider";
      songContextMenu.appendChild(div);
      for (const pl of userLibraryCache.playlists.slice(0, 6)) {
        addCtxItem(`+ Add to "${pl.name}"`, async () => {
          await invoke("add_track_to_playlist", { playlistId: pl.id, track }).catch(() => {});
          await refreshUserLibraryCache();
          if (activeView === "playlists") renderPlaylistsUI();
        });
      }
    }

    const div2 = document.createElement("div");
    div2.className = "ctx-divider";
    songContextMenu.appendChild(div2);
    if (track.artist && track.artist !== "Unknown Artist") {
      addCtxItem(`Search "${track.artist}"`, () => {
        switchView("search");
        if (searchPageInput) searchPageInput.value = track.artist;
        runSearchPage(track.artist, { saveHistory: true });
      });
    }
    addCtxItem("Open Lyrics Panel", () => {
      if (typeof openSideLyrics === "function") openSideLyrics();
    });
    addCtxItem("Copy Song Link", () => {
      navigator.clipboard?.writeText(track.webpage_url).catch(() => {});
    });

    const x = Math.min(window.innerWidth - 230, e.clientX);
    const y = Math.min(window.innerHeight - 260, e.clientY);
    songContextMenu.style.left = `${Math.max(8, x)}px`;
    songContextMenu.style.top = `${Math.max(8, y)}px`;
    songContextMenu.classList.remove("hidden");
  }

  document.addEventListener("click", () => closeSongContextMenu());
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") closeSongContextMenu();
  });

  function renderPlaylistsUI() {
    if (!playlistsContent) return;
    const isDetail = Boolean(activeAlbumData || activePlaylistId);
    playlistsView?.classList.toggle("in-detail", isDetail);
    const libHeader = playlistsView?.querySelector(".lib-header");
    if (libHeader) {
      libHeader.classList.toggle("hidden", isDetail);
    }
    playlistsContent.innerHTML = "";
    const pls = userLibraryCache.playlists || [];

    const renderLimusicDetail = ({
      kindLabel,
      deviceBadge,
      title,
      subtitle,
      tracks,
      isLoading = false,
      smartClass = "",
      fallbackCover = null,
      albumFallback = null,
      onBack,
      onRemove = null,
      plObj = null,
    }) => {
      const totalSecs = tracks.reduce((acc, t) => acc + (t.duration_ms || 0) / 1000, 0);
      const totalMins = Math.round(totalSecs / 60);
      const hours = Math.floor(totalMins / 60);
      const mins = totalMins % 60;
      const durText =
        totalMins > 0
          ? hours > 0
            ? ` • ${hours} hour${hours > 1 ? "s" : ""}, ${mins} min`
            : ` • ${mins} min`
          : "";

      const hero = document.createElement("div");
      hero.className = "lm-pl-hero";

      const covers = tracks.map((t) => t.thumbnail_url).filter(Boolean).slice(0, 4);
      const backdropUrl = fallbackCover || covers[0] || null;
      if (backdropUrl) {
        const wash = document.createElement("div");
        wash.className = "lm-pl-art-wash";
        wash.innerHTML = `
          <img class="lm-pl-hero-bg" src="${backdropUrl}" alt="" />
          <div class="lm-pl-grad-bottom"></div>
          <div class="lm-pl-grad-left"></div>
        `;
        hero.appendChild(wash);
      }

      const topRow = document.createElement("div");
      topRow.className = "lm-pl-hero-top";

      const backBtn = document.createElement("button");
      backBtn.type = "button";
      backBtn.className = "lm-pl-icon-btn";
      backBtn.title = "Back";
      backBtn.setAttribute("aria-label", "Back");
      backBtn.innerHTML = `<svg width="17" height="17" viewBox="0 0 24 24" fill="none"><path d="M15 18l-6-6 6-6" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
      backBtn.addEventListener("click", onBack);
      topRow.appendChild(backBtn);

      const filterInput = document.createElement("input");
      filterInput.type = "text";
      filterInput.className = "lm-pl-search";
      filterInput.placeholder = kindLabel === "ALBUM" ? "Search this album" : "Search this playlist";
      filterInput.value = playlistFilterText;
      topRow.appendChild(filterInput);
      hero.appendChild(topRow);

      const mainRow = document.createElement("div");
      mainRow.className = "lm-pl-hero-main";

      const coverBox = document.createElement("div");
      coverBox.className = `lm-pl-cover${smartClass ? ` ${smartClass}` : ""}`;
      if (fallbackCover) {
        const im = document.createElement("img");
        im.src = fallbackCover;
        im.alt = "";
        coverBox.appendChild(im);
      } else if (covers.length >= 4) {
        const grid = document.createElement("div");
        grid.className = "pl-mosaic-grid";
        for (const c of covers) {
          const im = document.createElement("img");
          im.src = c;
          im.alt = "";
          grid.appendChild(im);
        }
        coverBox.appendChild(grid);
      } else if (covers.length >= 1) {
        const im = document.createElement("img");
        im.src = covers[0];
        im.alt = "";
        coverBox.appendChild(im);
      } else {
        coverBox.innerHTML = `<svg width="48" height="48" viewBox="0 0 24 24" fill="none"><path d="M4 6h12M4 11h12M4 16h7" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><path d="M16 14v5.5a2 2 0 1 1-1.5-1.93V14l5-1v4.5a2 2 0 1 1-1.5-1.93" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>`;
      }
      mainRow.appendChild(coverBox);

      if (!isLoading && Array.isArray(tracks) && tracks.length > 0 && typeof prefetchLikelyTracks === "function") {
        prefetchLikelyTracks(tracks, 3);
      }

      const info = document.createElement("div");
      info.className = "lm-pl-meta";
      info.innerHTML = `
        <div class="lm-pl-badges-row">
          <span class="lm-pl-badge">${kindLabel}</span>
          ${deviceBadge ? `<span class="lm-pl-device-pill">${deviceBadge}</span>` : ""}
        </div>
        <h1 class="lm-pl-title">${title}</h1>
        <div class="lm-pl-sub">${subtitle ? `${subtitle} • ` : ""}${isLoading ? "Loading tracks..." : `${tracks.length} track${tracks.length === 1 ? "" : "s"}${durText}`}</div>
      `;

      const controls = document.createElement("div");
      controls.className = "lm-pl-controls";

      if (tracks.length > 0) {
        const playBtn = document.createElement("button");
        playBtn.type = "button";
        playBtn.className = "lm-pl-play-pill";
        playBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.14v14l11-7-11-7z"/></svg> Play`;
        playBtn.addEventListener("click", () => playSavedTrackList(tracks, 0, false));
        controls.appendChild(playBtn);

        const shufBtn = document.createElement("button");
        shufBtn.type = "button";
        shufBtn.className = "lm-pl-icon-btn";
        shufBtn.title = "Shuffle Play";
        shufBtn.innerHTML = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none"><path d="M16 3h5v5M4 20L21 3M21 16v5h-5M15 15l6 6M4 4l5 5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
        shufBtn.addEventListener("click", () => playSavedTrackList(tracks, 0, true));
        controls.appendChild(shufBtn);
      }

      if (activePlaylistId && !activeAlbumData) {
        const pinId = activePlaylistId;
        const pinBtn = document.createElement("button");
        pinBtn.type = "button";
        pinBtn.className = "lm-pl-icon-btn";
        const updatePinLabel = () => {
          const isPinned = getPinnedPlaylistIds().includes(pinId);
          pinBtn.title = isPinned ? "Pinned to Sidebar (click to unpin)" : "Pin to Sidebar";
          pinBtn.style.color = isPinned ? "var(--accent, #1db954)" : "";
          pinBtn.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="${isPinned ? "currentColor" : "none"}"><path d="M16 3H8v2l2 2v5l-2 2v2h3v5l1 1 1-1v-5h3v-2l-2-2V7l2-2V3z" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></svg>`;
        };
        updatePinLabel();
        pinBtn.addEventListener("click", () => {
          togglePinPlaylist(pinId);
          updatePinLabel();
        });
        controls.appendChild(pinBtn);
      }

      if (plObj) {
        const addCurBtn = document.createElement("button");
        addCurBtn.type = "button";
        addCurBtn.className = "lm-pl-icon-btn";
        addCurBtn.title = "Add current song to playlist";
        addCurBtn.innerHTML = `<svg width="17" height="17" viewBox="0 0 24 24" fill="none"><path d="M12 5v14M5 12h14" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>`;
        addCurBtn.addEventListener("click", async () => {
          const cur = currentQueueItemToSavedTrack(state.currentItem);
          if (!cur) return;
          await invoke("add_track_to_playlist", { playlistId: plObj.id, track: cur }).catch(() => {});
          await refreshUserLibraryCache();
          renderPlaylistsUI();
        });
        controls.appendChild(addCurBtn);

        const renBtn = document.createElement("button");
        renBtn.type = "button";
        renBtn.className = "lm-pl-icon-btn";
        renBtn.title = "Rename playlist";
        renBtn.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none"><path d="M12 20h9M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
        renBtn.addEventListener("click", async () => {
          const next = prompt("Rename playlist:", plObj.name);
          if (!next || !next.trim()) return;
          await invoke("rename_playlist", { id: plObj.id, name: next.trim() }).catch(() => {});
          await refreshUserLibraryCache();
          renderPlaylistsUI();
        });
        controls.appendChild(renBtn);

        const iconBtn = document.createElement("button");
        iconBtn.type = "button";
        iconBtn.className = "lm-pl-icon-btn";
        iconBtn.title = "Change playlist icon";
        iconBtn.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none"><rect x="3" y="3" width="18" height="18" rx="3" stroke="currentColor" stroke-width="1.8"/><circle cx="8.5" cy="8.5" r="1.5" fill="currentColor"/><path d="M21 15l-5-5L5 21" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
        iconBtn.addEventListener("click", () => {
          const fileInput = document.createElement("input");
          fileInput.type = "file";
          fileInput.accept = "image/*";
          fileInput.onchange = () => {
            const file = fileInput.files?.[0];
            if (!file) return;
            const reader = new FileReader();
            reader.onload = () => {
              const rawDataUrl = typeof reader.result === "string" ? reader.result : null;
              if (!rawDataUrl) return;
              const img = new Image();
              img.onload = async () => {
                const maxSide = 512;
                let w = img.naturalWidth || maxSide;
                let h = img.naturalHeight || maxSide;
                if (w > maxSide || h > maxSide) {
                  if (w >= h) {
                    h = Math.round((h * maxSide) / w);
                    w = maxSide;
                  } else {
                    w = Math.round((w * maxSide) / h);
                    h = maxSide;
                  }
                }
                const canvas = document.createElement("canvas");
                canvas.width = w;
                canvas.height = h;
                const ctx = canvas.getContext("2d");
                let finalUrl = rawDataUrl;
                if (ctx) {
                  ctx.drawImage(img, 0, 0, w, h);
                  finalUrl = canvas.toDataURL("image/jpeg", 0.88);
                }
                await invoke("set_playlist_cover", {
                  id: plObj.id,
                  cover: finalUrl,
                }).catch(() => {});
                await refreshUserLibraryCache();
                renderPlaylistsUI();
              };
              img.onerror = async () => {
                await invoke("set_playlist_cover", {
                  id: plObj.id,
                  cover: rawDataUrl,
                }).catch(() => {});
                await refreshUserLibraryCache();
                renderPlaylistsUI();
              };
              img.src = rawDataUrl;
            };
            reader.readAsDataURL(file);
          };
          fileInput.click();
        });
        controls.appendChild(iconBtn);

        const delBtn = document.createElement("button");
        delBtn.type = "button";
        delBtn.className = "lm-pl-icon-btn";
        delBtn.title = "Delete playlist";
        delBtn.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="none"><path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
        delBtn.addEventListener("click", async () => {
          await invoke("delete_playlist", { id: plObj.id }).catch(() => {});
          activePlaylistId = null;
          await refreshUserLibraryCache();
          renderPlaylistsUI();
        });
        controls.appendChild(delBtn);
      }

      const sortSel = document.createElement("select");
      sortSel.className = "lm-pl-sort";
      sortSel.innerHTML = `
        <option value="default">Default order</option>
        <option value="title">Title (A–Z)</option>
        <option value="artist">Artist (A–Z)</option>
        <option value="duration">Duration</option>
      `;
      controls.appendChild(sortSel);

      info.appendChild(controls);
      mainRow.appendChild(info);
      hero.appendChild(mainRow);
      playlistsContent.appendChild(hero);

      const tableSection = document.createElement("div");
      tableSection.className = "lm-pl-table-section";
      playlistsContent.appendChild(tableSection);

      const drawTable = () => {
        tableSection.innerHTML = "";
        if (isLoading) {
          tableSection.innerHTML = `<div class="home-feed-loading">Loading tracks...</div>`;
          return;
        }
        const q = playlistFilterText.trim().toLowerCase();
        let list = q
          ? tracks.filter(
              (t) =>
                t.title.toLowerCase().includes(q) ||
                (t.artist || "").toLowerCase().includes(q) ||
                (t.album || "").toLowerCase().includes(q),
            )
          : tracks.slice();
        if (sortSel.value === "title") {
          list.sort((a, b) => a.title.localeCompare(b.title));
        } else if (sortSel.value === "artist") {
          list.sort((a, b) => (a.artist || "").localeCompare(b.artist || ""));
        } else if (sortSel.value === "duration") {
          list.sort((a, b) => (b.duration_ms || 0) - (a.duration_ms || 0));
        }

        if (list.length === 0) {
          tableSection.innerHTML = `<div class="home-feed-loading">No tracks found.</div>`;
          return;
        }

        const head = document.createElement("div");
        head.className = "lm-pl-table-head";
        head.innerHTML = `<div style="text-align:center">#</div><div>Title</div><div>Album</div><div style="text-align:right">Time</div><div></div>`;
        tableSection.appendChild(head);

        const curTitle = state.currentItem?.title;
        const curArtist = state.currentItem?.artist;

        let dragFromIdx = null;
        list.forEach((tr, idx) => {
          const row = document.createElement("div");
          const isPlaying = curTitle === tr.title && curArtist === tr.artist;
          row.className = `lm-pl-table-row${isPlaying ? " playing" : ""}`;
          if (plObj && sortSel.value === "default" && !q) {
            row.draggable = true;
            row.addEventListener("dragstart", (e) => {
              dragFromIdx = idx;
              row.classList.add("dragging");
              e.dataTransfer?.setData("text/plain", String(idx));
            });
            row.addEventListener("dragend", () => {
              dragFromIdx = null;
              row.classList.remove("dragging");
              tableSection.querySelectorAll(".drag-over").forEach((el) => el.classList.remove("drag-over"));
            });
            row.addEventListener("dragover", (e) => {
              e.preventDefault();
              tableSection.querySelectorAll(".drag-over").forEach((el) => el.classList.remove("drag-over"));
              row.classList.add("drag-over");
            });
            row.addEventListener("drop", async (e) => {
              e.preventDefault();
              row.classList.remove("drag-over");
              if (dragFromIdx !== null && dragFromIdx !== idx) {
                await invoke("reorder_playlist_track", {
                  playlistId: plObj.id,
                  fromIndex: dragFromIdx,
                  toIndex: idx,
                }).catch(() => {});
                await refreshUserLibraryCache();
                renderPlaylistsUI();
              }
            });
          }

          const num = document.createElement("div");
          num.className = "lm-pl-row-num";
          num.innerHTML = isPlaying
            ? `<span>\u25b6</span>`
            : `<span class="lm-pl-num-text">${idx + 1}</span><span class="lm-pl-hover-play">\u25b6</span>`;
          row.appendChild(num);

          const songCell = document.createElement("div");
          songCell.className = "lm-pl-row-song";
          const thumb = document.createElement("div");
          thumb.className = "lm-pl-row-thumb";
          thumb.appendChild(createCoverImg({ ...tr, video_id: tr.id }));
          const textCol = document.createElement("div");
          textCol.className = "lm-pl-row-text";
          textCol.innerHTML = `<div class="lm-pl-row-title">${tr.title}</div><div class="lm-pl-row-artist">${tr.artist || subtitle || "—"}</div>`;
          songCell.appendChild(thumb);
          songCell.appendChild(textCol);
          row.appendChild(songCell);

          const albumCell = document.createElement("div");
          albumCell.className = "lm-pl-row-album";
          albumCell.textContent = tr.album || albumFallback || "—";
          row.appendChild(albumCell);

          const durCell = document.createElement("div");
          durCell.className = "lm-pl-row-dur";
          durCell.textContent = tr.duration_ms > 0 ? formatSecs(tr.duration_ms / 1000) : "—";
          row.appendChild(durCell);

          const actCell = document.createElement("div");
          if (onRemove) {
            const rm = document.createElement("button");
            rm.type = "button";
            rm.className = "lib-row-rm";
            rm.title = "Remove";
            rm.innerHTML = `<svg width="12" height="12" viewBox="0 0 12 12" fill="none"><path d="M2.5 2.5L9.5 9.5M9.5 2.5L2.5 9.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>`;
            rm.addEventListener("click", (e) => {
              e.stopPropagation();
              onRemove(tr);
            });
            actCell.appendChild(rm);
          }
          row.appendChild(actCell);

          row.addEventListener("click", () => playSavedTrackList(list, idx, false));
          row.addEventListener("contextmenu", (e) => {
            if (typeof openSongContextMenu === "function") {
              openSongContextMenu(e, { ...tr, album: tr.album || albumFallback });
            }
          });
          tableSection.appendChild(row);
        });
      };

      filterInput.addEventListener("input", () => {
        playlistFilterText = filterInput.value;
        drawTable();
      });
      sortSel.addEventListener("change", drawTable);
      drawTable();
    };

    if (activeAlbumData) {
      const alb = activeAlbumData;
      renderLimusicDetail({
        kindLabel: alb.kindLabel || "ALBUM",
        deviceBadge: null,
        title: alb.title,
        subtitle: alb.subtitle,
        tracks: Array.isArray(alb.tracks) ? alb.tracks : [],
        isLoading: alb.tracks === null,
        fallbackCover: alb.thumbnail_url,
        albumFallback: alb.kindLabel === "PLAYLIST" ? null : alb.title,
        onBack: () => {
          activeAlbumData = null;
          if (navIndex > 0) btnNavBack?.click();
          else switchView("home");
        },
      });
      return;
    }

    if (activePlaylistId) {
      let title = "";
      let tracks = [];
      let smartClass = "";
      let plObj = null;

      if (activePlaylistId === "__liked__") {
        title = "Liked Songs";
        tracks = userLibraryCache.liked || [];
        smartClass = "smart-liked";
      } else if (activePlaylistId === "__recent__") {
        title = "Recently Played";
        tracks = userLibraryCache.recent || [];
        smartClass = "smart-recent";
      } else {
        plObj = pls.find((p) => p.id === activePlaylistId);
        if (!plObj) {
          activePlaylistId = null;
        } else {
          title = plObj.name;
          tracks = plObj.tracks || [];
        }
      }

      if (activePlaylistId) {
        renderLimusicDetail({
          kindLabel: "PLAYLIST",
          deviceBadge: plObj?.storage_kind === "ytmusic" ? "YouTube Music" : "Computer (.csv)",
          title,
          subtitle: null,
          tracks,
          fallbackCover: plObj?.custom_cover || null,
          smartClass,
          plObj,
          onBack: () => {
            activePlaylistId = null;
            playlistFilterText = "";
            renderPlaylistsUI();
          },
          onRemove:
            activePlaylistId === "__liked__"
              ? async (tr) => {
                  await invoke("toggle_like_track", { track: tr }).catch(() => {});
                  await refreshUserLibraryCache();
                  renderPlaylistsUI();
                }
              : plObj
                ? async (tr) => {
                    await invoke("remove_track_from_playlist", {
                      playlistId: plObj.id,
                      trackId: tr.id || tr.webpage_url,
                    }).catch(() => {});
                    await refreshUserLibraryCache();
                    renderPlaylistsUI();
                  }
                : null,
        });
        return;
      }
    }

    const grid = document.createElement("div");
    grid.className = "playlist-grid";

    const addSmartCard = (id, name, count, cls, iconSvg) => {
      const card = document.createElement("button");
      card.type = "button";
      card.className = "playlist-card";
      const coverBox = document.createElement("div");
      coverBox.className = `playlist-cover-box ${cls}`;
      coverBox.innerHTML = iconSvg;
      const nameEl = document.createElement("div");
      nameEl.className = "playlist-card-name";
      nameEl.textContent = name;
      const countEl = document.createElement("div");
      countEl.className = "playlist-card-count";
      countEl.textContent = `${count} song${count === 1 ? "" : "s"}`;
      card.appendChild(coverBox);
      card.appendChild(nameEl);
      card.appendChild(countEl);
      card.addEventListener("click", () => {
        activePlaylistId = id;
        playlistFilterText = "";
        renderPlaylistsUI();
      });
      grid.appendChild(card);
    };

    addSmartCard(
      "__liked__",
      "Liked Songs",
      (userLibraryCache.liked || []).length,
      "smart-liked",
      `<svg width="42" height="42" viewBox="0 0 24 24" fill="currentColor"><path d="M12 21s-7-4.5-9.2-8.7C1.1 9.1 2.7 5.5 6.3 5c2.1-.3 4 .7 5.7 2.5C13.7 5.7 15.6 4.7 17.7 5c3.6.5 5.2 4.1 3.5 7.3C19 16.5 12 21 12 21z"/></svg>`,
    );

    addSmartCard(
      "__recent__",
      "Recently Played",
      (userLibraryCache.recent || []).length,
      "smart-recent",
      `<svg width="42" height="42" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.8"/><path d="M12 7v5l3.5 2" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>`,
    );

    for (const pl of pls) {
      const card = document.createElement("button");
      card.type = "button";
      card.className = "playlist-card";
      const coverBox = document.createElement("div");
      coverBox.className = "playlist-cover-box";
      const thumbUrl = pl.custom_cover || pl.tracks[0]?.thumbnail_url;
      if (thumbUrl) {
        coverBox.appendChild(createCoverImg({ thumbnail_url: thumbUrl, video_id: pl.tracks[0]?.id || null }));
      } else {
        coverBox.innerHTML = `<svg width="36" height="36" viewBox="0 0 24 24" fill="none"><path d="M4 6h12M4 11h12M4 16h7" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><path d="M16 14v5.5a2 2 0 1 1-1.5-1.93V14l5-1v4.5a2 2 0 1 1-1.5-1.93" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>`;
      }
      const nameEl = document.createElement("div");
      nameEl.className = "playlist-card-name";
      nameEl.textContent = pl.name;
      const countEl = document.createElement("div");
      countEl.className = "playlist-card-count";
      countEl.textContent = `${pl.tracks.length} song${pl.tracks.length === 1 ? "" : "s"}`;
      card.appendChild(coverBox);
      card.appendChild(nameEl);
      card.appendChild(countEl);
      card.addEventListener("click", () => {
        activePlaylistId = pl.id;
        playlistFilterText = "";
        renderPlaylistsUI();
      });
      grid.appendChild(card);
    }
    playlistsContent.appendChild(grid);
  }

  async function loadAndRenderPlaylists() {
    await refreshUserLibraryCache();
    renderPlaylistsUI();
  }

  const playlistSyncYtmBtn = document.getElementById("playlist-sync-ytm-btn");

  playlistCreateBtn?.addEventListener("click", async () => {
    const name = (playlistNewInput?.value || "").trim();
    if (!name) return;
    try {
      await invoke("create_playlist", { name, storageKind: "csv" });
      if (playlistNewInput) playlistNewInput.value = "";
      await refreshUserLibraryCache();
      renderPlaylistsUI();
    } catch (_) {}
  });

  listen("velomusic://playlists-synced", async () => {
    await refreshUserLibraryCache();
    syncLikeButton();
    renderPlaylistsUI();
  });

  listen("velomusic://liked-synced", async () => {
    await refreshUserLibraryCache();
    syncLikeButton();
    renderPlaylistsUI();
  });

  playlistSyncYtmBtn?.addEventListener("click", async () => {
    if (playlistSyncYtmBtn) playlistSyncYtmBtn.style.opacity = "0.5";
    try {
      await Promise.all([
        invoke("sync_ytmusic_playlists").catch(() => {}),
        invoke("sync_ytmusic_liked").catch(() => {}),
      ]);
      await refreshUserLibraryCache();
      syncLikeButton();
      renderPlaylistsUI();
    } catch (_) {}
    if (playlistSyncYtmBtn) playlistSyncYtmBtn.style.opacity = "";
  });

  // --- Spotify-style Right-Side Lyrics Drawer ---
  const btnSideLyrics = document.getElementById("btn-side-lyrics");
  const sideLyricsDrawer = document.getElementById("side-lyrics-drawer");
  const sideLyricsClose = document.getElementById("side-lyrics-close");
  const sideLyricsSong = document.getElementById("side-lyrics-song");
  const sideLyricsBody = document.getElementById("side-lyrics-body");
  let sideLyricsTrackKey = "";
  let sideLyricsSynced = [];
  let sideLyricsActiveIdx = -1;

  async function renderSideLyrics() {
    if (!sideLyricsDrawer || sideLyricsDrawer.classList.contains("hidden")) return;
    const item = state.currentItem;
    if (!item) {
      if (sideLyricsSong) sideLyricsSong.textContent = "Not Playing";
      if (sideLyricsBody) sideLyricsBody.innerHTML = `<div class="home-feed-loading">Play a song to see synced lyrics.</div>`;
      return;
    }
    if (sideLyricsSong) sideLyricsSong.textContent = `${item.title} — ${item.artist || ""}`;
    const key = `${item.title}__${item.artist}`;
    if (key === sideLyricsTrackKey && (sideLyricsSynced.length > 0 || currentLyrics)) return;
    sideLyricsTrackKey = key;
    if (sideLyricsBody) sideLyricsBody.innerHTML = `<div class="home-feed-loading">Searching lyrics...</div>`;
    try {
      const res =
        currentLyrics && lyricsTrackKey === key
          ? currentLyrics
          : await invoke("get_lyrics", {
              title: item.title,
              artist: item.artist || "",
              durationSecs: state.durationSecs > 1 ? state.durationSecs : null,
              videoId: extractVideoIdFromSource(item),
            });
      if (sideLyricsTrackKey !== key) return;
      sideLyricsSynced = res?.synced || [];
      sideLyricsActiveIdx = -1;
      if (sideLyricsSynced.length > 0 && sideLyricsBody) {
        sideLyricsBody.innerHTML = "";
        sideLyricsSynced.forEach((l) => {
          const d = document.createElement("div");
          d.className = "side-lyric-line";
          d.textContent = l.text;
          d.addEventListener("click", () => {
            state.positionSecs = Math.max(0, l.time_secs);
            lastPosTimeMs = performance.now();
            invoke("seek_to", { secs: Math.max(0, l.time_secs) }).catch(() => {});
          });
          sideLyricsBody.appendChild(d);
        });
      } else if (res?.plain && sideLyricsBody) {
        sideLyricsBody.innerHTML = `<div class="np-plain-lyrics" style="font-size:14px;padding:0">${res.plain}</div>`;
      } else if (sideLyricsBody) {
        sideLyricsBody.innerHTML = `<div class="home-feed-loading">No lyrics found for this track.</div>`;
      }
    } catch (_) {}
  }

  function updateSideLyricsHighlight() {
    if (!sideLyricsDrawer || sideLyricsDrawer.classList.contains("hidden") || sideLyricsSynced.length === 0) return;
    const elapsed =
      state.status === "Playing" && !state.buffering
        ? state.positionSecs + (performance.now() - lastPosTimeMs) / 1000
        : state.positionSecs;
    const t = elapsed + lyricsOffsetSecs;
    let idx = -1;
    for (let i = 0; i < sideLyricsSynced.length; i++) {
      if (t >= sideLyricsSynced[i].time_secs) idx = i;
      else break;
    }
    if (idx !== sideLyricsActiveIdx) {
      sideLyricsActiveIdx = idx;
      const rows = sideLyricsBody?.querySelectorAll(".side-lyric-line") || [];
      rows.forEach((r, i) => r.classList.toggle("active", i === idx));
      if (idx >= 0 && rows[idx]) rows[idx].scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }

  function openSideLyrics() {
    if (!sideLyricsDrawer) return;
    sideLyricsDrawer.classList.remove("hidden");
    btnSideLyrics?.classList.add("active");
    renderSideLyrics();
  }

  btnSideLyrics?.addEventListener("click", () => {
    if (!sideLyricsDrawer) return;
    const isHidden = sideLyricsDrawer.classList.contains("hidden");
    if (isHidden) openSideLyrics();
    else {
      sideLyricsDrawer.classList.add("hidden");
      btnSideLyrics.classList.remove("active");
    }
  });

  sideLyricsClose?.addEventListener("click", () => {
    sideLyricsDrawer?.classList.add("hidden");
    btnSideLyrics?.classList.remove("active");
  });

  setInterval(() => {
    if (sideLyricsDrawer && !sideLyricsDrawer.classList.contains("hidden")) {
      if (state.currentItem && `${state.currentItem.title}__${state.currentItem.artist}` !== sideLyricsTrackKey) {
        renderSideLyrics();
      }
      updateSideLyricsHighlight();
    }
  }, 220);

  refreshUserLibraryCache();

  // --- Global Keyboard Hotkeys ---
  window.addEventListener(
    "keyup",
    (e) => {
      if (localStorage.getItem("velomusic.hotkeys") === "0") return;
      if (e.key === " " && document.activeElement?.tagName === "BUTTON") {
        e.preventDefault();
      }
    },
    true,
  );

  window.addEventListener(
    "keydown",
    (e) => {
      if (localStorage.getItem("velomusic.hotkeys") === "0") return;
      const active = document.activeElement;
      const tag = active?.tagName;
      const inputType = tag === "INPUT" ? (active.getAttribute("type") || "text").toLowerCase() : "";
      const isTextInput =
        (tag === "INPUT" && !["range", "checkbox", "radio", "button", "submit"].includes(inputType)) ||
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        active?.isContentEditable;
      if (isTextInput) {
        return;
      }

      if (e.key === "MediaPlayPause") {
        e.preventDefault();
        invoke("toggle_pause").catch(() => {});
        return;
      }
      if (e.key === "MediaTrackNext") {
        e.preventDefault();
        invoke("next_track").catch(() => {});
        return;
      }
      if (e.key === "MediaTrackPrevious") {
        e.preventDefault();
        invoke("prev_track").catch(() => {});
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key === ",") {
      e.preventDefault();
      if (settingsModal?.classList.contains("hidden")) openSettingsModal();
      else closeSettingsModal();
      return;
    }

    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (typeof openSpotlight === "function") openSpotlight();
      return;
    }

    if (e.altKey && e.key === "ArrowLeft") {
      e.preventDefault();
      btnNavBack?.click();
      return;
    }
    if (e.altKey && e.key === "ArrowRight") {
      e.preventDefault();
      btnNavForward?.click();
      return;
    }

    if (e.ctrlKey || e.metaKey || e.altKey) return;

    const key = e.key;
    const lower = key.toLowerCase();

    if (key === " " || lower === "k") {
      e.preventDefault();
      invoke("toggle_pause").catch(() => {});
    } else if (e.shiftKey && key === "ArrowLeft") {
      e.preventDefault();
      invoke("prev_track").catch(() => {});
    } else if (e.shiftKey && key === "ArrowRight") {
      e.preventDefault();
      invoke("next_track").catch(() => {});
    } else if (key === "ArrowLeft" || lower === "j") {
      e.preventDefault();
      const target = Math.max(0, state.positionSecs - 5);
      state.positionSecs = target;
      lastPosTimeMs = performance.now();
      invoke("seek_to", { secs: target }).catch(() => {});
    } else if (key === "ArrowRight" || lower === "l") {
      e.preventDefault();
      const target = Math.min(state.durationSecs || state.positionSecs + 5, state.positionSecs + 5);
      state.positionSecs = target;
      lastPosTimeMs = performance.now();
      invoke("seek_to", { secs: target }).catch(() => {});
    } else if (lower === "p") {
      e.preventDefault();
      invoke("prev_track").catch(() => {});
    } else if (lower === "n") {
      e.preventDefault();
      invoke("next_track").catch(() => {});
    } else if (lower === "s") {
      e.preventDefault();
      invoke("set_shuffle", { enabled: !state.shuffle }).catch(() => {});
    } else if (lower === "r") {
      e.preventDefault();
      const nextMode = state.repeat === "Off" ? "All" : state.repeat === "All" ? "One" : "Off";
      invoke("set_repeat", { mode: nextMode }).catch(() => {});
    } else if (key === "ArrowUp") {
      e.preventDefault();
      const vol = Math.min(100, (state.volume ?? 100) + 5);
      invoke("set_volume", { volume: vol }).catch(() => {});
    } else if (key === "ArrowDown") {
      e.preventDefault();
      const vol = Math.max(0, (state.volume ?? 100) - 5);
      invoke("set_volume", { volume: vol }).catch(() => {});
    } else if (lower === "m") {
      e.preventDefault();
      invoke("toggle_mute").catch(() => {});
    } else if (key === "1") {
      e.preventDefault();
      switchView("home");
    } else if (key === "2") {
      e.preventDefault();
      switchView("search");
    } else if (lower === "f") {
      e.preventDefault();
      if (typeof npOpen !== "undefined" && npOpen) closeNowPlaying();
      else if (typeof openNowPlaying === "function") openNowPlaying();
    } else if (key === "F11") {
      e.preventDefault();
      if (typeof npOpen !== "undefined" && !npOpen && typeof openNowPlaying === "function") {
        openNowPlaying("lyrics");
        setNowPlayingFullscreen(true);
      } else if (typeof setNowPlayingFullscreen === "function") {
        setNowPlayingFullscreen(!npFullscreen);
      }
    } else if (lower === "q") {
      if (typeof npOpen !== "undefined" && npOpen && typeof setNpTab === "function") {
        e.preventDefault();
        setNpTab("queue");
      }
    } else if (lower === "y") {
      if (typeof npOpen !== "undefined" && npOpen && typeof setNpTab === "function") {
        e.preventDefault();
        setNpTab("lyrics");
      }
    } else if (key === "[") {
      e.preventDefault();
      btnSyncMinus?.click();
    } else if (key === "]") {
      e.preventDefault();
      btnSyncPlus?.click();
    } else if (key === "\\") {
      e.preventDefault();
      lyricsOffsetSecs = 0;
      if (npSyncValue) npSyncValue.textContent = "0.0s";
    }
    },
    true,
  );

  settingsBtnRefreshFeed?.addEventListener("click", async () => {
    if (settingsBtnRefreshFeed) settingsBtnRefreshFeed.textContent = "Refreshing...";
    try {
      await invoke("refresh_home_feed", { limit: 40 });
      flashSettingsSaved();
    } catch (_) {}
    if (settingsBtnRefreshFeed) settingsBtnRefreshFeed.textContent = "Refresh Feed";
  });

  applyAppearancePrefs();

  renderPlayer();
