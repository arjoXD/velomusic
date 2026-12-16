  // --- Limusic-Style Settings Modal Controller ---
  const SETTINGS_TAB_META = {
    general: { title: "General", sub: "Account, profile and how VeloMusic starts." },
    appearance: { title: "Appearance", sub: "Background style, blur and animated covers." },
    playback: { title: "Playback", sub: "Autoplay, shuffle and repeat behavior." },
    lyrics: { title: "Lyrics", sub: "Glow, text size and synced lyric providers." },
    shortcuts: { title: "Hotkeys", sub: "Keyboard shortcuts and Windows media controls." },
    discord: { title: "Discord", sub: "Show what you're listening to on your Discord profile." },
    scrobbling: { title: "Scrobbling", sub: "Sync your listening history with ListenBrainz and Last.fm." },
    storage: { title: "Data & storage", sub: "Home feed cache and recommendations." },
    about: { title: "About", sub: "Version and engine details." },
  };
  let activeSettingsTab = "general";

  const settingsNav = document.getElementById("settings-nav");
  const settingsPaneTitle = document.getElementById("settings-pane-title");
  const settingsPaneSub = document.getElementById("settings-pane-sub");
  const settingsCloseBtn = document.getElementById("settings-close-btn");
  const settingsSearchInput = document.getElementById("settings-search-input");
  const settingsModalBody = document.getElementById("settings-modal-body");

  function setSettingsTab(tab) {
    activeSettingsTab = tab;
    if (settingsNav) {
      for (const btn of settingsNav.querySelectorAll(".settings-nav-item")) {
        btn.classList.toggle("active", btn.dataset.tab === tab);
      }
    }
    const meta = SETTINGS_TAB_META[tab] || SETTINGS_TAB_META.general;
    if (settingsPaneTitle) settingsPaneTitle.textContent = meta.title;
    if (settingsPaneSub) settingsPaneSub.textContent = meta.sub;
    if (settingsModalBody) {
      for (const pane of settingsModalBody.querySelectorAll(".settings-tab-pane")) {
        pane.classList.toggle("hidden", pane.dataset.pane !== tab);
      }
      for (const group of settingsModalBody.querySelectorAll(".settings-group")) {
        group.classList.remove("hidden");
      }
      for (const row of settingsModalBody.querySelectorAll(".settings-row")) {
        row.classList.remove("hidden");
      }
      for (const div of settingsModalBody.querySelectorAll(".settings-divider")) {
        div.classList.remove("hidden");
      }
      settingsModalBody.scrollTop = 0;
    }
  }

  function openSettingsModal() {
    if (!settingsModal) return;
    settingsModal.classList.remove("hidden");
    if (settingsSearchInput) settingsSearchInput.value = "";
    setSettingsTab(activeSettingsTab);
    syncSettingsUI();
  }

  function closeSettingsModal() {
    settingsModal?.classList.add("hidden");
  }

  settingsCloseBtn?.addEventListener("click", closeSettingsModal);
  settingsModal?.addEventListener("click", (e) => {
    if (e.target === settingsModal) closeSettingsModal();
  });

  settingsNav?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-nav-item");
    if (!btn) return;
    if (settingsSearchInput) settingsSearchInput.value = "";
    setSettingsTab(btn.dataset.tab || "general");
  });

  settingsSearchInput?.addEventListener("input", () => {
    const q = settingsSearchInput.value.trim().toLowerCase();
    if (!q) {
      setSettingsTab(activeSettingsTab);
      return;
    }
    if (settingsPaneTitle) settingsPaneTitle.textContent = "Search results";
    if (settingsPaneSub) settingsPaneSub.textContent = `Matching "${settingsSearchInput.value.trim()}"`;
    if (!settingsModalBody) return;
    for (const pane of settingsModalBody.querySelectorAll(".settings-tab-pane")) {
      let paneHasMatch = false;
      for (const group of pane.querySelectorAll(".settings-group")) {
        let groupHasMatch = false;
        for (const row of group.querySelectorAll(".settings-row")) {
          const hit = (row.textContent || "").toLowerCase().includes(q);
          row.classList.toggle("hidden", !hit);
          if (hit) groupHasMatch = true;
        }
        for (const div of group.querySelectorAll(".settings-divider")) {
          div.classList.add("hidden");
        }
        group.classList.toggle("hidden", !groupHasMatch);
        if (groupHasMatch) paneHasMatch = true;
      }
      pane.classList.toggle("hidden", !paneHasMatch);
    }
  });

  document.addEventListener("keydown", (e) => {
    if (!settingsModal || settingsModal.classList.contains("hidden")) return;
    if (e.key === "Escape") {
      closeSettingsModal();
    } else if (e.key === "/" && document.activeElement !== settingsSearchInput && document.activeElement?.tagName !== "INPUT") {
      e.preventDefault();
      settingsSearchInput?.focus();
    }
  });

  const settingsNameInput = document.getElementById("settings-name-input");
  const settingsBtnSaveName = document.getElementById("settings-btn-save-name");
  const settingsBtnSignin = document.getElementById("settings-btn-signin");
  const settingsBtnSyncAvatar = document.getElementById("settings-btn-sync-avatar");
  const settingsAvatarImg = document.getElementById("settings-avatar-img");
  const settingsAvatarFallback = document.getElementById("settings-avatar-fallback");
  const settingsAccountStatus = document.getElementById("settings-account-status");
  const settingsAccountSub = document.getElementById("settings-account-sub");

  const settingsToggleAutoplay = document.getElementById("settings-toggle-autoplay");
  const settingsToggleShuffle = document.getElementById("settings-toggle-shuffle");
  const settingsRepeatGroup = document.getElementById("settings-repeat-group");
  const settingsToggleAnimCovers = document.getElementById("settings-toggle-anim-covers");
  const settingsToggleLyricGlow = document.getElementById("settings-toggle-lyric-glow");
  const settingsLyricSizeGroup = document.getElementById("settings-lyric-size-group");
  const settingsBgModeGroup = document.getElementById("settings-bg-mode-group");
  const settingsBlurRange = document.getElementById("settings-blur-range");
  const settingsBlurValue = document.getElementById("settings-blur-value");
  const settingsBtnRefreshFeed = document.getElementById("settings-btn-refresh-feed");
  const settingsSavedPill = document.getElementById("settings-saved-pill");

  let settingsSavedTimer = null;
  function flashSettingsSaved() {
    if (!settingsSavedPill) return;
    settingsSavedPill.classList.remove("hidden");
    clearTimeout(settingsSavedTimer);
    settingsSavedTimer = setTimeout(() => settingsSavedPill.classList.add("hidden"), 1600);
  }

  const settingsAccentGroup = document.getElementById("settings-accent-group");
  const settingsDensityGroup = document.getElementById("settings-density-group");
  const settingsCardRadiusRange = document.getElementById("settings-card-radius-range");
  const settingsCardRadiusVal = document.getElementById("settings-card-radius-val");
  const settingsToggleHoverLift = document.getElementById("settings-toggle-hover-lift");
  const settingsToggleReduceMotion = document.getElementById("settings-toggle-reduce-motion");
  const settingsBrightnessRange = document.getElementById("settings-brightness-range");
  const settingsBrightnessVal = document.getElementById("settings-brightness-val");
  const settingsSaturationRange = document.getElementById("settings-saturation-range");
  const settingsSaturationVal = document.getElementById("settings-saturation-val");
  const settingsToggleVignette = document.getElementById("settings-toggle-vignette");
  const settingsSidebarWidthRange = document.getElementById("settings-sidebar-width-range");
  const settingsSidebarWidthVal = document.getElementById("settings-sidebar-width-val");
  const settingsToggleGreeting = document.getElementById("settings-toggle-greeting");
  const settingsToggleAvatar = document.getElementById("settings-toggle-avatar");
  const settingsToggleMoods = document.getElementById("settings-toggle-moods");
  const settingsPlayerCoverGroup = document.getElementById("settings-player-cover-group");
  const settingsToggleTimeRemaining = document.getElementById("settings-toggle-time-remaining");
  const settingsNpRadiusRange = document.getElementById("settings-np-radius-range");
  const settingsNpRadiusVal = document.getElementById("settings-np-radius-val");
  const settingsLyricAlignGroup = document.getElementById("settings-lyric-align-group");
  const settingsBtnResetAppearance = document.getElementById("settings-btn-reset-appearance");
  const settingsToggleHotkeys = document.getElementById("settings-toggle-hotkeys");
  const settingsToggleResumeLast = document.getElementById("settings-toggle-resume-last");
  const settingsToggleResumeAutoplay = document.getElementById("settings-toggle-resume-autoplay");
  const settingsStartupPageGroup = document.getElementById("settings-startup-page-group");
  const settingsToggleWindowTitle = document.getElementById("settings-toggle-window-title");
  const settingsToggleDiscord = document.getElementById("settings-toggle-discord");
  const settingsDiscordAppId = document.getElementById("settings-discord-appid");
  const settingsBtnDiscordConnect = document.getElementById("settings-btn-discord-connect");
  const settingsDiscordStatus = document.getElementById("settings-discord-status");

  const APP_LOGO_SVGS = {
    eq: (s) => `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="currentColor"><rect x="4" y="12" width="4" height="8" rx="1.5"/><rect x="10" y="5" width="4" height="15" rx="1.5"/><rect x="16" y="9" width="4" height="11" rx="1.5"/></svg>`,
    headphones: (s) => `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="none"><path d="M4 14v-2a8 8 0 0 1 16 0v2" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/><rect x="2.8" y="13" width="3.2" height="5.5" rx="1.4" fill="currentColor"/><rect x="18" y="13" width="3.2" height="5.5" rx="1.4" fill="currentColor"/><circle cx="12" cy="10.2" r="2.6" fill="currentColor"/><path d="M7.5 19.5c.9-2.2 2.6-3.3 4.5-3.3s3.6 1.1 4.5 3.3" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>`,
    note: (s) => `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="none"><path d="M9 17.5V5.5l10-2v12" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/><circle cx="6.5" cy="17.5" r="2.5" fill="currentColor"/><circle cx="16.5" cy="15.5" r="2.5" fill="currentColor"/></svg>`,
    vinyl: (s) => `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="2.1"/><circle cx="12" cy="12" r="3" fill="currentColor"/></svg>`,
  };

  function applyAppLogo() {
    const id = localStorage.getItem("velomusic.logo") || "vinyl";
    const mk = APP_LOGO_SVGS[id] || APP_LOGO_SVGS.vinyl;
    const badge = document.querySelector(".brand-badge");
    if (badge) {
      badge.style.paddingBottom = "0";
      badge.style.alignItems = "center";
      badge.style.color = "#0d0d0f";
      badge.innerHTML = mk(12);
    }
    const loader = document.querySelector(".app-loading-logo");
    if (loader) {
      loader.style.paddingBottom = "0";
      loader.style.alignItems = "center";
      loader.style.color = "#0d0d0f";
      loader.innerHTML = mk(28);
    }
    const logoGroup = document.getElementById("settings-logo-group");
    if (logoGroup) {
      for (const b of logoGroup.querySelectorAll(".settings-logo-btn")) {
        b.classList.toggle("active", b.dataset.logo === id);
      }
    }
  }

  document.getElementById("settings-logo-group")?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-logo-btn");
    if (!btn) return;
    localStorage.setItem("velomusic.logo", btn.dataset.logo || "eq");
    applyAppLogo();
    flashSettingsSaved();
  });

  function applyAppearancePrefs() {
    applyAppLogo();
    const root = document.documentElement;
    const accent = localStorage.getItem("velomusic.accent") || "#1db954";
    root.style.setProperty("--accent", accent);

    const density = localStorage.getItem("velomusic.density") || "default";
    document.body.classList.toggle("density-compact", density === "compact");
    document.body.classList.toggle("density-spacious", density === "spacious");

    const cardRadius = localStorage.getItem("velomusic.cardRadius") || "12";
    root.style.setProperty("--card-radius", `${cardRadius}px`);

    const npRadius = localStorage.getItem("velomusic.npRadius") || "18";
    root.style.setProperty("--np-cover-radius", `${npRadius}px`);

    const playerSize = localStorage.getItem("velomusic.playerCoverSize") || "52";
    root.style.setProperty("--player-cover-size", `${playerSize}px`);

    const sidebarWidth = localStorage.getItem("velomusic.sidebarWidth") || "220";
    root.style.setProperty("--sidebar-width", `${sidebarWidth}px`);

    const hoverLift = localStorage.getItem("velomusic.hoverLift") !== "0";
    document.body.classList.toggle("no-hover-lift", !hoverLift);

    const reduceMotion = localStorage.getItem("velomusic.reduceMotion") === "1";
    document.body.classList.toggle("reduce-motion", reduceMotion);

    const vignette = localStorage.getItem("velomusic.vignette") !== "0";
    document.body.classList.toggle("no-vignette", !vignette);

    const showGreeting = localStorage.getItem("velomusic.showGreeting") !== "0";
    document.body.classList.toggle("hide-greeting", !showGreeting);

    const showAvatar = localStorage.getItem("velomusic.showAvatar") !== "0";
    document.body.classList.toggle("hide-avatar", !showAvatar);

    const showMoods = localStorage.getItem("velomusic.showMoods") !== "0";
    document.body.classList.toggle("hide-moods", !showMoods);

    const lyricAlign = localStorage.getItem("velomusic.lyricAlign") || "left";
    document.body.classList.toggle("lyrics-center", lyricAlign === "center");

    const lyricGlow = localStorage.getItem("velomusic.lyricGlow") !== "0";
    document.body.classList.toggle("no-lyric-glow", !lyricGlow);

    const lyricScale = localStorage.getItem("velomusic.lyricSize") || "1";
    root.style.setProperty("--lyric-scale", lyricScale);

    const bgMode = localStorage.getItem("velomusic.bgMode") || "wallpaper";
    document.body.classList.toggle("bg-pure-dark", bgMode === "dark");
    if (wallpaperBg) {
      const blurPx = Number(localStorage.getItem("velomusic.bgBlur") || "68");
      const bright = Number(localStorage.getItem("velomusic.bgBright") || "60") / 100;
      const sat = Number(localStorage.getItem("velomusic.bgSat") || "120") / 100;
      let bgSrc = null;
      if (bgMode === "ambient" && state.currentItem?.thumbnail_url) {
        wallpaperLayer?.classList.remove("hidden");
        bgSrc = state.currentItem.thumbnail_url;
      } else if (bgMode === "wallpaper" && wallpaperDataUrl) {
        bgSrc = wallpaperDataUrl;
      }
      if (bgSrc) {
        window.__veloRenderBlurredBg?.(
          wallpaperBg,
          bgSrc,
          { blurPx, saturate: sat, brightness: bright },
          () => wallpaperBg.classList.add("loaded"),
        );
      }
    }
  }

  async function syncSettingsUI() {
    try {
      const prof = await invoke("get_profile");
      if (prof) {
        if (settingsNameInput) settingsNameInput.value = prof.name || "";
        const initial = (prof.name || "V").trim().charAt(0).toUpperCase() || "V";
        if (settingsAvatarFallback) settingsAvatarFallback.textContent = initial;
        if (prof.avatar_url && settingsAvatarImg) {
          settingsAvatarImg.src = prof.avatar_url;
          settingsAvatarImg.classList.remove("hidden");
          settingsAvatarFallback?.classList.add("hidden");
        } else {
          settingsAvatarImg?.classList.add("hidden");
          settingsAvatarFallback?.classList.remove("hidden");
        }
        if (settingsAccountStatus) {
          settingsAccountStatus.textContent = prof.google_signed_in
            ? "YouTube Music • Connected"
            : "YouTube Music • Not Signed In";
        }
        if (settingsAccountSub) {
          settingsAccountSub.textContent = prof.google_signed_in
            ? "History sync & personalized feed active"
            : "Sign in to sync your avatar, feed, and play history";
        }
        if (settingsBtnSignin) {
          settingsBtnSignin.textContent = prof.google_signed_in ? "Switch Account" : "Sign In";
        }
      }
    } catch (_) {}

    try {
      const ap = await invoke("get_autoplay");
      if (settingsToggleAutoplay) settingsToggleAutoplay.checked = !!ap;
    } catch (_) {}

    if (settingsToggleShuffle) settingsToggleShuffle.checked = !!state.shuffle;
    if (settingsRepeatGroup) {
      for (const b of settingsRepeatGroup.querySelectorAll(".settings-seg-btn")) {
        b.classList.toggle("active", b.dataset.repeat === state.repeat);
      }
    }

    if (settingsToggleAnimCovers) {
      settingsToggleAnimCovers.checked = localStorage.getItem("velomusic.animCovers") !== "0";
    }
    if (settingsToggleLyricGlow) {
      settingsToggleLyricGlow.checked = localStorage.getItem("velomusic.lyricGlow") !== "0";
    }

    const lyricScale = localStorage.getItem("velomusic.lyricSize") || "1";
    if (settingsLyricSizeGroup) {
      for (const b of settingsLyricSizeGroup.querySelectorAll(".settings-seg-btn")) {
        b.classList.toggle("active", b.dataset.size === lyricScale);
      }
    }

    const bgMode = localStorage.getItem("velomusic.bgMode") || "wallpaper";
    if (settingsBgModeGroup) {
      for (const b of settingsBgModeGroup.querySelectorAll(".settings-seg-btn")) {
        b.classList.toggle("active", b.dataset.bg === bgMode);
      }
    }

    const blurPx = localStorage.getItem("velomusic.bgBlur") || "68";
    if (settingsBlurRange) settingsBlurRange.value = blurPx;
    if (settingsBlurValue) settingsBlurValue.textContent = `${blurPx}px`;

    const accent = localStorage.getItem("velomusic.accent") || "#1db954";
    if (settingsAccentGroup) {
      for (const b of settingsAccentGroup.querySelectorAll(".settings-swatch")) {
        b.classList.toggle("active", b.dataset.accent === accent);
      }
    }

    const density = localStorage.getItem("velomusic.density") || "default";
    if (settingsDensityGroup) {
      for (const b of settingsDensityGroup.querySelectorAll(".settings-seg-btn")) {
        b.classList.toggle("active", b.dataset.density === density);
      }
    }

    const cardRadius = localStorage.getItem("velomusic.cardRadius") || "12";
    if (settingsCardRadiusRange) settingsCardRadiusRange.value = cardRadius;
    if (settingsCardRadiusVal) settingsCardRadiusVal.textContent = `${cardRadius}px`;

    if (settingsToggleHoverLift) {
      settingsToggleHoverLift.checked = localStorage.getItem("velomusic.hoverLift") !== "0";
    }
    if (settingsToggleReduceMotion) {
      settingsToggleReduceMotion.checked = localStorage.getItem("velomusic.reduceMotion") === "1";
    }

    const bright = localStorage.getItem("velomusic.bgBright") || "60";
    if (settingsBrightnessRange) settingsBrightnessRange.value = bright;
    if (settingsBrightnessVal) settingsBrightnessVal.textContent = `${bright}%`;

    const sat = localStorage.getItem("velomusic.bgSat") || "120";
    if (settingsSaturationRange) settingsSaturationRange.value = sat;
    if (settingsSaturationVal) settingsSaturationVal.textContent = `${sat}%`;

    if (settingsToggleVignette) {
      settingsToggleVignette.checked = localStorage.getItem("velomusic.vignette") !== "0";
    }

    const sidebarWidth = localStorage.getItem("velomusic.sidebarWidth") || "220";
    if (settingsSidebarWidthRange) settingsSidebarWidthRange.value = sidebarWidth;
    if (settingsSidebarWidthVal) settingsSidebarWidthVal.textContent = `${sidebarWidth}px`;

    if (settingsToggleGreeting) {
      settingsToggleGreeting.checked = localStorage.getItem("velomusic.showGreeting") !== "0";
    }
    if (settingsToggleAvatar) {
      settingsToggleAvatar.checked = localStorage.getItem("velomusic.showAvatar") !== "0";
    }
    if (settingsToggleMoods) {
      settingsToggleMoods.checked = localStorage.getItem("velomusic.showMoods") !== "0";
    }

    const playerSize = localStorage.getItem("velomusic.playerCoverSize") || "52";
    if (settingsPlayerCoverGroup) {
      for (const b of settingsPlayerCoverGroup.querySelectorAll(".settings-seg-btn")) {
        b.classList.toggle("active", b.dataset.psize === playerSize);
      }
    }

    if (settingsToggleTimeRemaining) {
      settingsToggleTimeRemaining.checked = localStorage.getItem("velomusic.timeRemaining") === "1";
    }

    const npRadius = localStorage.getItem("velomusic.npRadius") || "18";
    if (settingsNpRadiusRange) settingsNpRadiusRange.value = npRadius;
    if (settingsNpRadiusVal) settingsNpRadiusVal.textContent = `${npRadius}px`;

    const lyricAlign = localStorage.getItem("velomusic.lyricAlign") || "left";
    if (settingsLyricAlignGroup) {
      for (const b of settingsLyricAlignGroup.querySelectorAll(".settings-seg-btn")) {
        b.classList.toggle("active", b.dataset.align === lyricAlign);
      }
    }

    if (settingsToggleHotkeys) {
      settingsToggleHotkeys.checked = localStorage.getItem("velomusic.hotkeys") !== "0";
    }
    if (settingsToggleResumeLast) {
      settingsToggleResumeLast.checked = localStorage.getItem("velomusic.resumeLast") !== "0";
    }
    if (settingsToggleResumeAutoplay) {
      settingsToggleResumeAutoplay.checked = localStorage.getItem("velomusic.resumeAutoPlay") === "1";
    }
    const startPage = localStorage.getItem("velomusic.startupPage") || "home";
    if (settingsStartupPageGroup) {
      for (const b of settingsStartupPageGroup.querySelectorAll(".settings-seg-btn")) {
        b.classList.toggle("active", b.dataset.start === startPage);
      }
    }
    if (settingsToggleWindowTitle) {
      settingsToggleWindowTitle.checked = localStorage.getItem("velomusic.windowTitle") !== "0";
    }
    const DEFAULT_DISCORD_APP_ID = "1515050360706830519";
    const discEnabled = localStorage.getItem("velomusic.discordEnabled") !== "0";
    const discId = localStorage.getItem("velomusic.discordAppId") || DEFAULT_DISCORD_APP_ID;
    if (settingsToggleDiscord) settingsToggleDiscord.checked = discEnabled;
    if (settingsDiscordAppId) settingsDiscordAppId.value = discId;

    const lbEnabled = document.getElementById("settings-toggle-lb");
    const lbToken = document.getElementById("settings-lb-token");
    const lfmEnabled = document.getElementById("settings-toggle-lfm");
    const lfmKey = document.getElementById("settings-lfm-key");
    const lfmSecret = document.getElementById("settings-lfm-secret");
    const lfmSk = document.getElementById("settings-lfm-sk");
    if (lbEnabled) lbEnabled.checked = localStorage.getItem("velomusic.lbEnabled") === "1";
    if (lbToken) lbToken.value = localStorage.getItem("velomusic.lbToken") || "";
    if (lfmEnabled) lfmEnabled.checked = localStorage.getItem("velomusic.lfmEnabled") === "1";
    if (lfmKey) lfmKey.value = localStorage.getItem("velomusic.lfmKey") || "";
    if (lfmSecret) lfmSecret.value = localStorage.getItem("velomusic.lfmSecret") || "";
    if (lfmSk) lfmSk.value = localStorage.getItem("velomusic.lfmSk") || "";
    if (settingsDiscordStatus) {
      if (!discEnabled) {
        settingsDiscordStatus.textContent = "Disabled";
      } else if (!discId) {
        settingsDiscordStatus.textContent = "Missing App ID";
      } else {
        invoke("get_discord_rpc_connected")
          .then((ok) => {
            if (settingsDiscordStatus) {
              settingsDiscordStatus.textContent = ok ? "Connected" : "Waiting for Discord";
            }
          })
          .catch(() => {});
      }
    }
  }

  settingsBtnSaveName?.addEventListener("click", async () => {
    const newName = settingsNameInput?.value.trim();
    if (!newName) return;
    try {
      const prof = await invoke("get_profile");
      await invoke("save_profile", {
        name: newName,
        googleSignedIn: !!prof?.google_signed_in,
        avatarUrl: prof?.avatar_url || null,
      });
      userName = newName;
      flashSettingsSaved();
    } catch (_) {}
  });

  settingsBtnSignin?.addEventListener("click", async () => {
    try {
      await invoke("open_google_signin");
    } catch (_) {}
  });

  settingsBtnSyncAvatar?.addEventListener("click", async () => {
    if (settingsBtnSyncAvatar) settingsBtnSyncAvatar.textContent = "Syncing...";
    try {
      const url = await invoke("sync_youtube_avatar");
      if (url) userAvatarUrl = url;
      await syncSettingsUI();
      flashSettingsSaved();
    } catch (_) {}
    if (settingsBtnSyncAvatar) settingsBtnSyncAvatar.textContent = "Sync";
  });

  settingsToggleAutoplay?.addEventListener("change", async () => {
    const enabled = !!settingsToggleAutoplay.checked;
    try {
      await invoke("set_autoplay", { enabled });
      if (npAutoplayToggle) npAutoplayToggle.checked = enabled;
      flashSettingsSaved();
    } catch (_) {}
  });

  settingsToggleShuffle?.addEventListener("change", async () => {
    const enabled = !!settingsToggleShuffle.checked;
    try {
      await invoke("set_shuffle", { enabled });
      flashSettingsSaved();
    } catch (_) {}
  });

  settingsRepeatGroup?.addEventListener("click", async (e) => {
    const btn = e.target.closest(".settings-seg-btn");
    if (!btn) return;
    const mode = btn.dataset.repeat || "Off";
    for (const b of settingsRepeatGroup.querySelectorAll(".settings-seg-btn")) {
      b.classList.toggle("active", b === btn);
    }
    try {
      await invoke("set_repeat", { mode });
      flashSettingsSaved();
    } catch (_) {}
  });

  settingsToggleAnimCovers?.addEventListener("change", () => {
    localStorage.setItem("velomusic.animCovers", settingsToggleAnimCovers.checked ? "1" : "0");
    if (!settingsToggleAnimCovers.checked && npCoverVideo) {
      npCoverVideo.classList.remove("ready");
      npCoverVideo.classList.add("hidden");
      npCoverVideo.pause();
    }
    flashSettingsSaved();
  });

  settingsToggleLyricGlow?.addEventListener("change", () => {
    localStorage.setItem("velomusic.lyricGlow", settingsToggleLyricGlow.checked ? "1" : "0");
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsLyricSizeGroup?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-seg-btn");
    if (!btn) return;
    const size = btn.dataset.size || "1";
    localStorage.setItem("velomusic.lyricSize", size);
    for (const b of settingsLyricSizeGroup.querySelectorAll(".settings-seg-btn")) {
      b.classList.toggle("active", b === btn);
    }
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsBgModeGroup?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-seg-btn");
    if (!btn) return;
    const mode = btn.dataset.bg || "wallpaper";
    localStorage.setItem("velomusic.bgMode", mode);
    for (const b of settingsBgModeGroup.querySelectorAll(".settings-seg-btn")) {
      b.classList.toggle("active", b === btn);
    }
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsBlurRange?.addEventListener("input", () => {
    const val = settingsBlurRange.value;
    localStorage.setItem("velomusic.bgBlur", val);
    if (settingsBlurValue) settingsBlurValue.textContent = `${val}px`;
    applyAppearancePrefs();
  });

  settingsAccentGroup?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-swatch");
    if (!btn) return;
    const accent = btn.dataset.accent || "#1db954";
    localStorage.setItem("velomusic.accent", accent);
    for (const b of settingsAccentGroup.querySelectorAll(".settings-swatch")) {
      b.classList.toggle("active", b === btn);
    }
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsDensityGroup?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-seg-btn");
    if (!btn) return;
    localStorage.setItem("velomusic.density", btn.dataset.density || "default");
    for (const b of settingsDensityGroup.querySelectorAll(".settings-seg-btn")) {
      b.classList.toggle("active", b === btn);
    }
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsCardRadiusRange?.addEventListener("input", () => {
    const val = settingsCardRadiusRange.value;
    localStorage.setItem("velomusic.cardRadius", val);
    if (settingsCardRadiusVal) settingsCardRadiusVal.textContent = `${val}px`;
    applyAppearancePrefs();
  });

  settingsToggleHoverLift?.addEventListener("change", () => {
    localStorage.setItem("velomusic.hoverLift", settingsToggleHoverLift.checked ? "1" : "0");
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsToggleReduceMotion?.addEventListener("change", () => {
    localStorage.setItem("velomusic.reduceMotion", settingsToggleReduceMotion.checked ? "1" : "0");
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsBrightnessRange?.addEventListener("input", () => {
    const val = settingsBrightnessRange.value;
    localStorage.setItem("velomusic.bgBright", val);
    if (settingsBrightnessVal) settingsBrightnessVal.textContent = `${val}%`;
    applyAppearancePrefs();
  });

  settingsSaturationRange?.addEventListener("input", () => {
    const val = settingsSaturationRange.value;
    localStorage.setItem("velomusic.bgSat", val);
    if (settingsSaturationVal) settingsSaturationVal.textContent = `${val}%`;
    applyAppearancePrefs();
  });

  settingsToggleVignette?.addEventListener("change", () => {
    localStorage.setItem("velomusic.vignette", settingsToggleVignette.checked ? "1" : "0");
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsSidebarWidthRange?.addEventListener("input", () => {
    const val = settingsSidebarWidthRange.value;
    localStorage.setItem("velomusic.sidebarWidth", val);
    if (settingsSidebarWidthVal) settingsSidebarWidthVal.textContent = `${val}px`;
    applyAppearancePrefs();
  });

  settingsToggleGreeting?.addEventListener("change", () => {
    localStorage.setItem("velomusic.showGreeting", settingsToggleGreeting.checked ? "1" : "0");
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsToggleAvatar?.addEventListener("change", () => {
    localStorage.setItem("velomusic.showAvatar", settingsToggleAvatar.checked ? "1" : "0");
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsToggleMoods?.addEventListener("change", () => {
    localStorage.setItem("velomusic.showMoods", settingsToggleMoods.checked ? "1" : "0");
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsPlayerCoverGroup?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-seg-btn");
    if (!btn) return;
    localStorage.setItem("velomusic.playerCoverSize", btn.dataset.psize || "52");
    for (const b of settingsPlayerCoverGroup.querySelectorAll(".settings-seg-btn")) {
      b.classList.toggle("active", b === btn);
    }
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsToggleTimeRemaining?.addEventListener("change", () => {
    localStorage.setItem("velomusic.timeRemaining", settingsToggleTimeRemaining.checked ? "1" : "0");
    renderPlayer();
    flashSettingsSaved();
  });

  settingsNpRadiusRange?.addEventListener("input", () => {
    const val = settingsNpRadiusRange.value;
    localStorage.setItem("velomusic.npRadius", val);
    if (settingsNpRadiusVal) settingsNpRadiusVal.textContent = `${val}px`;
    applyAppearancePrefs();
  });

  settingsLyricAlignGroup?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-seg-btn");
    if (!btn) return;
    localStorage.setItem("velomusic.lyricAlign", btn.dataset.align || "left");
    for (const b of settingsLyricAlignGroup.querySelectorAll(".settings-seg-btn")) {
      b.classList.toggle("active", b === btn);
    }
    applyAppearancePrefs();
    flashSettingsSaved();
  });

  settingsBtnResetAppearance?.addEventListener("click", () => {
    for (const key of [
      "velomusic.accent",
      "velomusic.density",
      "velomusic.cardRadius",
      "velomusic.npRadius",
      "velomusic.playerCoverSize",
      "velomusic.sidebarWidth",
      "velomusic.hoverLift",
      "velomusic.reduceMotion",
      "velomusic.vignette",
      "velomusic.showGreeting",
      "velomusic.showAvatar",
      "velomusic.showMoods",
      "velomusic.lyricAlign",
      "velomusic.bgMode",
      "velomusic.bgBlur",
      "velomusic.bgBright",
      "velomusic.bgSat",
      "velomusic.animCovers",
      "velomusic.timeRemaining",
    ]) {
      localStorage.removeItem(key);
    }
    applyAppearancePrefs();
    syncSettingsUI();
    flashSettingsSaved();
  });

  settingsToggleHotkeys?.addEventListener("change", () => {
    localStorage.setItem("velomusic.hotkeys", settingsToggleHotkeys.checked ? "1" : "0");
    flashSettingsSaved();
  });

  settingsToggleResumeLast?.addEventListener("change", () => {
    localStorage.setItem("velomusic.resumeLast", settingsToggleResumeLast.checked ? "1" : "0");
    flashSettingsSaved();
  });

  settingsToggleResumeAutoplay?.addEventListener("change", () => {
    localStorage.setItem("velomusic.resumeAutoPlay", settingsToggleResumeAutoplay.checked ? "1" : "0");
    flashSettingsSaved();
  });

  settingsStartupPageGroup?.addEventListener("click", (e) => {
    const btn = e.target.closest(".settings-seg-btn");
    if (!btn) return;
    localStorage.setItem("velomusic.startupPage", btn.dataset.start || "home");
    for (const b of settingsStartupPageGroup.querySelectorAll(".settings-seg-btn")) {
      b.classList.toggle("active", b === btn);
    }
    flashSettingsSaved();
  });

  settingsToggleWindowTitle?.addEventListener("change", () => {
    localStorage.setItem("velomusic.windowTitle", settingsToggleWindowTitle.checked ? "1" : "0");
    if (!settingsToggleWindowTitle.checked) {
      appWindow.setTitle("VeloMusic").catch(() => {});
    } else if (state.currentItem) {
      appWindow.setTitle(`${state.currentItem.title} — ${state.currentItem.artist || "VeloMusic"} • VeloMusic`).catch(() => {});
    }
    flashSettingsSaved();
  });

  async function applyDiscordSettings() {
    const enabled = !!settingsToggleDiscord?.checked;
    const appId = (settingsDiscordAppId?.value || "1515050360706830519").trim();
    localStorage.setItem("velomusic.discordEnabled", enabled ? "1" : "0");
    localStorage.setItem("velomusic.discordAppId", appId);
    try {
      const ok = await invoke("set_discord_rpc", { enabled, appId });
      if (settingsDiscordStatus) {
        settingsDiscordStatus.textContent = !enabled
          ? "Disabled"
          : !appId
            ? "Missing App ID"
            : ok
              ? "Connected"
              : "Waiting for Discord";
      }
      flashSettingsSaved();
    } catch (_) {}
  }

  settingsToggleDiscord?.addEventListener("change", applyDiscordSettings);
  settingsBtnDiscordConnect?.addEventListener("click", applyDiscordSettings);

  function pushScrobblerConfig(showSaved = true) {
    const lbEnabled = !!document.getElementById("settings-toggle-lb")?.checked;
    const lbToken = (document.getElementById("settings-lb-token")?.value || "").trim();
    const lfmEnabled = !!document.getElementById("settings-toggle-lfm")?.checked;
    const lfmKey = (document.getElementById("settings-lfm-key")?.value || "").trim();
    const lfmSecret = (document.getElementById("settings-lfm-secret")?.value || "").trim();
    const lfmSk = (document.getElementById("settings-lfm-sk")?.value || "").trim();

    localStorage.setItem("velomusic.lbEnabled", lbEnabled ? "1" : "0");
    localStorage.setItem("velomusic.lbToken", lbToken);
    localStorage.setItem("velomusic.lfmEnabled", lfmEnabled ? "1" : "0");
    localStorage.setItem("velomusic.lfmKey", lfmKey);
    localStorage.setItem("velomusic.lfmSecret", lfmSecret);
    localStorage.setItem("velomusic.lfmSk", lfmSk);

    invoke("set_scrobbler", {
      cfg: {
        lb_enabled: lbEnabled,
        lb_token: lbToken,
        lfm_enabled: lfmEnabled,
        lfm_api_key: lfmKey,
        lfm_api_secret: lfmSecret,
        lfm_session_key: lfmSk,
      },
    }).catch(() => {});
    if (showSaved) flashSettingsSaved();
  }

  document.getElementById("settings-toggle-lb")?.addEventListener("change", () => pushScrobblerConfig(true));
  document.getElementById("settings-toggle-lfm")?.addEventListener("change", () => pushScrobblerConfig(true));
  document.getElementById("settings-btn-save-scrobble")?.addEventListener("click", () => pushScrobblerConfig(true));
  document.getElementById("settings-btn-save-lfm")?.addEventListener("click", () => pushScrobblerConfig(true));

  const settingsBtnConnectLfm = document.getElementById("settings-btn-connect-lfm");
  const settingsBtnLoginLfm = document.getElementById("settings-btn-login-lfm");
  const settingsLfmStatus = document.getElementById("settings-lfm-status");

  document.getElementById("settings-btn-open-pano")?.addEventListener("click", () => {
    invoke("open_external_url", { url: "https://github.com/kawaiiDango/pano-scrobbler/releases" }).catch(() => {});
  });
  document.getElementById("settings-btn-open-smtc-lfm")?.addEventListener("click", () => {
    invoke("open_external_url", { url: "https://github.com/dagkan/lastfm-scrobbler/releases" }).catch(() => {});
  });

  settingsBtnLoginLfm?.addEventListener("click", async () => {
    const apiKey = (document.getElementById("settings-lfm-key")?.value || "").trim();
    const apiSecret = (document.getElementById("settings-lfm-secret")?.value || "").trim();
    const username = (document.getElementById("settings-lfm-user")?.value || "").trim();
    const password = document.getElementById("settings-lfm-pass")?.value || "";
    if (settingsLfmStatus) settingsLfmStatus.textContent = "Logging in to Last.fm...";
    try {
      const res = await invoke("login_lastfm_password", { apiKey, apiSecret, username, password });
      const skEl = document.getElementById("settings-lfm-sk");
      const toggleEl = document.getElementById("settings-toggle-lfm");
      const passEl = document.getElementById("settings-lfm-pass");
      if (skEl && res?.session_key) skEl.value = res.session_key;
      if (toggleEl) toggleEl.checked = true;
      if (passEl) passEl.value = "";
      if (settingsLfmStatus) {
        settingsLfmStatus.textContent = res?.username ? `Connected as ${res.username}` : "Connected to Last.fm";
      }
      pushScrobblerConfig(true);
    } catch (err) {
      if (settingsLfmStatus) settingsLfmStatus.textContent = String(err || "Last.fm login failed");
    }
  });
  settingsBtnConnectLfm?.addEventListener("click", async () => {
    const apiKey = (document.getElementById("settings-lfm-key")?.value || "").trim();
    const apiSecret = (document.getElementById("settings-lfm-secret")?.value || "").trim();
    if (!apiKey || !apiSecret) {
      if (settingsLfmStatus) settingsLfmStatus.textContent = "Enter API Key & API Secret first (from last.fm/api/account/create)";
      return;
    }
    if (settingsLfmStatus) settingsLfmStatus.textContent = "Waiting for Last.fm authorization...";
    try {
      await invoke("connect_lastfm", { apiKey, apiSecret });
    } catch (err) {
      if (settingsLfmStatus) settingsLfmStatus.textContent = String(err || "Could not start Last.fm auth");
    }
  });

  listen("velomusic://lastfm-connected", (event) => {
    const p = event.payload || {};
    const skEl = document.getElementById("settings-lfm-sk");
    const toggleEl = document.getElementById("settings-toggle-lfm");
    if (skEl && p.session_key) skEl.value = p.session_key;
    if (toggleEl) toggleEl.checked = true;
    if (settingsLfmStatus) {
      settingsLfmStatus.textContent = p.username
        ? `Connected as ${p.username}`
        : "Connected to Last.fm";
    }
    pushScrobblerConfig(true);
  });

  invoke("set_scrobbler", {
    cfg: {
      lb_enabled: localStorage.getItem("velomusic.lbEnabled") === "1",
      lb_token: localStorage.getItem("velomusic.lbToken") || "",
      lfm_enabled: localStorage.getItem("velomusic.lfmEnabled") === "1",
      lfm_api_key: localStorage.getItem("velomusic.lfmKey") || "",
      lfm_api_secret: localStorage.getItem("velomusic.lfmSecret") || "",
      lfm_session_key: localStorage.getItem("velomusic.lfmSk") || "",
    },
  }).catch(() => {});

  if (localStorage.getItem("velomusic.startupPage") === "search") {
    switchView("search", { pushHistory: false });
  }

