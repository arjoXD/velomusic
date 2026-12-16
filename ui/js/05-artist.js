  // --- Artist Page ---
  const artistView = document.getElementById("artist-view");
  const artistPageContent = document.getElementById("artist-page-content");
  const artistCache = new Map();
  let artistSeq = 0;

  function openArtistPage(browseId, fallbackName, fallbackThumb) {
    if (!browseId) return;
    switchView(`artist:${browseId}`, { pushHistory: true });
    loadAndRenderArtist(browseId, fallbackName, fallbackThumb);
  }

  async function loadAndRenderArtist(browseId, fallbackName, fallbackThumb) {
    if (!artistPageContent) return;
    if (artistCache.has(browseId)) {
      renderArtistPage(artistCache.get(browseId));
      return;
    }

    const seq = ++artistSeq;
    artistPageContent.innerHTML = `<div style="padding:36px" class="home-feed-loading">Loading ${fallbackName || "artist"}...</div>`;
    try {
      const page = await invoke("get_artist_page", { browseId });
      if (seq !== artistSeq) return;
      if (!page.banner_url && fallbackThumb) {
        page.banner_url = fallbackThumb;
      }
      if (!page.name && fallbackName) {
        page.name = fallbackName;
      }
      artistCache.set(browseId, page);
      renderArtistPage(page);
    } catch (_) {
      if (seq === artistSeq) {
        artistPageContent.innerHTML = `<div style="padding:36px" class="home-feed-loading">Could not load artist page.</div>`;
      }
    }
  }

  function renderArtistPage(page) {
    if (!artistPageContent) return;
    artistPageContent.innerHTML = "";
    setArtistBackground(page.banner_url || null);
    prefetchLikelyTracks(page.top_songs || [], 2);

    const hero = document.createElement("div");
    hero.className = "artist-hero";

    if (page.banner_url) {
      const img = document.createElement("img");
      img.className = "artist-hero-banner";
      img.src = page.banner_url;
      img.alt = "";
      hero.appendChild(img);
    }

    const scrim = document.createElement("div");
    scrim.className = "artist-hero-scrim";
    hero.appendChild(scrim);

    const body = document.createElement("div");
    body.className = "artist-hero-body";

    const nameEl = document.createElement("h1");
    nameEl.className = "artist-hero-name";
    nameEl.textContent = page.name || "Artist";
    body.appendChild(nameEl);

    if (page.subtitle) {
      const subEl = document.createElement("div");
      subEl.className = "artist-hero-sub";
      subEl.textContent = page.subtitle;
      body.appendChild(subEl);
    }

    if (page.description) {
      const descEl = document.createElement("p");
      descEl.className = "artist-hero-desc";
      descEl.textContent = page.description;
      body.appendChild(descEl);
    }

    const actions = document.createElement("div");
    actions.className = "artist-hero-actions";

    const shuffleBtn = document.createElement("button");
    shuffleBtn.type = "button";
    shuffleBtn.className = "artist-shuffle-btn";
    shuffleBtn.innerHTML = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none"><path d="M16 3h5v5M4 20L21 3M21 16v5h-5M15 15l6 6M4 4l5 5" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg><span>Shuffle</span>`;
    shuffleBtn.addEventListener("click", () => {
      const songs = page.top_songs || [];
      if (songs.length > 0) {
        const shuffled = [...songs].sort(() => Math.random() - 0.5);
        invoke("play_online_tracks", { tracks: shuffled, startIndex: 0 }).catch(() => {});
      } else {
        invoke("play_artist_top", { artistName: page.name }).catch(() => {});
      }
    });
    actions.appendChild(shuffleBtn);

    const radioBtn = document.createElement("button");
    radioBtn.type = "button";
    radioBtn.className = "hero-radio-btn";
    radioBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="2.5" fill="currentColor"/><path d="M7.5 16.5a6.5 6.5 0 0 1 0-9M16.5 7.5a6.5 6.5 0 0 1 0 9" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg><span>Radio</span>`;
    radioBtn.addEventListener("click", () => {
      const songs = page.top_songs || [];
      if (songs.length > 0) {
        invoke("play_song_with_radio", { track: songs[0] }).catch(() => {});
      } else {
        invoke("play_artist_top", { artistName: page.name }).catch(() => {});
      }
    });
    actions.appendChild(radioBtn);

    body.appendChild(actions);
    hero.appendChild(body);
    artistPageContent.appendChild(hero);

    const sections = document.createElement("div");
    sections.className = "artist-sections";

    if (Array.isArray(page.top_songs) && page.top_songs.length > 0) {
      const sec = document.createElement("div");
      sec.className = "feed-shelf";
      const h = document.createElement("h2");
      h.className = "feed-shelf-title";
      h.textContent = "Top songs";
      sec.appendChild(h);

      const list = document.createElement("div");
      list.className = "artist-songs-list";
      page.top_songs.forEach((song, idx) => {
        const row = buildCompactTrackRow(song);
        row.addEventListener(
          "click",
          (e) => {
            e.stopImmediatePropagation();
            invoke("play_online_tracks", { tracks: page.top_songs, startIndex: idx }).catch(() => {});
          },
          true
        );
        list.appendChild(row);
      });
      sec.appendChild(list);
      sections.appendChild(sec);
    }

    const renderDiscographyRow = (headingText, items) => {
      if (!Array.isArray(items) || items.length === 0) return;
      const sec = document.createElement("div");
      sec.className = "feed-shelf";

      const header = document.createElement("div");
      header.className = "feed-shelf-header";
      const h = document.createElement("h2");
      h.className = "feed-shelf-title";
      h.textContent = headingText;
      header.appendChild(h);

      const row = document.createElement("div");
      row.className = "feed-row";

      const arrows = document.createElement("div");
      arrows.className = "feed-shelf-arrows";
      const lBtn = document.createElement("button");
      lBtn.type = "button";
      lBtn.className = "feed-arrow-btn";
      lBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 16 16" fill="none"><path d="M10 3.5L5.5 8L10 12.5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
      lBtn.addEventListener("click", () => row.scrollBy({ left: -380, behavior: "smooth" }));
      const rBtn = document.createElement("button");
      rBtn.type = "button";
      rBtn.className = "feed-arrow-btn";
      rBtn.innerHTML = `<svg width="14" height="14" viewBox="0 0 16 16" fill="none"><path d="M6 3.5L10.5 8L6 12.5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
      rBtn.addEventListener("click", () => row.scrollBy({ left: 380, behavior: "smooth" }));
      arrows.appendChild(lBtn);
      arrows.appendChild(rBtn);
      header.appendChild(arrows);
      sec.appendChild(header);

      for (const item of items) {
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
        card.addEventListener("click", () => {
          if (item.webpage_url) {
            if (typeof openAlbumPage === "function") {
              openAlbumPage({ ...item, subtitle: item.subtitle || page.name });
            } else {
              invoke("play_online_url", { url: item.webpage_url }).catch(() => {});
            }
          }
        });
        row.appendChild(card);
      }

      sec.appendChild(row);
      sections.appendChild(sec);
    };

    renderDiscographyRow("Albums", page.albums);
    renderDiscographyRow("Singles & EPs", page.singles);

    artistPageContent.appendChild(sections);
  }

  spotlightInput?.addEventListener("input", () => {
    clearTimeout(spotlightTimer);
    const val = spotlightInput.value;
    spotlightTimer = setTimeout(() => runSpotlightSearch(val), 350);
  });

  spotlightInput?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      clearTimeout(spotlightTimer);
      runSpotlightSearch(spotlightInput.value);
    }
  });

  function transitionStage(nextEl, onEntered) {
    const enterNext = () => {
      nextEl.classList.remove("hidden", "stage-exit");
      nextEl.classList.add("stage-enter");
      currentStageEl = nextEl;
      if (onEntered) onEntered();
    };

    if (currentStageEl && currentStageEl !== nextEl) {
      const prev = currentStageEl;
      prev.classList.remove("stage-enter");
      prev.classList.add("stage-exit");
      setTimeout(() => {
        prev.classList.add("hidden");
        prev.classList.remove("stage-exit");
        enterNext();
      }, 430);
    } else {
      enterNext();
    }
  }

  async function finishOnboarding() {
    await invoke("save_profile", { onboarded: true });
    welcomeScreen.classList.add("exiting");
    setTimeout(() => {
      welcomeScreen.classList.add("hidden");
      welcomeScreen.classList.remove("exiting");
      sidebar.classList.remove("sidebar-hidden");
      playerBar.classList.remove("player-hidden");
      switchView("home");
    }, 620);
  }

  nameInput?.addEventListener("input", () => {
    nameNextBtn.disabled = nameInput.value.trim().length === 0;
  });

  stepNameForm?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const name = nameInput.value.trim();
    if (!name) return;
    userName = name;
    await invoke("save_profile", { name });
    greetingEl.textContent = `Nice to meet you, ${name}.`;
    transitionStage(stepGoogle);
  });

  backBtn?.addEventListener("click", () => {
    transitionStage(stepNameForm, () => nameInput.focus());
  });

  googleBtn?.addEventListener("click", async () => {
    googleBtn.disabled = true;
    googleBtnText.textContent = "Opening browser...";
    googleStatusEl.textContent = "Complete sign-in in the Google window.";
    googleStatusEl.classList.remove("hidden", "success");
    try {
      await invoke("open_google_signin");
      googleBtnText.textContent = "Waiting for sign-in...";
    } catch (err) {
      googleBtn.disabled = false;
      googleBtnText.textContent = "Sign in with Google";
      googleStatusEl.textContent = `Could not open browser: ${err}`;
    }
  });

  skipBtn?.addEventListener("click", () => finishOnboarding());

  listen("velomusic://google-signin", (event) => {
    const payload = event.payload;
    if (!payload) return;
    if (typeof payload === "object" && payload.avatar_url) {
      userAvatarUrl = payload.avatar_url;
    }
    googleSignedIn = true;
    googleBtn.disabled = true;
    googleBtnText.textContent = "Signed in with Google";
    googleStatusEl.textContent = "Google account connected";
    googleStatusEl.classList.remove("hidden");
    googleStatusEl.classList.add("success");
    skipBtn.textContent = "Continue";
    setTimeout(() => {
      if (!welcomeScreen.classList.contains("hidden")) {
        finishOnboarding();
      }
    }, 950);
  });

  listen("velomusic://google-signin-closed", () => {
    if (googleSignedIn) return;
    googleBtn.disabled = false;
    googleBtnText.textContent = "Sign in with Google";
    googleStatusEl.classList.add("hidden");
  });

  listen("velomusic://avatar-updated", (event) => {
    if (typeof event.payload === "string" && event.payload) {
      userAvatarUrl = event.payload;
      renderHomeAvatar(userName, userAvatarUrl);
    }
  });

  const appLoadingScreen = document.getElementById("app-loading-screen");
  const dismissAppLoader = () => {
    if (appLoadingScreen && !appLoadingScreen.classList.contains("done")) {
      appLoadingScreen.classList.add("done");
    }
  };
  setTimeout(dismissAppLoader, 450);

  invoke("get_profile").then((profile) => {
    dismissAppLoader();
    if (profile && profile.name) {
      userName = profile.name;
      nameInput.value = profile.name;
      nameNextBtn.disabled = false;
      greetingEl.textContent = `Nice to meet you, ${profile.name}.`;
    }

    if (profile && profile.avatar_url) {
      userAvatarUrl = profile.avatar_url;
    }

    if (profile && profile.google_signed_in && !userAvatarUrl) {
      invoke("sync_youtube_avatar").catch(() => {});
    }
    refreshUserLibraryCache().catch(() => {});
    if (profile && profile.google_signed_in) {
      const lastLibSync = Number(localStorage.getItem("velomusic.lastLibrarySyncMs") || "0");
      if (Date.now() - lastLibSync > 6 * 60 * 60 * 1000) {
        setTimeout(async () => {
          try {
            await invoke("sync_ytmusic_playlists");
            await invoke("sync_ytmusic_liked");
            localStorage.setItem("velomusic.lastLibrarySyncMs", String(Date.now()));
          } catch (_) {}
        }, 8000);
      }
    }

    if (profile && profile.onboarded) {
      sidebar.classList.remove("sidebar-hidden");
      playerBar.classList.remove("player-hidden");
      switchView(activeView);
      return;
    }

    sidebar.classList.add("sidebar-hidden");
    playerBar.classList.add("player-hidden");
    googleSignedIn = Boolean(profile && profile.google_signed_in);
    if (googleSignedIn) {
      googleBtn.disabled = true;
      googleBtnText.textContent = "Signed in with Google";
      googleStatusEl.textContent = "Google account connected";
      googleStatusEl.classList.remove("hidden");
      googleStatusEl.classList.add("success");
      skipBtn.textContent = "Continue";
    }

    welcomeScreen.classList.remove("hidden");
    transitionStage(stageHello);
    setTimeout(() => {
      if (!welcomeScreen.classList.contains("hidden") && currentStageEl === stageHello) {
        transitionStage(stepNameForm, () => nameInput.focus());
      }
    }, 1650);
  });

