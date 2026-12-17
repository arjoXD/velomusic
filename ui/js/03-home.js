  // --- YouTube Music Home Feed ---
  const homeFeedContainer = document.getElementById("home-feed-container");
  const heroMixSlot = document.getElementById("hero-mix-slot");
  const moodChips = Array.from(document.querySelectorAll(".mood-chip"));
  let homeFeedInitialized = false;
  let cachedHomeShelves = [];

  function upgradeCoverUrl(raw, videoId) {
    if (
      raw &&
      (raw.startsWith("data:") || raw.startsWith("blob:") || raw.startsWith("asset:"))
    ) {
      return raw;
    }
    if (raw && raw.startsWith("http") && !raw.includes("pixel")) {
      if (!raw.includes("sqp=") && /=w\d+-h\d+-l\d+-rj/.test(raw)) {
        return raw.replace(/=w\d+-h\d+-l\d+-rj/, "=w544-h544-l90-rj");
      }
      return raw;
    }
    if (videoId) {
      return `https://i.ytimg.com/vi/${videoId}/mqdefault.jpg`;
    }
    return null;
  }

  function createCoverFallbackEl() {
    const ph = document.createElement("div");
    ph.className = "cover-fallback-box";
    ph.innerHTML = `<svg width="24" height="24" viewBox="0 0 24 24" fill="none"><path d="M9 18V5l12-2v13" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/><circle cx="6" cy="18" r="3" stroke="currentColor" stroke-width="1.6"/><circle cx="18" cy="16" r="3" stroke="currentColor" stroke-width="1.6"/></svg>`;
    return ph;
  }

  function createCoverImg(item) {
    const raw = item.thumbnail_url;
    const src = upgradeCoverUrl(raw, item.video_id);
    if (!src) {
      return createCoverFallbackEl();
    }
    const img = document.createElement("img");
    img.alt = "";
    img.loading = "lazy";
    img.decoding = "async";
    let step = 0;
    img.onload = () => {
      if (img.naturalWidth > img.naturalHeight * 1.12 || img.src.includes("i.ytimg.com")) {
        img.style.transform = "scale(1.36)";
      }
    };
    img.onerror = () => {
      step++;
      if (step === 1 && raw && raw.startsWith("http") && img.src !== raw) {
        img.src = raw;
      } else if (step <= 2 && item.video_id && !img.src.includes("mqdefault.jpg")) {
        img.src = `https://i.ytimg.com/vi/${item.video_id}/mqdefault.jpg`;
      } else {
        const parent = img.parentElement;
        if (parent) {
          img.replaceWith(createCoverFallbackEl());
        } else {
          img.style.display = "none";
        }
      }
    };
    img.src = src;
    return img;
  }

  function toOnlineTrack(item) {
    return {
      id: item.video_id || item.id,
      title: item.title,
      artist: item.subtitle || "YouTube Music",
      album: null,
      duration_ms: 0,
      webpage_url: item.webpage_url,
      thumbnail_url: upgradeCoverUrl(item.thumbnail_url, item.video_id),
      source: "YouTube Music",
    };
  }

  function playFeedItem(item, shelfSongItems, shelfSongTracks) {
    if (item.kind === "song" && item.video_id) {
      const idx = shelfSongItems.findIndex((s) => s.id === item.id);
      invoke("play_online_tracks", {
        tracks: shelfSongTracks,
        startIndex: idx >= 0 ? idx : 0,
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

  function renderHeroMix(shelves) {
    if (!heroMixSlot) return;
    heroMixSlot.innerHTML = "";
    const preferred = shelves.filter((s) =>
      /listen again|quick picks|jump back in/i.test(s.title || "")
    );
    const orderedShelves = preferred.length > 0 ? [...preferred, ...shelves] : shelves;
    const seenIds = new Set();
    const allSongs = [];
    for (const s of orderedShelves) {
      for (const it of s.items || []) {
        if (it.kind === "song" && it.video_id && !seenIds.has(it.video_id)) {
          seenIds.add(it.video_id);
          allSongs.push(it);
        }
      }
    }
    if (allSongs.length === 0) return;

    const lead = allSongs[0];
    const more = allSongs.slice(1, 4);
    const leadTrack = toOnlineTrack(lead);

    const card = document.createElement("div");
    card.className = "hero-mix-card";

    const coverWrap = document.createElement("div");
    coverWrap.className = "hero-cover-wrap";
    coverWrap.appendChild(createCoverImg(lead));
    card.appendChild(coverWrap);

    const mainCol = document.createElement("div");
    mainCol.className = "hero-main-col";

    const kicker = document.createElement("div");
    kicker.className = "hero-kicker";
    kicker.textContent = "FOR YOU • YOUTUBE MUSIC";
    mainCol.appendChild(kicker);

    const title = document.createElement("div");
    title.className = "hero-title";
    title.textContent = lead.title;
    mainCol.appendChild(title);

    const artist = document.createElement("div");
    artist.className = "hero-artist";
    artist.textContent = lead.subtitle || "YouTube Music";
    mainCol.appendChild(artist);

    const actions = document.createElement("div");
    actions.className = "hero-actions";

    const playBtn = document.createElement("button");
    playBtn.type = "button";
    playBtn.className = "hero-play-btn";
    playBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.14v14l11-7-11-7z"/></svg><span>Play</span>`;
    playBtn.addEventListener("click", () => {
      invoke("play_online_tracks", { tracks: [leadTrack], startIndex: 0 }).catch(() => {});
    });
    actions.appendChild(playBtn);

    const radioBtn = document.createElement("button");
    radioBtn.type = "button";
    radioBtn.className = "hero-radio-btn";
    radioBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="2.5" fill="currentColor"/><path d="M7.5 16.5a6.5 6.5 0 0 1 0-9M16.5 7.5a6.5 6.5 0 0 1 0 9" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg><span>Radio</span>`;
    radioBtn.addEventListener("click", () => {
      invoke("play_song_with_radio", { track: leadTrack }).catch(() => {});
    });
    actions.appendChild(radioBtn);

    mainCol.appendChild(actions);
    card.appendChild(mainCol);

    if (more.length > 0) {
      const moreCol = document.createElement("div");
      moreCol.className = "hero-more-col";

      const label = document.createElement("div");
      label.className = "hero-more-label";
      label.textContent = "MORE FOR YOU";
      moreCol.appendChild(label);

      for (const mItem of more) {
        const mRow = document.createElement("button");
        mRow.type = "button";
        mRow.className = "hero-mini-row";
        const mThumb = document.createElement("div");
        mThumb.className = "hero-mini-thumb";
        mThumb.appendChild(createCoverImg(mItem));
        mRow.appendChild(mThumb);

        const mMeta = document.createElement("div");
        mMeta.className = "hero-mini-meta";
        const mt = document.createElement("div");
        mt.className = "hero-mini-title";
        mt.textContent = mItem.title;
        const ms = document.createElement("div");
        ms.className = "hero-mini-sub";
        ms.textContent = mItem.subtitle || "YouTube Music";
        mMeta.appendChild(mt);
        mMeta.appendChild(ms);
        mRow.appendChild(mMeta);

        mRow.addEventListener("click", () => {
          invoke("play_song_with_radio", { track: toOnlineTrack(mItem) }).catch(() => {});
        });
        moreCol.appendChild(mRow);
      }

      card.appendChild(moreCol);
    }

    heroMixSlot.appendChild(card);
  }

  function prefetchLikelyTracks(items, maxCount = 3) {
    if (!Array.isArray(items) || items.length === 0) return;
    const urls = [];
    for (const it of items) {
      const u =
        it?.webpage_url ||
        (it?.video_id ? `https://music.youtube.com/watch?v=${it.video_id}` : null) ||
        (it?.id && it?.id.length === 11 ? `https://music.youtube.com/watch?v=${it.id}` : null);
      if (u && !urls.includes(u)) {
        urls.push(u);
        if (urls.length >= maxCount) break;
      }
    }
    if (urls.length > 0) {
      invoke("prefetch_streams", { urls }).catch(() => {});
    }
  }

  function renderHomeFeed(shelves, { saveCache = true } = {}) {
    if (!homeFeedContainer) return;
    homeFeedContainer.innerHTML = "";
    if (!Array.isArray(shelves) || shelves.length === 0) {
      if (heroMixSlot) heroMixSlot.innerHTML = "";
      const empty = document.createElement("div");
      empty.className = "home-feed-loading";
      empty.textContent = "Loading your YouTube Music feed...";
      homeFeedContainer.appendChild(empty);
      return;
    }

    cachedHomeShelves = shelves;
    if (saveCache) {
      try {
        localStorage.setItem("velomusic.cachedHomeFeed", JSON.stringify(shelves));
      } catch (_) {}
    }
    renderHeroMix(shelves);
    prefetchLikelyTracks(
      shelves.flatMap((s) => (s.items || []).filter((it) => it.kind === "song" && it.video_id)),
      6,
    );

    shelves.forEach((shelf, shelfIdx) => {
      const items = shelf.items || [];
      if (items.length === 0) return;

      const section = document.createElement("div");
      section.className = "feed-shelf";

      const songItems = items.filter((it) => it.kind === "song" && it.video_id);
      const songTracks = songItems.map(toOnlineTrack);
      const isCompactTrackShelf =
        songItems.length >= Math.ceil(items.length * 0.7) && shelfIdx % 2 === 0;

      const header = document.createElement("div");
      header.className = "feed-shelf-header";

      const shelfTitle = (shelf.title || "").trim();
      if (shelfTitle) {
        const title = document.createElement("h2");
        title.className = "feed-shelf-title";
        title.textContent = shelfTitle;
        header.appendChild(title);
      }

      if (isCompactTrackShelf) {
        if (shelfTitle) section.appendChild(header);
        const grid = document.createElement("div");
        grid.className = "feed-compact-grid";

        for (const item of items.slice(0, 9)) {
          const rowBtn = document.createElement("button");
          rowBtn.type = "button";
          rowBtn.className = "feed-compact-row";

          const thumb = document.createElement("div");
          thumb.className = "feed-compact-thumb";
          thumb.appendChild(createCoverImg(item));

          const playOverlay = document.createElement("span");
          playOverlay.className = "feed-compact-play";
          playOverlay.innerHTML = `<svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.14v14l11-7-11-7z"/></svg>`;
          thumb.appendChild(playOverlay);
          rowBtn.appendChild(thumb);

          const meta = document.createElement("div");
          meta.className = "feed-compact-meta";
          const t = document.createElement("div");
          t.className = "feed-compact-title";
          t.textContent = item.title;
          const s = document.createElement("div");
          s.className = "feed-compact-sub";
          s.textContent = item.subtitle || "YouTube Music";
          meta.appendChild(t);
          meta.appendChild(s);
          rowBtn.appendChild(meta);

          rowBtn.addEventListener("click", () => playFeedItem(item, songItems, songTracks));
          rowBtn.addEventListener("contextmenu", (e) => {
            if (item.video_id && typeof openSongContextMenu === "function") {
              openSongContextMenu(e, toOnlineTrack(item));
            }
          });
          grid.appendChild(rowBtn);
        }

        section.appendChild(grid);
      } else {
        const row = document.createElement("div");
        row.className = "feed-row";

        const arrows = document.createElement("div");
        arrows.className = "feed-shelf-arrows";
        const leftBtn = document.createElement("button");
        leftBtn.type = "button";
        leftBtn.className = "feed-arrow-btn";
        leftBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 16 16" fill="none"><path d="M10 3.5L5.5 8L10 12.5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
        leftBtn.addEventListener("click", () => row.scrollBy({ left: -380, behavior: "smooth" }));

        const rightBtn = document.createElement("button");
        rightBtn.type = "button";
        rightBtn.className = "feed-arrow-btn";
        rightBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 16 16" fill="none"><path d="M6 3.5L10.5 8L6 12.5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
        rightBtn.addEventListener("click", () => row.scrollBy({ left: 380, behavior: "smooth" }));

        arrows.appendChild(leftBtn);
        arrows.appendChild(rightBtn);
        header.appendChild(arrows);
        section.appendChild(header);

        for (const item of items) {
          const card = document.createElement("button");
          card.type = "button";
          card.className = "feed-card";

          const thumbWrap = document.createElement("div");
          thumbWrap.className = "feed-thumb-wrap";
          thumbWrap.appendChild(createCoverImg(item));

          const fab = document.createElement("span");
          fab.className = "feed-play-fab";
          fab.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><path d="M8 5.14v14l11-7-11-7z"/></svg>`;
          thumbWrap.appendChild(fab);
          card.appendChild(thumbWrap);

          const cTitle = document.createElement("div");
          cTitle.className = "feed-card-title";
          cTitle.textContent = item.title;
          card.appendChild(cTitle);

          const cSub = document.createElement("div");
          cSub.className = "feed-card-sub";
          cSub.textContent = item.subtitle || "YouTube Music";
          card.appendChild(cSub);

          card.addEventListener("click", () => playFeedItem(item, songItems, songTracks));
          card.addEventListener("contextmenu", (e) => {
            if (item.video_id && typeof openSongContextMenu === "function") {
              openSongContextMenu(e, toOnlineTrack(item));
            }
          });
          row.appendChild(card);
        }

        section.appendChild(row);
      }

      homeFeedContainer.appendChild(section);
    });
  }

  for (const chip of moodChips) {
    chip.addEventListener("click", async () => {
      for (const c of moodChips) c.classList.toggle("active", c === chip);
      const mood = chip.dataset.mood || "All";
      if (mood === "All") {
        if (cachedHomeShelves.length > 0) {
          renderHomeFeed(cachedHomeShelves);
        }
        return;
      }
      try {
        const tracks = await invoke("search_ytmusic", { query: `${mood} music` });
        if (Array.isArray(tracks) && tracks.length > 0) {
          const moodShelf = [
            {
              title: `${mood} Mix`,
              items: tracks.map((t) => ({
                id: t.id,
                title: t.title,
                subtitle: t.artist,
                thumbnail_url: t.thumbnail_url,
                video_id: t.id,
                webpage_url: t.webpage_url,
                kind: "song",
              })),
            },
          ];
          const prevCache = cachedHomeShelves;
          renderHomeFeed(moodShelf, { saveCache: false });
          cachedHomeShelves = prevCache;
        }
      } catch (_) {}
    });
  }

  function ensureHomeFeedLoaded() {
    if (homeFeedInitialized) return;
    homeFeedInitialized = true;
    let renderedFromLocal = false;
    try {
      const raw = localStorage.getItem("velomusic.cachedHomeFeed");
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed) && parsed.length > 0) {
          renderHomeFeed(parsed, { saveCache: false });
          renderedFromLocal = true;
        }
      }
    } catch (_) {}

    invoke("get_home_feed")
      .then((shelves) => {
        if (Array.isArray(shelves) && shelves.length > 0) {
          if (!renderedFromLocal || shelves.length !== cachedHomeShelves.length) {
            renderHomeFeed(shelves);
          }
          const lastSync = Number(localStorage.getItem("velomusic.lastHomeFeedSyncMs") || "0");
          if (Date.now() - lastSync > 6 * 60 * 60 * 1000) {
            setTimeout(() => invoke("refresh_home_feed").catch(() => {}), 4000);
          }
        } else {
          invoke("refresh_home_feed").catch(() => {});
        }
      })
      .catch(() => {
        if (!renderedFromLocal) {
          invoke("refresh_home_feed").catch(() => {});
        }
      });
  }

  listen("velomusic://home-feed", (event) => {
    if (Array.isArray(event.payload) && event.payload.length > 0) {
      try {
        localStorage.setItem("velomusic.lastHomeFeedSyncMs", String(Date.now()));
      } catch (_) {}
      renderHomeFeed(event.payload);
    }
  });

  listen("velomusic://home-feed-empty", () => {
    if (!homeFeedContainer) return;
    if (homeFeedContainer.querySelector(".feed-shelf")) return;
    homeFeedContainer.innerHTML = "";
    const msg = document.createElement("div");
    msg.className = "home-feed-loading";
    msg.textContent = "Sign in with Google to load your personalized YouTube Music feed.";
    homeFeedContainer.appendChild(msg);
  });

