// Main controller for the Desktop Settings & Updates Studio.
(() => {
  const { invoke, onPush, el, clear } = window.GH_COMPONENTS;
  const i18n = window.GH_UI_I18N;
  const views = window.GH_VIEWS;

  const state = {
    activeTab: "general",
    snapshot: null,
    draft: null,
    dirty: false,
    conflictsPreview: null,
    gamepadConflictsPreview: null,
    gamepadRecord: null,
    confirmResetAll: false,
    searchQuery: "",
    repoFetchResult: null,
    repoRemote: "upstream",
    repoBusy: false,
    buildLog: "",
    toastText: "",
    toastKind: ""
  };

  let gamepadRecordTimer = null;

  const dom = {
    title: document.getElementById("hdr-title"),
    subtitle: document.getElementById("hdr-subtitle"),
    verBadge: document.getElementById("hdr-version"),
    modeBadge: document.getElementById("hdr-mode"),
    mapPill: document.getElementById("hdr-map-pill"),
    enginePill: document.getElementById("hdr-engine-pill"),
    engineToggle: document.getElementById("btn-engine-toggle"),
    sidebarSearch: document.getElementById("sidebar-search"),
    sidebarNav: document.getElementById("sidebar-nav"),
    sidebarMeta: document.getElementById("sidebar-meta"),
    uipiAlert: document.getElementById("uipi-alert"),
    mainScroll: document.getElementById("main-scroll"),
    footerToast: document.getElementById("footer-toast"),
    btnDiscard: document.getElementById("btn-discard"),
    btnSave: document.getElementById("btn-save")
  };

  const NAV_TABS = [
    { id: "general", key: "nav.general" },
    { id: "hud", key: "nav.hud" },
    { id: "hotkeys", key: "nav.hotkeys" },
    { id: "audio", key: "nav.audio" },
    { id: "gamepad", key: "nav.gamepad" },
    { id: "updates", key: "nav.updates" },
    { id: "advanced", key: "nav.advanced" }
  ];

  function deepClone(v) {
    return JSON.parse(JSON.stringify(v));
  }

  function setToast(msg, kind = "") {
    state.toastText = msg;
    state.toastKind = kind;
    dom.footerToast.className = `toast${kind ? ` toast--${kind}` : ""}`;
    dom.footerToast.textContent = msg;
  }

  function patchDraft(patch) {
    if (!state.draft) return;
    for (const [k, v] of Object.entries(patch)) {
      if (v && typeof v === "object" && !Array.isArray(v) && state.draft[k] && typeof state.draft[k] === "object") {
        state.draft[k] = { ...state.draft[k], ...v };
      } else {
        state.draft[k] = v;
      }
    }
    state.dirty = true;
    renderHeaderAndFooter();
    renderActiveView();
  }

  function renderHeaderAndFooter() {
    if (!state.snapshot) return;
    i18n.setLang(state.snapshot.resolved_language || "en");

    dom.title.textContent = i18n.t("app.title");
    dom.subtitle.textContent = i18n.t("app.subtitle");
    const ver = String(state.snapshot.app_version || "").replace(/^v/i, "");
    dom.verBadge.textContent = ver ? `v${ver}` : "-";
    dom.modeBadge.textContent = state.snapshot.runtime_mode === "dev"
      ? `DEV · ${state.snapshot.git_commit || "git"}`
      : "INSTALLED";

    const active = Boolean(state.snapshot.engine_active);
    dom.enginePill.className = `badge-pill ${active ? "badge-pill--ok" : "badge-pill--warn"}`;
    dom.enginePill.textContent = active ? i18n.t("status.active") : i18n.t("status.standby");
    dom.engineToggle.textContent = active ? i18n.t("status.toggle_on") : i18n.t("status.toggle_off");

    if (dom.mapPill) {
      const ms = state.snapshot.map_status || {};
      const provName = ms.active_provider === "appsample"
        ? "AppSample"
        : ms.active_provider === "kongying"
          ? "Kongying"
          : "HoYoLAB";
      dom.mapPill.className = `badge-pill ${ms.has_active_client ? "badge-pill--ok" : "badge-pill--warn"}`;
      dom.mapPill.textContent = ms.has_active_client
        ? i18n.t("qol.map_connected", { prov: provName })
        : i18n.t("qol.map_offline");
      dom.mapPill.title = ms.active_target_name ? `Target: ${ms.active_target_name}` : "";
    }
    if (dom.sidebarSearch) {
      dom.sidebarSearch.placeholder = i18n.t("qol.search_placeholder");
    }

    if (state.snapshot.uipi_mismatch) {
      dom.uipiAlert.hidden = false;
      clear(dom.uipiAlert);
      dom.uipiAlert.appendChild(el("strong", { text: `${i18n.t("uipi.title")} ` }));
      dom.uipiAlert.appendChild(document.createTextNode(i18n.t("uipi.desc")));
    } else {
      dom.uipiAlert.hidden = true;
    }

    dom.btnSave.textContent = i18n.t("btn.save");
    dom.btnDiscard.textContent = i18n.t("btn.discard");
    dom.btnSave.disabled = !state.dirty;
    dom.btnDiscard.disabled = !state.dirty;

    if (state.dirty) {
      setToast(i18n.t("footer.dirty"), "warn");
    } else if (!state.toastText) {
      setToast(i18n.t("footer.clean"), "ok");
    }
  }

  function renderSidebar() {
    clear(dom.sidebarNav);
    const upd = state.snapshot && state.snapshot.app_update;
    const hasUpdateDot = Boolean(upd && (upd.has_update || upd.phase === "ready_to_install"));
    for (const tab of NAV_TABS) {
      const btn = el("button", {
        type: "button",
        class: `nav-item${state.activeTab === tab.id ? " is-active" : ""}`,
        on: {
          click: () => {
            stopGamepadPolling();
            state.confirmResetAll = false;
            state.activeTab = tab.id;
            dom.mainScroll.scrollTop = 0;
            renderSidebar();
            renderActiveView();
          }
        }
      }, [
        el("span", { text: i18n.t(tab.key) }),
        tab.id === "updates" && hasUpdateDot ? el("span", { class: "nav-item-dot" }) : null
      ]);
      dom.sidebarNav.appendChild(btn);
    }

    if (state.snapshot) {
      clear(dom.sidebarMeta);
      dom.sidebarMeta.appendChild(el("div", { text: "Config path:" }));
      dom.sidebarMeta.appendChild(el("code", { text: state.snapshot.config_path || "" }));
    }
  }

  function stopGamepadPolling() {
    if (gamepadRecordTimer) {
      clearInterval(gamepadRecordTimer);
      gamepadRecordTimer = null;
    }
  }

  function applySearchHighlight() {
    const q = (state.searchQuery || "").trim().toLowerCase();
    const rows = dom.mainScroll.querySelectorAll(".setting-row");
    for (const row of rows) {
      if (!q) {
        row.classList.remove("is-search-match", "is-search-dimmed");
        continue;
      }
      const txt = (row.textContent || "").toLowerCase();
      if (txt.includes(q)) {
        row.classList.add("is-search-match");
        row.classList.remove("is-search-dimmed");
      } else {
        row.classList.remove("is-search-match");
        row.classList.add("is-search-dimmed");
      }
    }
  }

  function renderActiveView() {
    if (!state.snapshot || !state.draft) return;
    const renderer = views[state.activeTab];
    if (!renderer) return;
    const prevScrollTop = dom.mainScroll.scrollTop;
    clear(dom.mainScroll);
    const nodes = renderer({
      draft: state.draft,
      snapshot: state.snapshot,
      conflictsPreview: state.conflictsPreview || state.snapshot.hotkey_conflicts,
      gamepadConflictsPreview: state.gamepadConflictsPreview || state.snapshot.gamepad_conflicts,
      gamepadRecord: state.gamepadRecord,
      confirmResetAll: state.confirmResetAll,
      setConfirmResetAll: (val) => {
        state.confirmResetAll = Boolean(val);
        renderActiveView();
      },
      repoFetchResult: state.repoFetchResult,
      repoRemote: state.repoRemote,
      repoBusy: state.repoBusy,
      buildLog: state.buildLog,
      setRepoRemote: (r) => {
        state.repoRemote = r;
        renderActiveView();
      },
      patchDraft,
      onCheckConflicts: async (overrides) => {
        try {
          const bindings = {};
          for (const act of state.snapshot.hotkey_actions || []) {
            bindings[act] = (overrides[`hotkey_${act}`] || state.draft[`hotkey_${act}`] || "").trim().toLowerCase();
          }
          const res = await invoke("check_hotkey_conflicts", {
            bindings,
            suppress_enabled: typeof overrides.suppress_enabled === "boolean"
              ? overrides.suppress_enabled
              : state.draft.hotkey_suppress_conflicts,
            lang: state.snapshot.resolved_language
          });
          state.conflictsPreview = res;
          renderActiveView();
        } catch (_) {}
      },
      onCheckGamepadConflicts: async (bindings, glyphStyle) => {
        try {
          const res = await invoke("check_gamepad_conflicts", {
            bindings,
            glyph_style: glyphStyle,
            lang: state.snapshot.resolved_language
          });
          state.gamepadConflictsPreview = res;
          renderActiveView();
        } catch (_) {}
      },
      onStartGamepadRecord: async (action) => {
        stopGamepadPolling();
        try {
          const startRes = await invoke("gamepad_record", { mode: "start", action });
          state.gamepadRecord = startRes.record;
          renderActiveView();
          gamepadRecordTimer = setInterval(async () => {
            try {
              const pollRes = await invoke("gamepad_record", { mode: "poll" });
              const rec = pollRes.record || {};
              state.gamepadRecord = rec;
              if (rec.state === "captured" && rec.combo) {
                stopGamepadPolling();
                state.gamepadRecord = null;
                const gp = state.draft.gamepad || {};
                const nextBindings = { ...(gp.bindings || {}), [action]: rec.combo };
                patchDraft({ gamepad: { ...gp, enabled: true, user_configured: true, bindings: nextBindings } });
                const conf = await invoke("check_gamepad_conflicts", {
                  bindings: nextBindings,
                  glyph_style: gp.glyph_style || "auto",
                  lang: state.snapshot.resolved_language
                }).catch(() => null);
                if (conf) {
                  state.gamepadConflictsPreview = conf;
                  renderActiveView();
                }
                return;
              }
              if (rec.state !== "listening") {
                stopGamepadPolling();
                state.gamepadRecord = null;
              }
              renderActiveView();
            } catch (_) {
              stopGamepadPolling();
              state.gamepadRecord = null;
              renderActiveView();
            }
          }, 120);
        } catch (err) {
          setToast(err.message, "err");
        }
      },
      onCancelGamepadRecord: async () => {
        stopGamepadPolling();
        state.gamepadRecord = null;
        try { await invoke("gamepad_record", { mode: "cancel" }); } catch (_) {}
        renderActiveView();
      },
      onQuickAction: async (action) => {
        try {
          const res = await invoke("quick_action", { action });
          if (res && res.snapshot) applySnapshot(res.snapshot, true);
        } catch (err) {
          setToast(err.message, "err");
        }
      },
      onResetSection: async (section) => {
        try {
          const res = await invoke("reset_section", { section });
          state.conflictsPreview = null;
          state.gamepadConflictsPreview = null;
          state.confirmResetAll = false;
          applySnapshot(res.snapshot, false);
          setToast(i18n.t("footer.reset"), "ok");
        } catch (err) {
          setToast(err.message, "err");
        }
      },
      onRefreshSnapshot: async () => {
        try {
          await refreshSnapshot(true);
        } catch (_) {}
      },
      onActivateSafeGamepadPreset: async () => {
        try {
          const res = await invoke("activate_gamepad_safe_preset", {});
          state.gamepadConflictsPreview = null;
          applySnapshot(res.snapshot, false);
          setToast(i18n.t("footer.clean"), "ok");
        } catch (err) {
          setToast(err.message, "err");
        }
      },
      onTestAudio: async (volume, kind = "success") => {
        try {
          await invoke("test_audio", { kind, volume: Math.round(volume) });
        } catch (err) {
          setToast(err.message, "err");
        }
      },
      onAppUpdateAction: async (payload) => {
        try {
          const data = await invoke("app_update", payload);
          if (payload.action === "set_mode" && state.draft) {
            state.draft.app_update_mode = payload.mode;
          }
          await refreshSnapshot(false);
          if (data && data.error) setToast(data.error, "err");
        } catch (err) {
          setToast(err.message, "err");
        }
      },
      onRepoAction: async (payload) => {
        state.repoBusy = true;
        renderActiveView();
        try {
          const data = await invoke("repo_sync", payload);
          if (payload.action === "build_exe") {
            state.buildLog = data.log || "Build finished.";
            await refreshSnapshot(true);
            setToast("Build finished cleanly.", "ok");
          } else if (payload.action === "deploy_installed") {
            setToast(`Updated installed EXEs in ${data.target_dir || "Program Files"}.`, "ok");
          } else {
            state.repoFetchResult = data;
            setToast(
              payload.action === "pull"
                ? `Pulled ${payload.remote}/main cleanly.`
                : `Fetched ${payload.remote}/main (${data.behind || 0} behind).`,
              "ok"
            );
          }
        } catch (err) {
          setToast(err.message, "err");
        } finally {
          state.repoBusy = false;
          renderActiveView();
        }
      },
      onOpenFolder: async (target) => {
        try {
          await invoke("open_folder", { target });
        } catch (err) {
          setToast(err.message, "err");
        }
      },
      onApplyRawJson: async (rawText) => {
        try {
          const parsed = JSON.parse(rawText);
          const res = await invoke("save_config", parsed);
          applySnapshot(res.snapshot);
          setToast(res.ports_changed ? i18n.t("footer.ports_restart") : i18n.t("footer.clean"), "ok");
        } catch (err) {
          setToast(`Invalid JSON: ${err.message}`, "err");
        }
      }
    });
    for (const node of nodes) {
      if (node) dom.mainScroll.appendChild(node);
    }
    applySearchHighlight();
    dom.mainScroll.scrollTop = prevScrollTop;
  }

  function applySnapshot(snap, preserveDraftIfDirty = false) {
    state.snapshot = snap;
    if (!preserveDraftIfDirty || !state.dirty) {
      state.draft = deepClone(snap.config || {});
      state.dirty = false;
      state.conflictsPreview = snap.hotkey_conflicts || null;
      state.gamepadConflictsPreview = snap.gamepad_conflicts || null;
    }
    renderHeaderAndFooter();
    renderSidebar();
    renderActiveView();
  }

  async function refreshSnapshot(preserveDraft = true) {
    const snap = await invoke("get_snapshot");
    applySnapshot(snap, preserveDraft);
  }

  dom.btnSave.addEventListener("click", async () => {
    if (!state.draft) return;
    try {
      const res = await invoke("save_config", state.draft);
      applySnapshot(res.snapshot, false);
      setToast(res.ports_changed ? i18n.t("footer.ports_restart") : i18n.t("footer.clean"), "ok");
    } catch (err) {
      setToast(err.message, "err");
    }
  });

  dom.btnDiscard.addEventListener("click", () => {
    if (!state.snapshot) return;
    state.draft = deepClone(state.snapshot.config || {});
    state.dirty = false;
    state.conflictsPreview = state.snapshot.hotkey_conflicts || null;
    setToast(i18n.t("footer.clean"), "ok");
    renderHeaderAndFooter();
    renderActiveView();
  });

  dom.engineToggle.addEventListener("click", async () => {
    try {
      const res = await invoke("toggle_engine", {});
      if (res && res.snapshot) applySnapshot(res.snapshot, true);
    } catch (err) {
      setToast(err.message, "err");
    }
  });

  onPush((kind, data) => {
    if (kind === "SNAPSHOT_REFRESH" && data) {
      applySnapshot(data, true);
    }
  });

  refreshSnapshot(false).catch((err) => setToast(err.message, "err"));

  if (dom.sidebarSearch) {
    const SEARCH_KEYWORDS = {
      hud: ["hud", "radar", "minimap", "opacity", "zoom", "obs", "screenshot", "overlay", "binding"],
      hotkeys: ["hotkey", "key", "mouse", "suppress", "f2", "f3", "f5", "f6", "alt", "shortcut"],
      audio: ["audio", "sound", "chime", "volume", "mute"],
      gamepad: ["controller", "gamepad", "xbox", "playstation", "nintendo", "deadzone", "trigger", "r3", "l3", "glyph"],
      updates: ["update", "release", "git", "main", "branch", "build", "exe", "install"],
      advanced: ["json", "folder", "config", "diagnostic", "hoyolab", "reset", "route"],
      general: ["language", "port", "lan", "radius", "detour", "farm", "sync", "map", "appsample", "quick"]
    };
    dom.sidebarSearch.addEventListener("input", () => {
      state.searchQuery = dom.sidebarSearch.value || "";
      applySearchHighlight();
    });
    dom.sidebarSearch.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        const q = (dom.sidebarSearch.value || "").trim().toLowerCase();
        if (!q) return;
        for (const [tabId, words] of Object.entries(SEARCH_KEYWORDS)) {
          if (words.some((w) => w.includes(q) || q.includes(w))) {
            if (state.activeTab !== tabId) {
              state.activeTab = tabId;
              dom.mainScroll.scrollTop = 0;
              renderSidebar();
              renderActiveView();
            }
            break;
          }
        }
      }
    });
  }

  window.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
      e.preventDefault();
      if (state.dirty && dom.btnSave && !dom.btnSave.disabled) {
        dom.btnSave.click();
      }
    } else if (e.key === "Escape" && state.gamepadRecord) {
      stopGamepadPolling();
      state.gamepadRecord = null;
      invoke("gamepad_record", { mode: "cancel" }).catch(() => {});
      renderActiveView();
    }
  });

  setInterval(() => {
    if (!["gamepad", "general", "hotkeys"].includes(state.activeTab)) return;
    if (state.gamepadRecord) return;
    if (dom.mainScroll.querySelector(".hotkey-pill.is-recording")) return;
    const ae = document.activeElement;
    if (ae && dom.mainScroll.contains(ae) && ["INPUT", "SELECT", "TEXTAREA"].includes(ae.tagName)) {
      return;
    }
    refreshSnapshot(true).catch(() => {});
  }, 2000);
})();
