  // --- Limusic Lyrics Engine (lyricmotion.ts + lyricvoices.ts + LyricsView.svelte) ---
  const LYRIC_FEATHER = 0.5;
  const LYRIC_DIM = "rgba(255, 255, 255, 0.55)";
  const LYRIC_LIT = "#ffffff";
  const LYRIC_UNSUNG_BG = `linear-gradient(${LYRIC_DIM},${LYRIC_DIM})`;
  const LYRIC_SUNG_BG = `linear-gradient(${LYRIC_LIT},${LYRIC_LIT})`;
  const LYRIC_HELD_MS = 1000;
  const LYRIC_MAX_LETTERS = 12;
  const LYRIC_SEPARABLE = /^[\p{Script=Latin}\p{Script=Greek}\p{Script=Cyrillic}\p{M}\p{N}\p{P}]+$/u;
  const LYRIC_UNSPACED = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}\p{Script=Lao}\p{Script=Khmer}\p{Script=Myanmar}]/u;
  const lyricGraphemes =
    typeof Intl !== "undefined" && Intl.Segmenter
      ? new Intl.Segmenter(undefined, { granularity: "grapheme" })
      : null;
  const LYRIC_SCROLL_EASE = "cubic-bezier(0.86, 0, 0.2, 1)";

  let lyricScrollIndex = -1;
  let lyricHasScrolled = false;
  let lyricUserScrollUntil = 0;
  let lyricGliding = [];
  let lyricScrollListenerAttached = false;

  function lyricProgress(w, ms) {
    const span = w.end_ms - w.start_ms;
    if (span <= 0) return ms >= w.start_ms ? 1 : 0;
    return Math.min(1, Math.max(0, (ms - w.start_ms) / span));
  }

  function lyricSweepBg(w, ms) {
    const p = lyricProgress(w, ms);
    if (p <= 0) return LYRIC_UNSUNG_BG;
    if (p >= 1) return LYRIC_SUNG_BG;
    const at = (p * 100).toFixed(2);
    const lit = ((1 - p) * LYRIC_FEATHER).toFixed(3);
    const dim = (p * LYRIC_FEATHER).toFixed(3);
    return `linear-gradient(90deg,${LYRIC_LIT} calc(${at}% - ${lit}em),${LYRIC_DIM} calc(${at}% + ${dim}em))`;
  }

  function lyricLetters(w) {
    if (!lyricGraphemes) return null;
    const text = (w.text || "").trimEnd();
    const span = w.end_ms - w.start_ms;
    if (span < LYRIC_HELD_MS || !LYRIC_SEPARABLE.test(text)) return null;
    const parts = Array.from(lyricGraphemes.segment(text), (s) => s.segment);
    if (parts.length < 2 || parts.length > LYRIC_MAX_LETTERS) return null;
    return parts.map((ch, i) => ({
      text: ch,
      start_ms: w.start_ms + (span * i) / parts.length,
      end_ms: w.start_ms + (span * (i + 1)) / parts.length,
    }));
  }

  function lyricScrollMs(rel, ahead) {
    const n = Math.abs(rel);
    if (ahead && n > 0) return 750 + Math.min(n, 6) * 20;
    return 750 + Math.log(n + 2) * 80 + (n + 1) * 20;
  }

  function groupLyricWords(words) {
    const out = [];
    for (const word of words) {
      const run = out[out.length - 1];
      const prev = run ? run[run.length - 1] : undefined;
      const glued =
        prev !== undefined &&
        !/[\s\-\u2010\u2013]$/.test(prev.text) &&
        !/^\s/.test(word.text) &&
        !LYRIC_UNSPACED.test(prev.text) &&
        !LYRIC_UNSPACED.test(word.text);
      if (glued) run.push(word);
      else out.push([word]);
    }
    return out;
  }

  function parseSingerNum(agent) {
    if (!agent || !/^v\d{1,4}$/.test(agent)) return null;
    const n = Number(agent.slice(1));
    return Number.isNaN(n) || n === 1000 ? null : n;
  }

  function attachLyricScrollListeners() {
    if (lyricScrollListenerAttached) return;
    const box = npLyricsList?.parentElement;
    if (!box) return;
    lyricScrollListenerAttached = true;
    const pauseAutoScroll = () => {
      lyricUserScrollUntil = Date.now() + 3000;
    };
    box.addEventListener("wheel", pauseAutoScroll, { passive: true });
    box.addEventListener("touchmove", pauseAutoScroll, { passive: true });
    box.addEventListener("pointerdown", pauseAutoScroll, { passive: true });
  }

  function glideLyricsTo(i, smooth) {
    const box = npLyricsList?.parentElement;
    if (!box || i < 0 || !lyricsLineNodes[i]) return;
    const line = lyricsLineNodes[i].el;
    const h = box.clientHeight;
    if (h <= 0) return;
    const from = box.scrollTop;
    const to = Math.max(
      0,
      Math.min(box.scrollHeight - h, line.offsetTop + line.offsetHeight / 2 - h * 0.37),
    );
    const delta = to - from;
    if (Math.abs(delta) < 1) return;
    box.scrollTo({ top: to, behavior: "instant" });
    lyricGliding = lyricGliding.filter((a) => a.playState === "running");
    if (!smooth) {
      for (const a of lyricGliding) a.cancel();
      lyricGliding = [];
      return;
    }
    const shift = Math.max(-h, Math.min(h, delta));
    const near = [lyricsLineNodes[i - 1]?.el, lyricsLineNodes[i + 1]?.el]
      .filter(Boolean)
      .map((r) => Math.abs(r.offsetTop - line.offsetTop));
    const step = near.length ? Math.min(...near) : line.offsetHeight;
    const stagger = Math.min(1, step / Math.abs(delta));
    const base = lyricScrollMs(0, false);
    const moving = new Set(lyricGliding.map((a) => a.effect?.target));
    lyricsLineNodes.forEach((node, j) => {
      const row = node.el;
      const top = row.offsetTop - to;
      const off =
        Math.max(top, top + shift) + row.offsetHeight < 0 || Math.min(top, top + shift) > h;
      if (off && !moving.has(row)) return;
      const rel = j - i;
      const ahead = delta > 0 ? rel < 0 : rel > 0;
      lyricGliding.push(
        row.animate([{ translate: `0 ${shift}px` }, { translate: "0 0" }], {
          duration: base + (lyricScrollMs(rel, ahead) - base) * stagger,
          easing: LYRIC_SCROLL_EASE,
          composite: "add",
        }),
      );
    });
  }

  const btnNpTranslate = document.getElementById("btn-np-translate");
  const npTranslateLabel = document.getElementById("np-translate-label");
  let lyricSubMode = localStorage.getItem("velomusic.lyricSubMode") || "off";
  if (!["off", "romanize", "translate"].includes(lyricSubMode)) lyricSubMode = "off";

  function syncTranslateBtnUI() {
    if (!btnNpTranslate || !npTranslateLabel) return;
    if (lyricSubMode === "romanize") {
      npTranslateLabel.textContent = "Rom";
      btnNpTranslate.title = "Lyrics: Romanization (click for English Translation)";
      btnNpTranslate.classList.add("active");
    } else if (lyricSubMode === "translate") {
      npTranslateLabel.textContent = "Eng";
      btnNpTranslate.title = "Lyrics: English Translation (click to turn Off)";
      btnNpTranslate.classList.add("active");
    } else {
      npTranslateLabel.textContent = "Orig";
      btnNpTranslate.title = "Lyrics: Original (click for Romanization / Translation)";
      btnNpTranslate.classList.remove("active");
    }
  }
  syncTranslateBtnUI();

  async function applyLyricSubtitles(lyrics) {
    if (!npLyricsList) return;
    for (const old of npLyricsList.querySelectorAll(".np-lyric-sub")) {
      old.remove();
    }
    if (lyricSubMode === "off" || !lyrics?.synced?.length) return;
    const mode = lyricSubMode;
    const keySnapshot = lyricsTrackKey;
    const cacheKey = `${keySnapshot}|${mode}`;
    const lineNodes = lyricsLineNodes.filter((n) => !n.isNotes);
    const texts = (lyrics.synced || []).map((l) => (l.text || "").trim());
    if (lineNodes.length === 0 || texts.length === 0) return;

    let subs = null;
    try {
      const cMap = JSON.parse(localStorage.getItem("velomusic.lyricSubCache") || "{}");
      if (Array.isArray(cMap[cacheKey])) subs = cMap[cacheKey];
    } catch (_) {}

    if (!subs) {
      try {
        subs = await invoke("transform_lyrics_lines", { lines: texts, mode });
        if (Array.isArray(subs) && subs.length > 0) {
          try {
            const cMap = JSON.parse(localStorage.getItem("velomusic.lyricSubCache") || "{}");
            cMap[cacheKey] = subs;
            const keys = Object.keys(cMap);
            if (keys.length > 30) delete cMap[keys[0]];
            localStorage.setItem("velomusic.lyricSubCache", JSON.stringify(cMap));
          } catch (_) {}
        }
      } catch (_) {
        return;
      }
    }

    if (lyricsTrackKey !== keySnapshot || lyricSubMode !== mode || !Array.isArray(subs)) return;
    lineNodes.forEach((node, idx) => {
      const subText = (subs[idx] || "").trim();
      const origText = (texts[idx] || "").trim();
      if (!subText || subText.toLowerCase() === origText.toLowerCase()) return;
      const subEl = document.createElement("span");
      subEl.className = "np-lyric-sub";
      subEl.textContent = subText;
      node.el.appendChild(subEl);
    });
  }

  btnNpTranslate?.addEventListener("click", () => {
    lyricSubMode =
      lyricSubMode === "off" ? "romanize" : lyricSubMode === "romanize" ? "translate" : "off";
    try {
      localStorage.setItem("velomusic.lyricSubMode", lyricSubMode);
    } catch (_) {}
    syncTranslateBtnUI();
    if (currentLyrics) {
      applyLyricSubtitles(currentLyrics);
    }
  });

  function renderLyricsContent(lyrics) {
    if (!npLyricsList) return;
    attachLyricScrollListeners();
    npLyricsList.innerHTML = "";
    lyricsLineNodes = [];
    activeLyricLineIdx = -1;
    lyricScrollIndex = -1;
    lyricHasScrolled = false;
    for (const a of lyricGliding) a.cancel();
    lyricGliding = [];

    if (npProviderBadge) {
      if (lyrics?.provider) {
        npProviderBadge.textContent = lyrics.provider;
        npProviderBadge.classList.toggle("hidden", npActiveTab !== "lyrics");
      } else {
        npProviderBadge.classList.add("hidden");
      }
    }

    if (!lyrics) {
      npLyricsList.innerHTML = `<div class="np-empty-state">No lyrics found for this track.</div>`;
      return;
    }

    const synced = lyrics.synced || [];
    if (synced.length > 0) {
      const singers = [...new Set(synced.map((l) => parseSingerNum(l.agent)).filter((n) => n !== null))].sort(
        (a, b) => a - b,
      );
      const isDuet = singers.length > 1;

      const appendNotesLine = (startTime, endTime) => {
        const lineEl = document.createElement("div");
        lineEl.className = "np-lyric-line";
        const notes = document.createElement("div");
        notes.className = "np-lyric-notes";
        notes.innerHTML = "<span>♪</span><span>♪</span><span>♪</span>";
        lineEl.appendChild(notes);
        lineEl.addEventListener("click", () => {
          state.positionSecs = Math.max(0, startTime);
          lastPosTimeMs = performance.now();
          lyricUserScrollUntil = 0;
          invoke("seek_to", { secs: Math.max(0, startTime) }).catch(() => {});
        });
        npLyricsList.appendChild(lineEl);
        lyricsLineNodes.push({
          el: lineEl,
          start: startTime,
          end: endTime,
          bgUntilMs: 0,
          glyphs: [],
          halos: [],
          hasWordTimes: false,
          isNotes: true,
        });
      };

      if (synced[0].time_secs > 3.0) {
        appendNotesLine(0, synced[0].time_secs);
      }

      const renderWordRun = (container, words, glyphsOut, halosOut) => {
        const wrap = document.createElement("span");
        wrap.className = "np-lyric-words-wrap";
        const groups = groupLyricWords(words);
        const lastWord = words[words.length - 1];

        for (const group of groups) {
          const endW = group[group.length - 1];
          const hasGap = endW !== lastWord && /\s$/.test(endW.text || "");
          const groupSpan = document.createElement("span");
          groupSpan.className = hasGap ? "np-lyric-word-group np-lyric-word-gap" : "np-lyric-word-group";

          for (const w of group) {
            const wMs = {
              text: w.text,
              start_ms: w.time_secs * 1000,
              end_ms: w.end_secs * 1000,
            };
            const held = lyricLetters(wMs);
            if (held) {
              const heldWrap = document.createElement("span");
              heldWrap.className = "np-lyric-held-wrap";

              const haloSpan = document.createElement("span");
              haloSpan.className = "np-lyric-halo";
              haloSpan.setAttribute("aria-hidden", "true");
              const haloLetters = held.map((l) => {
                const h = document.createElement("span");
                h.textContent = l.text;
                haloSpan.appendChild(h);
                return { el: h, start_ms: l.start_ms, end_ms: l.end_ms };
              });
              halosOut.push({ haloEl: haloSpan, noteEndMs: wMs.end_ms, letters: haloLetters });
              heldWrap.appendChild(haloSpan);

              for (const l of held) {
                const lSpan = document.createElement("span");
                lSpan.className = "np-lyric-word np-lyric-held";
                lSpan.textContent = l.text;
                heldWrap.appendChild(lSpan);
                glyphsOut.push({
                  el: lSpan,
                  start_ms: l.start_ms,
                  end_ms: l.end_ms,
                  isHeld: true,
                  lastBg: "",
                });
              }
              groupSpan.appendChild(heldWrap);
            } else {
              const span = document.createElement("span");
              span.className = "np-lyric-word";
              span.textContent = (w.text || "").trimEnd();
              groupSpan.appendChild(span);
              glyphsOut.push({
                el: span,
                start_ms: wMs.start_ms,
                end_ms: wMs.end_ms,
                isHeld: false,
                lastBg: "",
              });
            }
          }
          wrap.appendChild(groupSpan);
        }
        container.appendChild(wrap);
      };

      synced.forEach((line, i) => {
        const nextTime = i + 1 < synced.length ? synced[i + 1].time_secs : line.time_secs + 4.0;
        const lineEl = document.createElement("div");
        lineEl.className = "np-lyric-line";

        const singerNum = parseSingerNum(line.agent);
        if (isDuet && singerNum !== null && singers.indexOf(singerNum) % 2 === 1) {
          lineEl.classList.add("far");
        }

        const glyphs = [];
        const halos = [];
        const timedWords = Array.isArray(line.words) ? line.words : [];
        let bgUntilMs = 0;

        if (timedWords.length > 0) {
          const hasBg = timedWords.some((w) => w.bg);
          if (hasBg) {
            bgUntilMs = Math.max(
              0,
              ...timedWords.filter((w) => w.bg).map((w) => w.end_secs * 1000),
            );
            const lead = timedWords.filter((w) => !w.bg);
            const bg = timedWords.filter((w) => w.bg);
            if (lead.length > 0) {
              renderWordRun(lineEl, lead, glyphs, halos);
            }
            if (bg.length > 0) {
              const bgWrap = document.createElement("span");
              bgWrap.className = "np-lyric-bg";
              renderWordRun(bgWrap, bg, glyphs, halos);
              lineEl.appendChild(bgWrap);
            }
          } else {
            renderWordRun(lineEl, timedWords, glyphs, halos);
          }
        } else {
          lineEl.classList.add("line-only");
          const span = document.createElement("span");
          span.textContent = line.text;
          lineEl.appendChild(span);
        }

        lineEl.addEventListener("click", () => {
          state.positionSecs = Math.max(0, line.time_secs);
          lastPosTimeMs = performance.now();
          lyricUserScrollUntil = 0;
          invoke("seek_to", { secs: Math.max(0, line.time_secs) }).catch(() => {});
        });

        const rawDur = Math.max(0.4, nextTime - line.time_secs);
        npLyricsList.appendChild(lineEl);
        lyricsLineNodes.push({
          el: lineEl,
          start: line.time_secs,
          end: nextTime,
          bgUntilMs,
          glyphs,
          halos,
          hasWordTimes: timedWords.length > 0,
          isNotes: false,
        });

        const gapStart = line.time_secs + Math.max(4.5, rawDur * 0.55);
        if (i + 1 < synced.length && rawDur > 14.0 && nextTime - gapStart > 5.0) {
          appendNotesLine(gapStart, nextTime);
        }
      });
      applyLyricSubtitles(lyrics);
      return;
    }

    if (lyrics.plain) {
      const plainEl = document.createElement("div");
      plainEl.className = "np-plain-lyrics";
      plainEl.textContent = lyrics.plain;
      npLyricsList.appendChild(plainEl);
    }
  }

  function lineAtSec(sec) {
    let idx = -1;
    for (let i = 0; i < lyricsLineNodes.length; i++) {
      if (sec >= lyricsLineNodes[i].start) {
        idx = i;
      } else {
        break;
      }
    }
    return idx;
  }

  let lastLyricsRenderStamp = "";

  function updateWordSyncedLyrics() {
    if (!npOpen || npActiveTab !== "lyrics" || lyricsLineNodes.length === 0) return;
    const isPlaying = state.status === "Playing" && !state.buffering;
    const elapsed = isPlaying
      ? state.positionSecs + (performance.now() - lastPosTimeMs) / 1000
      : state.positionSecs;
    const t = elapsed + lyricsOffsetSecs;
    const posMs = t * 1000;
    const stamp = `${state.status}|${state.buffering}|${t.toFixed(3)}`;
    if (!isPlaying && stamp === lastLyricsRenderStamp) return;
    lastLyricsRenderStamp = stamp;

    const activeIdx = lineAtSec(t);
    const scrollIdx = lineAtSec(t + 0.5); // Limusic: scroll 500ms ahead

    let lingeringIdx = -1;
    for (let j = activeIdx - 1; j >= Math.max(0, activeIdx - 3); j--) {
      if (posMs < lyricsLineNodes[j].bgUntilMs) {
        lingeringIdx = j;
        break;
      }
    }

    if (scrollIdx >= 0 && scrollIdx !== lyricScrollIndex) {
      lyricScrollIndex = scrollIdx;
      if (Date.now() >= lyricUserScrollUntil) {
        glideLyricsTo(scrollIdx, lyricHasScrolled);
        lyricHasScrolled = true;
      }
    }

    if (activeIdx !== activeLyricLineIdx) {
      activeLyricLineIdx = activeIdx;
    }

    for (let idx = 0; idx < lyricsLineNodes.length; idx++) {
      const node = lyricsLineNodes[idx];
      const isActive = idx === activeIdx || idx === lingeringIdx;
      const isPast = idx < activeIdx;
      const isHalo = isActive || idx === activeIdx - 1;

      if (node.wasActive !== isActive) {
        node.el.classList.toggle("active", isActive);
        node.wasActive = isActive;
      }
      if (node.wasPast !== isPast) {
        node.el.classList.toggle("past", isPast);
        node.wasPast = isPast;
      }

      if (node.isNotes || !node.hasWordTimes) continue;

      for (const g of node.glyphs) {
        if (isActive) {
          g.el.classList.add("clip");
          const bg = lyricSweepBg(g, posMs);
          if (bg !== g.lastBg) {
            g.el.style.backgroundImage = bg;
            g.lastBg = bg;
          }
          if (g.isHeld) {
            g.el.classList.toggle("sung", posMs >= g.start_ms);
          }
        } else if (g.lastBg !== "") {
          g.el.classList.remove("clip", "sung");
          g.el.style.backgroundImage = "";
          g.lastBg = "";
        }
      }

      for (const h of node.halos) {
        for (const l of h.letters) {
          const lit = isHalo && posMs >= l.start_ms && posMs < h.noteEndMs + 150;
          l.el.classList.toggle("lit", lit);
        }
      }
    }
  }

  function startLyricsLoop() {
    if (lyricsRafId !== null) return;
    const tick = () => {
      updateWordSyncedLyrics();
      lyricsRafId = requestAnimationFrame(tick);
    };
    lyricsRafId = requestAnimationFrame(tick);
  }

  function stopLyricsLoop() {
    if (lyricsRafId !== null) {
      cancelAnimationFrame(lyricsRafId);
      lyricsRafId = null;
    }
  }

