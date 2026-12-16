  // --- Welcome Screen (Apple-style sequenced flow) ---
  const playerBar = document.getElementById("player-bar");
  const sidebar = document.getElementById("sidebar");
  const btnSidebarToggle = document.getElementById("btn-sidebar-toggle");
  const sidebarItems = Array.from(document.querySelectorAll(".sidebar-item"));
  const wallpaperLayer = document.getElementById("wallpaper-layer");
  const wallpaperBg = document.getElementById("wallpaper-bg");
  const artistBgImg = document.getElementById("artist-bg-img");
  const homeGreetingView = document.getElementById("home-greeting-view");
  const homeAvatarImg = document.getElementById("home-avatar-img");
  const homeAvatarFallback = document.getElementById("home-avatar-fallback");
  const homeGreetingText = document.getElementById("home-greeting-text");

  const welcomeScreen = document.getElementById("welcome-screen");
  const stageHello = document.getElementById("welcome-stage-hello");
  const stepNameForm = document.getElementById("welcome-step-name");
  const nameInput = document.getElementById("welcome-name-input");
  const nameNextBtn = document.getElementById("welcome-name-next");
  const stepGoogle = document.getElementById("welcome-step-google");
  const greetingEl = document.getElementById("welcome-greeting");
  const googleStatusEl = document.getElementById("welcome-google-status");
  const googleBtn = document.getElementById("welcome-google-btn");
  const googleBtnText = document.getElementById("welcome-google-btn-text");
  const backBtn = document.getElementById("welcome-back-btn");
  const skipBtn = document.getElementById("welcome-skip-btn");

  let googleSignedIn = false;
  let currentStageEl = null;
  let userName = "";
  let userAvatarUrl = null;
  let wallpaperDataUrl = null;
  let activeView = "home";
  const settingsModal = document.getElementById("settings-modal");
  const playlistsView = document.getElementById("playlists-view");
  const statsView = document.getElementById("stats-view");
  const navHistory = ["home"];
  let navIndex = 0;

  function applySidebarCollapsed(collapsed) {
    sidebar.classList.toggle("collapsed", collapsed);
    if (btnSidebarToggle) {
      btnSidebarToggle.title = collapsed ? "Expand sidebar" : "Collapse sidebar";
    }
    try {
      localStorage.setItem("velomusic.sidebarCollapsed", collapsed ? "1" : "0");
    } catch (_) {}
  }

  try {
    if (localStorage.getItem("velomusic.sidebarCollapsed") === "1") {
      applySidebarCollapsed(true);
    }
  } catch (_) {}

  btnSidebarToggle?.addEventListener("click", () => {
    applySidebarCollapsed(!sidebar.classList.contains("collapsed"));
  });

  function updateNavButtons() {
    if (btnNavBack) btnNavBack.disabled = navIndex <= 0;
    if (btnNavForward) btnNavForward.disabled = navIndex >= navHistory.length - 1;
  }

  function setArtistBackground(url) {
    if (!artistBgImg) return;
    if (url) {
      wallpaperLayer?.classList.remove("hidden");
      artistBgImg.classList.remove("hidden");
      window.__veloRenderBlurredBg?.(
        artistBgImg,
        url,
        { blurPx: 36, saturate: 1.45, brightness: 0.54 },
        () => artistBgImg.classList.add("loaded"),
      );
    } else {
      artistBgImg.classList.remove("loaded");
      artistBgImg.classList.add("hidden");
    }
  }

  function triggerViewEnter(el) {
    if (!el) return;
    el.classList.remove("view-enter");
    void el.offsetWidth;
    el.classList.add("view-enter");
  }

  function switchView(view, { pushHistory = true } = {}) {
    if (typeof npOpen !== "undefined" && npOpen) {
      closeNowPlaying();
    }
    if (pushHistory && view !== navHistory[navIndex]) {
      navHistory.splice(navIndex + 1);
      navHistory.push(view);
      navIndex = navHistory.length - 1;
    }
    activeView = view;
    const isArtist = view.startsWith("artist:");
    for (const btn of sidebarItems) {
      btn.classList.toggle("active", !isArtist && btn.dataset.view === view);
    }
    loadDesktopWallpaper();
    if (!isArtist) {
      setArtistBackground(null);
    }
    if (view === "home") {
      searchView?.classList.add("hidden");
      artistView?.classList.add("hidden");
      playlistsView?.classList.add("hidden");
      statsView?.classList.add("hidden");
      showHomeGreeting(userName, userAvatarUrl);
    } else if (view === "search") {
      homeGreetingView.classList.add("hidden");
      artistView?.classList.add("hidden");
      playlistsView?.classList.add("hidden");
      statsView?.classList.add("hidden");
      searchView?.classList.remove("hidden");
      triggerViewEnter(searchView);
      if (!searchPageInput?.value.trim()) {
        renderBrowseTiles();
      }
      setTimeout(() => searchPageInput?.focus(), 60);
    } else if (view === "playlists") {
      activeAlbumData = null;
      if (pushHistory) activePlaylistId = null;
      homeGreetingView.classList.add("hidden");
      searchView?.classList.add("hidden");
      artistView?.classList.add("hidden");
      statsView?.classList.add("hidden");
      playlistsView?.classList.remove("hidden");
      triggerViewEnter(playlistsView);
      if (typeof loadAndRenderPlaylists === "function") loadAndRenderPlaylists();
    } else if (view === "stats") {
      homeGreetingView.classList.add("hidden");
      searchView?.classList.add("hidden");
      artistView?.classList.add("hidden");
      playlistsView?.classList.add("hidden");
      statsView?.classList.remove("hidden");
      triggerViewEnter(statsView);
      if (typeof loadAndRenderStats === "function") loadAndRenderStats();
    } else if (view === "album") {
      homeGreetingView.classList.add("hidden");
      searchView?.classList.add("hidden");
      artistView?.classList.add("hidden");
      statsView?.classList.add("hidden");
      playlistsView?.classList.remove("hidden");
      triggerViewEnter(playlistsView);
    } else if (isArtist) {
      homeGreetingView.classList.add("hidden");
      searchView?.classList.add("hidden");
      playlistsView?.classList.add("hidden");
      statsView?.classList.add("hidden");
      artistView?.classList.remove("hidden");
      triggerViewEnter(artistView);
      if (!pushHistory) {
        const bid = view.slice("artist:".length);
        loadAndRenderArtist(bid);
      }
    } else {
      homeGreetingView.classList.add("hidden");
      searchView?.classList.add("hidden");
      artistView?.classList.add("hidden");
      playlistsView?.classList.add("hidden");
      statsView?.classList.add("hidden");
    }
    updateNavButtons();
  }

  btnNavBack?.addEventListener("click", () => {
    if (navIndex > 0) {
      navIndex--;
      switchView(navHistory[navIndex], { pushHistory: false });
    }
  });

  btnNavForward?.addEventListener("click", () => {
    if (navIndex < navHistory.length - 1) {
      navIndex++;
      switchView(navHistory[navIndex], { pushHistory: false });
    }
  });

  for (const btn of sidebarItems) {
    btn.addEventListener("click", () => {
      const view = btn.dataset.view || "home";
      if (view === "settings") {
        if (typeof openSettingsModal === "function") openSettingsModal();
        return;
      }
      switchView(view);
    });
  }

  function loadDesktopWallpaper() {
    if (wallpaperLayer) wallpaperLayer.classList.add("hidden");
  }

  function renderHomeAvatar(name, avatarUrl) {
    const initial = (name || "V").trim().charAt(0).toUpperCase() || "V";
    homeAvatarFallback.textContent = initial;
    if (avatarUrl) {
      homeAvatarImg.onload = () => {
        homeAvatarImg.classList.remove("hidden");
        homeAvatarFallback.classList.add("hidden");
      };
      homeAvatarImg.onerror = () => {
        homeAvatarImg.classList.add("hidden");
        homeAvatarFallback.classList.remove("hidden");
      };
      homeAvatarImg.src = avatarUrl;
    } else {
      homeAvatarImg.classList.add("hidden");
      homeAvatarFallback.classList.remove("hidden");
    }
  }

  function getTimeGreeting(name) {
    const hour = new Date().getHours();
    let prefix = "Good night";
    if (hour >= 5 && hour < 12) prefix = "Good morning";
    else if (hour >= 12 && hour < 17) prefix = "Good afternoon";
    else if (hour >= 17 && hour < 21) prefix = "Good evening";
    return name ? `${prefix}, ${name}` : prefix;
  }

  function showHomeGreeting(name, avatarUrl) {
    loadDesktopWallpaper();
    renderHomeAvatar(name, avatarUrl);
    homeGreetingText.textContent = getTimeGreeting(name);
    homeGreetingView.classList.remove("hidden");
    homeGreetingView.classList.remove("greeting-enter");
    void homeGreetingView.offsetWidth;
    homeGreetingView.classList.add("greeting-enter");
    ensureHomeFeedLoaded();
  }

