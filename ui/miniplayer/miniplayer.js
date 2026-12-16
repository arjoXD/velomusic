  // --- Mini-Player (Picture-in-Picture) Mode ---
  const btnMiniPlayer = document.getElementById("btn-mini-player");
  let isMiniPlayer = false;
  let savedWinLogicalSize = null;
  let savedWinMaximized = false;

  btnMiniPlayer?.addEventListener("click", async () => {
    isMiniPlayer = !isMiniPlayer;
    if (isMiniPlayer) {
      try {
        savedWinMaximized = await appWindow.isMaximized();
        if (!savedWinMaximized) {
          const phys = await appWindow.innerSize();
          const sf = await appWindow.scaleFactor();
          savedWinLogicalSize = { width: phys.width / sf, height: phys.height / sf };
        }
      } catch (_) {}
      document.body.classList.add("mini-player");
      invoke("set_mini_player", { enabled: true }).catch(() => {});
    } else {
      document.body.classList.remove("mini-player");
      await invoke("set_mini_player", {
        enabled: false,
        width: savedWinLogicalSize?.width || 1140,
        height: savedWinLogicalSize?.height || 740,
      }).catch(() => {});
      if (savedWinMaximized) {
        appWindow.maximize().catch(() => {});
      }
      if (typeof syncMaximizedIcon === "function") {
        syncMaximizedIcon();
      }
    }
  });
