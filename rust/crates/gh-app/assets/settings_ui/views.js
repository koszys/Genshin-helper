// Modular views for each section of the Desktop Settings & Updates GUI.
window.GH_VIEWS = (() => {
  const {
    el, createViewHeader, createCard, createToggleRow,
    createSelectRow, createNumberRow, createSliderRow, createHotkeyRow
  } = window.GH_COMPONENTS;

  const HOTKEY_LABELS = {
    nav_mark: ["Mark Pin", "Marks the closest pin on the active web map"],
    nav_undo: ["Undo Mark", "Reverts the last marked pin"],
    nav_next: ["Next / Lock Pin", "Locks or cycles the nearest uncollected pin"],
    nav_guide: ["Toggle Guide Card", "Shows or enlarges the pin photo/guide overlay"],
    nav_guide_next: ["Next Guide Tip", "Cycles community guide suggestions"],
    nav_toggle: ["Toggle Mini-HUD", "Shows or hides the in-game Mini-HUD"],
    nav_unlock: ["Cancel Target Lock", "Clears the currently locked target pin"],
    nav_layout: ["Edit HUD & Radar Layout", "Enables drag/resize layout mode in game"],
    nav_detour: ["Quick Detour", "Locks an off-route nearby pin within 15m"],
    radar_toggle: ["Toggle Live Radar", "Enables or disables the floating 60fps Radar"],
    route_prev: ["Previous Route Section", "Jumps to the previous route section"],
    route_next: ["Next Route Section", "Jumps to the next route section"],
    route_stop: ["Stop Route", "Stops the active navigation route"],
    switch: ["Quick Switch", "Toggles focus between Genshin Impact and Map"],
    debug: ["Save Diagnostic Snapshot", "Captures a troubleshooting bundle to diagnostics/"]
  };

  function renderGeneral(ctx) {
    const { draft, patchDraft, snapshot, onResetSection } = ctx;
    const t = (k) => window.GH_UI_I18N.t(k);
    return [
      createViewHeader(t("nav.general"), "Synchronization, map overlays, routing automation, and network ports.", [
        el("button", {
          type: "button",
          class: "btn btn--sm",
          text: t("btn.reset_section"),
          on: { click: () => onResetSection("general") }
        }),
        el("button", {
          type: "button",
          class: "btn btn--sm btn--danger",
          text: t("btn.reset_all"),
          on: { click: () => onResetSection("all") }
        })
      ]),
      createCard({
        title: "Core Tracking & Localization",
        subtitle: "Instant hot-reload applied across HUD, Tray, and Web Map.",
        rows: [
          createSelectRow({
            label: "Display Language",
            desc: `Resolved active language: ${snapshot.resolved_language.toUpperCase()}`,
            value: draft.language,
            options: [
              { value: "auto", label: "Auto (System Locale)" },
              { value: "en", label: "English" },
              { value: "vi", label: "Tiếng Việt" },
              { value: "ja", label: "日本語" },
              { value: "ru", label: "Русский" }
            ],
            onChange: (v) => patchDraft({ language: v })
          }),
          createToggleRow({
            label: "Auto-Sync Map (M)",
            desc: "Detects the in-game world map screen and syncs position & underground floor.",
            checked: draft.auto_sync_m,
            onChange: (v) => patchDraft({ auto_sync_m: v })
          }),
          createToggleRow({
            label: "Minimap 360° Live Tracking",
            desc: "Tracks player position & camera heading continuously without opening Map (M).",
            checked: draft.minimap_tracking,
            onChange: (v) => patchDraft({ minimap_tracking: v })
          }),
          createSelectRow({
            label: "M-Map Overlay Mode",
            desc: "In-game guide banner shown while Map (M) is open.",
            value: draft.mmap_overlay_mode,
            options: [
              { value: "full", label: "Full Guide & Waypoints" },
              { value: "minimal", label: "Minimal" },
              { value: "off", label: "Off" }
            ],
            onChange: (v) => patchDraft({ mmap_overlay_mode: v })
          })
        ]
      }),
      createCard({
        title: "Search Radius & Route Automation",
        rows: [
          createNumberRow({
            label: "Pin Search Radius",
            desc: "Radius in meters used to match nearby pins on the map.",
            value: draft.chest_search_radius,
            min: 5,
            max: 250,
            step: 1,
            suffix: "m",
            onChange: (v) => patchDraft({ chest_search_radius: Math.max(5, v) })
          }),
          createToggleRow({
            label: "Auto-Pass Repeatable Farm Stops",
            desc: "Automatically marks repeatable farming stops (BetterGI) within ~5m on matching floor.",
            checked: draft.route_auto_pass_farm,
            onChange: (v) => patchDraft({ route_auto_pass_farm: v })
          }),
          createToggleRow({
            label: "Auto-Detour Nearby Off-Route Pins",
            desc: "Temporarily steers toward uncollected same-floor pins within 15m during a route.",
            checked: draft.route_auto_detour_nearby,
            onChange: (v) => patchDraft({ route_auto_detour_nearby: v })
          })
        ]
      }),
      createCard({
        title: "Network & LAN Companion",
        subtitle: "Port changes require restarting Genshin Helper.",
        rows: [
          createNumberRow({
            label: "Extension Sync Server Port",
            desc: "Loopback HTTP/WS port used by the browser extension.",
            value: draft.ws_port,
            min: 1024,
            max: 65535,
            step: 1,
            onChange: (v) => patchDraft({ ws_port: Math.round(v) })
          }),
          createToggleRow({
            label: "Enable LAN Companion Server",
            desc: snapshot.lan_companion_running ? "Currently running on your local network." : "Currently stopped.",
            checked: draft.lan_companion_enabled,
            onChange: (v) => patchDraft({ lan_companion_enabled: v })
          }),
          createNumberRow({
            label: "LAN Companion Port",
            desc: "Port served for tablet/phone companion map.",
            value: draft.lan_companion_port,
            min: 1024,
            max: 65535,
            step: 1,
            onChange: (v) => patchDraft({ lan_companion_port: Math.round(v) })
          })
        ]
      })
    ];
  }

  function renderHudRadar(ctx) {
    const { draft, patchDraft, onResetSection } = ctx;
    const t = (k) => window.GH_UI_I18N.t(k);
    return [
      createViewHeader(t("nav.hud"), "In-game transparent Mini-HUD compass, Spot Guide cards, and 60fps Live Radar.", [
        el("button", {
          type: "button",
          class: "btn btn--sm",
          text: t("btn.reset_section"),
          on: { click: () => onResetSection("hud_radar") }
        })
      ]),
      createCard({
        title: "Mini-HUD Navigator",
        rows: [
          createToggleRow({
            label: "Enable Mini-HUD",
            desc: "Displays directional Tinh Tú compass arrow and nearest target info.",
            checked: draft.nav_hud_enabled,
            onChange: (v) => patchDraft({ nav_hud_enabled: v })
          }),
          createSelectRow({
            label: "HUD Position",
            desc: "Anchor preset inside the Genshin Impact viewport.",
            value: draft.nav_hud_position,
            options: [
              { value: "under_minimap", label: "Under Minimap" },
              { value: "right_of_minimap", label: "Right of Minimap" },
              { value: "top_center", label: "Top Center" },
              { value: "bottom_center", label: "Bottom Center" },
              { value: "custom", label: "Custom (Drag in-game)" }
            ],
            onChange: (v) => patchDraft({ nav_hud_position: v })
          }),
          createSelectRow({
            label: "Spot Guide Zoom Mode",
            desc: "Controls how the guide hotkey cycles card sizes.",
            value: draft.nav_hud_guide_zoom_mode,
            options: [
              { value: "cycle", label: "Cycle (Compact -> Large -> Close)" },
              { value: "compact", label: "Compact Only" },
              { value: "large", label: "Large Only" }
            ],
            onChange: (v) => patchDraft({ nav_hud_guide_zoom_mode: v })
          }),
          createToggleRow({
            label: "Visible in Screenshots / OBS Capture",
            desc: "Toggles WDA_NONE vs WDA_EXCLUDEFROMCAPTURE on HUD & Radar windows.",
            checked: draft.nav_hud_capture_visible,
            onChange: (v) => patchDraft({ nav_hud_capture_visible: v })
          })
        ],
        footer: el("div", { class: "btn-row" }, [
          el("button", {
            type: "button",
            class: "btn btn--sm",
            text: "Reset Custom HUD Position",
            disabled: !draft.nav_hud_custom_pos,
            on: { click: () => patchDraft({ nav_hud_custom_pos: null, nav_hud_position: "under_minimap" }) }
          })
        ])
      }),
      createCard({
        title: "Floating Live Radar Map",
        subtitle: "Zero CPU/RAM overhead when disabled.",
        rows: [
          createToggleRow({
            label: "Enable Live Radar",
            desc: "60fps north-up interactive radar overlay.",
            checked: draft.radar_enabled,
            onChange: (v) => patchDraft({ radar_enabled: v })
          }),
          createSliderRow({
            label: "Radar Zoom",
            desc: "Tile magnification level (-1.20 to 2.80).",
            value: draft.radar_zoom,
            min: -1.2,
            max: 2.8,
            step: 0.05,
            format: (v) => Number(v).toFixed(2),
            onChange: (v) => patchDraft({ radar_zoom: Number(v.toFixed(2)) })
          }),
          createSliderRow({
            label: "Radar Opacity",
            desc: "Window transparency (45% to 100%).",
            value: draft.radar_opacity,
            min: 0.45,
            max: 1.0,
            step: 0.01,
            format: (v) => `${Math.round(Number(v) * 100)}%`,
            onChange: (v) => patchDraft({ radar_opacity: Number(v.toFixed(2)) })
          })
        ],
        footer: el("div", { class: "btn-row" }, [
          el("button", {
            type: "button",
            class: "btn btn--sm",
            text: "Reset Radar Bounds",
            disabled: !draft.radar_rect,
            on: { click: () => patchDraft({ radar_rect: null }) }
          })
        ])
      })
    ];
  }

  function renderHotkeys(ctx) {
    const { draft, patchDraft, snapshot, conflictsPreview, onCheckConflicts, onResetSection } = ctx;
    const t = (k) => window.GH_UI_I18N.t(k);
    const actions = snapshot.hotkey_actions || Object.keys(HOTKEY_LABELS);
    const conflictActions = (conflictsPreview && conflictsPreview.actions) || {};

    const rows = [
      createToggleRow({
        label: t("hk.suppress"),
        desc: t("hk.suppress_desc"),
        checked: draft.hotkey_suppress_conflicts,
        onChange: (v) => {
          patchDraft({ hotkey_suppress_conflicts: v });
          onCheckConflicts({ suppress_enabled: v });
        }
      })
    ];

    for (const act of actions) {
      const field = `hotkey_${act}`;
      const [lbl, desc] = HOTKEY_LABELS[act] || [act, ""];
      const analysis = conflictActions[act] || {};
      rows.push(createHotkeyRow({
        label: lbl,
        desc,
        value: draft[field] || "",
        displayName: (snapshot.hotkey_displays && snapshot.hotkey_displays[act]) || draft[field] || "",
        conflicts: Array.isArray(analysis.conflicts) ? analysis.conflicts : [],
        onRecord: (combo) => {
          patchDraft({ [field]: combo });
          onCheckConflicts({ [field]: combo });
        }
      }));
    }

    return [
      createViewHeader(t("nav.hotkeys"), "Click any hotkey pill to rebind (Alt/Ctrl/Shift + key or Mouse4/5).", [
        el("button", {
          type: "button",
          class: "btn btn--sm",
          text: t("btn.reset_section"),
          on: { click: () => onResetSection("hotkeys") }
        })
      ]),
      createCard({
        title: "Keyboard & Mouse Bindings",
        subtitle: "Left-hand Alt-only defaults avoid Genshin Shift sprint conflicts.",
        rows
      })
    ];
  }

  function renderAudio(ctx) {
    const { draft, patchDraft, onTestAudio, onResetSection } = ctx;
    const t = (k) => window.GH_UI_I18N.t(k);
    const cues = draft.audio_cues || {};
    const patchCue = (k, val) => patchDraft({ audio_cues: { ...cues, [k]: val } });

    return [
      createViewHeader(t("nav.audio"), "Liyue silk-guzheng PCM chimes synthesized in-memory.", [
        el("button", {
          type: "button",
          class: "btn btn--sm",
          text: t("btn.test_chime"),
          on: { click: () => onTestAudio(draft.audio_volume) }
        }),
        el("button", {
          type: "button",
          class: "btn btn--sm",
          text: t("btn.reset_section"),
          on: { click: () => onResetSection("audio") }
        })
      ]),
      createCard({
        title: "Master Audio & Cue Channels",
        rows: [
          createToggleRow({
            label: "Enable Audio Feedback",
            desc: "Plays gentle synthesized chimes for map sync, marks, and alerts.",
            checked: draft.audio_enabled,
            onChange: (v) => patchDraft({ audio_enabled: v })
          }),
          createSliderRow({
            label: "Chime Volume",
            desc: "Headphone-safe gain level (0% to 100%).",
            value: draft.audio_volume,
            min: 0,
            max: 100,
            step: 1,
            format: (v) => `${Math.round(v)}%`,
            onChange: (v) => patchDraft({ audio_volume: Math.round(v) })
          }),
          createToggleRow({
            label: "Map Sync Chimes",
            desc: "Opening Map (M) sync confirmation.",
            checked: cues.map_sync,
            onChange: (v) => patchCue("map_sync", v)
          }),
          createToggleRow({
            label: "Pin Mark & Undo Chimes",
            desc: "Marking pins done or undoing marks.",
            checked: cues.pin_mark,
            onChange: (v) => patchCue("pin_mark", v)
          }),
          createToggleRow({
            label: "Navigation & Overlay Chimes",
            desc: "Target lock, route advances, HUD/Radar toggles.",
            checked: cues.nav,
            onChange: (v) => patchCue("nav", v)
          }),
          createToggleRow({
            label: "Alerts & Diagnostics",
            desc: "Warnings, errors, and Alt+F12 diagnostic capture.",
            checked: cues.alerts,
            onChange: (v) => patchCue("alerts", v)
          })
        ]
      })
    ];
  }

  function formatControllerLabel(ctrl) {
    if (!ctrl || typeof ctrl !== "object") return "Controller";
    const fam = String(ctrl.glyph_family || "xbox").toUpperCase();
    const backend = ctrl.backend === "rawinput_hid" ? "RawInput HID" : "XInput";
    const slotPart = typeof ctrl.slot === "number" ? ` Slot ${ctrl.slot + 1}` : "";
    const vidPid = ctrl.vid_pid ? ` · ${ctrl.vid_pid}` : "";
    return `${fam} (${backend}${slotPart}${vidPid})`;
  }

  function renderGamepad(ctx) {
    const { draft, patchDraft, snapshot, onResetSection, onRefreshSnapshot, onActivateSafeGamepadPreset } = ctx;
    const t = (k, v) => window.GH_UI_I18N.t(k, v);
    const gp = draft.gamepad || {};
    const gpStatus = snapshot.gamepad_status || {};
    const bindings = gp.bindings || {};
    const controllers = Array.isArray(gpStatus.connected_controllers) ? gpStatus.connected_controllers : [];

    const patchGp = (sub) => patchDraft({ gamepad: { ...gp, ...sub, user_configured: true } });
    const patchBinding = (act, val) => patchGp({ bindings: { ...bindings, [act]: val.trim().toLowerCase() } });

    const bindingRows = Object.keys(HOTKEY_LABELS).map((act) => {
      const [lbl] = HOTKEY_LABELS[act];
      const input = el("input", {
        class: "input",
        style: "width: 170px; font-family: var(--font-mono);",
        value: bindings[act] || "",
        placeholder: "e.g. r3+dpad_left",
        on: { change: (e) => patchBinding(act, e.target.value) }
      });
      return el("div", { class: "setting-row" }, [
        el("div", { class: "setting-info" }, [
          el("div", { class: "setting-label", text: lbl }),
          el("div", {
            class: "setting-desc",
            text: (gpStatus.display_bindings && gpStatus.display_bindings[act]) || "Unbound"
          })
        ]),
        el("div", { class: "setting-control" }, [input])
      ]);
    });

    const controllerNames = controllers.map(formatControllerLabel);
    const connText = controllers.length > 0
      ? t("gp.connected", { count: controllers.length, list: controllerNames.join(", ") })
      : t("gp.none");

    return [
      createViewHeader(t("nav.gamepad"), connText, [
        el("span", {
          class: `badge-pill ${controllers.length > 0 ? "badge-pill--ok" : "badge-pill--warn"}`,
          text: controllers.length > 0 ? `${controllers.length} Detected` : "0 Detected"
        }),
        el("button", {
          type: "button",
          class: "btn btn--sm",
          text: t("gp.refresh"),
          on: { click: () => onRefreshSnapshot() }
        }),
        el("button", {
          type: "button",
          class: "btn btn--sm btn--primary",
          text: t("gp.safe_preset"),
          on: { click: () => onActivateSafeGamepadPreset() }
        }),
        el("button", {
          type: "button",
          class: "btn btn--sm",
          text: t("btn.reset_section"),
          on: { click: () => onResetSection("gamepad") }
        })
      ]),
      createCard({
        title: "Controller Settings",
        rows: [
          createToggleRow({
            label: t("gp.enable"),
            desc: t("gp.enable_desc"),
            checked: gp.enabled,
            onChange: (v) => patchGp({ enabled: v })
          }),
          createToggleRow({
            label: t("gp.hud_safe"),
            desc: t("gp.hud_safe_desc"),
            checked: gp.hud_safe_area,
            onChange: (v) => patchGp({ hud_safe_area: v })
          }),
          createSelectRow({
            label: t("gp.glyph"),
            value: gp.glyph_style || "auto",
            options: [
              { value: "auto", label: "Auto-detect" },
              { value: "xbox", label: "Xbox" },
              { value: "playstation", label: "PlayStation" },
              { value: "nintendo", label: "Nintendo Switch" }
            ],
            onChange: (v) => patchGp({ glyph_style: v })
          }),
          createSliderRow({
            label: t("gp.trigger"),
            value: gp.trigger_threshold ?? 0.5,
            min: 0.1,
            max: 0.95,
            step: 0.05,
            format: (v) => `${Math.round(Number(v) * 100)}%`,
            onChange: (v) => patchGp({ trigger_threshold: Number(v.toFixed(2)) })
          }),
          createSliderRow({
            label: t("gp.deadzone"),
            value: gp.stick_deadzone ?? 0.25,
            min: 0.05,
            max: 0.6,
            step: 0.05,
            format: (v) => `${Math.round(Number(v) * 100)}%`,
            onChange: (v) => patchGp({ stick_deadzone: Number(v.toFixed(2)) })
          })
        ]
      }),
      createCard({
        title: "Controller Combo Bindings",
        subtitle: "Use tokens like lb+a, r3+dpad_left, view+menu (leave empty to unbind).",
        rows: bindingRows
      })
    ];
  }

  function renderUpdates(ctx) {
    const {
      draft, snapshot, repoFetchResult, repoBusy, buildLog,
      onAppUpdateAction, onRepoAction, onResetSection
    } = ctx;
    const t = (k) => window.GH_UI_I18N.t(k);
    const upd = snapshot.app_update || {};
    const phase = upd.phase || "idle";
    const curVer = `v${String(snapshot.app_version || "").replace(/^v/i, "")}`;
    const latVer = upd.latest_version ? `v${String(upd.latest_version).replace(/^v/i, "")}` : "";

    const statusBadgeClass = phase === "ready_to_install" || phase === "up_to_date"
      ? "badge-pill--ok"
      : phase === "available" || phase === "downloading" || phase === "verifying"
        ? "badge-pill--gold"
        : phase === "error"
          ? "badge-pill--err"
          : "badge-pill--cyan";

    const releaseRows = [
      el("div", { class: "ver-banner" }, [
        el("div", { class: "ver-pair" }, [
          el("span", { class: "setting-desc", text: "Current:" }),
          el("code", { class: "ver-code", text: curVer }),
          latVer && upd.has_update ? el("span", { class: "setting-desc", text: "->" }) : null,
          latVer && upd.has_update ? el("code", { class: "ver-code", text: latVer }) : null,
          upd.checksum_present ? el("span", { class: "badge-pill badge-pill--ok", text: "SHA-256 Verified" }) : null
        ]),
        el("span", { class: `badge-pill ${statusBadgeClass}`, text: phase.replaceAll("_", " ").toUpperCase() })
      ])
    ];

    if (phase === "downloading" || phase === "verifying") {
      const pct = Number(upd.progress_pct || 0);
      releaseRows.push(el("div", { class: "progress-track" }, [
        el("div", { class: "progress-fill", style: `width: ${pct}%;` })
      ]));
      releaseRows.push(el("div", {
        class: "setting-desc",
        text: `${pct}% (${Math.round((upd.downloaded_bytes || 0) / 1024)} / ${Math.round((upd.total_bytes || 0) / 1024)} KiB)`
      }));
    }

    if (upd.error) {
      releaseRows.push(el("div", { class: "conflict-tag conflict-tag--error", text: upd.error }));
    }

    if (upd.release_notes) {
      releaseRows.push(el("pre", { class: "notes-box", text: upd.release_notes }));
    }

    releaseRows.push(createSelectRow({
      label: t("updates.mode_label"),
      desc: t("updates.mode_desc"),
      value: draft.app_update_mode,
      options: [
        { value: "auto", label: t("updates.mode_auto") },
        { value: "notify", label: t("updates.mode_notify") },
        { value: "off", label: t("updates.mode_off") }
      ],
      onChange: (v) => onAppUpdateAction({ action: "set_mode", mode: v })
    }));

    const releaseActions = el("div", { class: "btn-row" }, [
      el("button", {
        type: "button",
        class: "btn btn--primary",
        text: t("btn.check_updates"),
        disabled: phase === "checking" || phase === "downloading" || phase === "verifying",
        on: { click: () => onAppUpdateAction({ action: "check", show_toast: true }) }
      }),
      upd.has_update && phase !== "ready_to_install" && phase !== "downloading" ? el("button", {
        type: "button",
        class: "btn",
        text: t("btn.download_update"),
        disabled: !upd.can_one_click,
        on: { click: () => onAppUpdateAction({ action: "download", show_toast: true }) }
      }) : null,
      phase === "ready_to_install" ? el("button", {
        type: "button",
        class: "btn btn--primary",
        text: t("btn.restart_update"),
        on: { click: () => onAppUpdateAction({ action: "install" }) }
      }) : null,
      phase === "downloading" ? el("button", {
        type: "button",
        class: "btn btn--danger",
        text: t("btn.cancel_download"),
        on: { click: () => onAppUpdateAction({ action: "cancel" }) }
      }) : null,
      el("button", {
        type: "button",
        class: "btn",
        text: t("btn.open_github"),
        on: { click: () => onAppUpdateAction({ action: "open_release" }) }
      })
    ]);

    const mapData = upd.map_data || {};
    const mapCard = createCard({
      title: t("updates.map_title"),
      subtitle: t("updates.map_sub"),
      badge: el("span", {
        class: "badge-pill",
        text: String(mapData.phase || "idle").replaceAll("_", " ").toUpperCase()
      }),
      rows: [
        el("div", { class: "setting-row" }, [
          el("div", { class: "setting-info" }, [
            el("div", { class: "setting-label", text: "Map Dataset Status" }),
            el("div", {
              class: "setting-desc",
              text: mapData.error
                ? `Error: ${mapData.error}`
                : mapData.restart_recommended
                  ? "Map datasets updated — restart recommended."
                  : "Synced with HoYoLAB map_version."
            })
          ]),
          el("div", { class: "setting-control" }, [
            el("button", {
              type: "button",
              class: "btn",
              text: t("btn.sync_map_data"),
              disabled: mapData.phase === "checking" || mapData.phase === "updating",
              on: { click: () => onAppUpdateAction({ action: "sync_map_data" }) }
            })
          ])
        ])
      ]
    });

    const repoState = repoFetchResult || snapshot.repo_sync || {};
    let repoCard;
    if (!repoState.is_git_repo) {
      repoCard = createCard({
        title: t("updates.repo_title"),
        subtitle: t("updates.repo_sub"),
        rows: [
          el("div", { class: "setting-row" }, [
            el("div", { class: "setting-desc", text: t("updates.repo_installed") })
          ])
        ]
      });
    } else {
      const remotes = repoState.remotes || {};
      const remoteKeys = Object.keys(remotes);
      const activeRemote = ctx.repoRemote && remoteKeys.includes(ctx.repoRemote)
        ? ctx.repoRemote
        : (remoteKeys.includes("upstream") ? "upstream" : (remoteKeys[0] || "origin"));
      const commits = Array.isArray(repoState.incoming_commits) ? repoState.incoming_commits : [];
      const behind = Number(repoState.behind || 0);

      const repoRows = [
        el("div", { class: "ver-banner" }, [
          el("div", { class: "ver-pair" }, [
            el("span", { class: "setting-desc", text: "Branch:" }),
            el("code", { class: "ver-code", text: repoState.branch || "unknown" }),
            el("code", { class: "ver-code", text: repoState.head_short || "-" }),
            repoState.dirty
              ? el("span", { class: "badge-pill badge-pill--warn", text: `${repoState.dirty_count} uncommitted` })
              : el("span", { class: "badge-pill badge-pill--ok", text: "Clean Tree" })
          ]),
          typeof repoState.behind === "number"
            ? el("span", {
                class: `badge-pill ${behind > 0 ? "badge-pill--gold" : "badge-pill--ok"}`,
                text: behind > 0 ? `${behind} behind ${activeRemote}/main` : `Up to date with ${activeRemote}/main`
              })
            : null
        ]),
        createSelectRow({
          label: "Target Remote",
          desc: remotes[activeRemote] || "Git remote for main branch sync",
          value: activeRemote,
          options: remoteKeys.map((k) => ({ value: k, label: `${k} (${remotes[k]})` })),
          onChange: (v) => ctx.setRepoRemote(v)
        })
      ];

      if (commits.length > 0) {
        repoRows.push(el("div", { class: "commit-list" }, commits.map((c) => el("div", { class: "commit-item" }, [
          el("span", { class: "commit-sha", text: c.short_hash }),
          el("span", { class: "commit-msg", text: c.subject, title: c.subject }),
          el("span", { class: "commit-meta", text: `${c.author} · ${c.relative_date}` })
        ]))));
      }

      if (buildLog) {
        repoRows.push(el("pre", { class: "code-box", text: buildLog }));
      }

      repoCard = createCard({
        title: t("updates.repo_title"),
        subtitle: t("updates.repo_sub"),
        rows: repoRows,
        footer: el("div", { class: "btn-row" }, [
          el("button", {
            type: "button",
            class: "btn btn--primary",
            text: t("btn.repo_fetch"),
            disabled: repoBusy,
            on: { click: () => onRepoAction({ action: "fetch", remote: activeRemote }) }
          }),
          el("button", {
            type: "button",
            class: "btn",
            text: t("btn.repo_pull"),
            disabled: repoBusy || repoState.dirty || repoState.branch !== "main",
            on: { click: () => onRepoAction({ action: "pull", remote: activeRemote }) }
          }),
          el("button", {
            type: "button",
            class: "btn",
            text: t("btn.repo_build"),
            disabled: repoBusy,
            on: { click: () => onRepoAction({ action: "build_exe" }) }
          })
        ])
      });
    }

    return [
      createViewHeader(t("nav.updates"), "Official verified releases for daily updates, plus repository main sync in Dev mode.", [
        el("button", {
          type: "button",
          class: "btn btn--sm",
          text: t("btn.reset_section"),
          on: { click: () => onResetSection("updates") }
        })
      ]),
      createCard({
        title: t("updates.releases_title"),
        subtitle: t("updates.releases_sub"),
        rows: releaseRows,
        footer: releaseActions
      }),
      mapCard,
      repoCard
    ];
  }

  function renderAdvanced(ctx) {
    const { draft, patchDraft, snapshot, onOpenFolder, onApplyRawJson, onResetSection } = ctx;
    const t = (k) => window.GH_UI_I18N.t(k);
    const hs = draft.hoyolab_sync || {};
    const patchHs = (sub) => patchDraft({ hoyolab_sync: { ...hs, ...sub } });

    const jsonArea = el("textarea", {
      class: "textarea",
      spellcheck: "false",
      value: JSON.stringify(draft, null, 4)
    });
    jsonArea.value = JSON.stringify(draft, null, 4);

    return [
      createViewHeader(t("nav.advanced"), "HoYoLAB dataset sync rules, local folders, and raw config.json editor."),
      createCard({
        title: "HoYoLAB Dataset Sync Policy",
        rows: [
          createToggleRow({
            label: "Auto-check Map Versions on Startup",
            desc: "Compares online detail_v2.map_version with local multimap_v4.json.",
            checked: hs.auto_check_on_startup,
            onChange: (v) => patchHs({ auto_check_on_startup: v })
          }),
          createSelectRow({
            label: "Map Dataset Update Mode",
            value: hs.auto_update_mode || "auto_download",
            options: [
              { value: "auto_download", label: "Auto Download" },
              { value: "notify_only", label: "Notify Only" },
              { value: "off", label: "Off" }
            ],
            onChange: (v) => patchHs({ auto_update_mode: v })
          })
        ]
      }),
      createCard({
        title: "Local Directories",
        subtitle: `Config file: ${snapshot.config_path}`,
        footer: el("div", { class: "btn-row" }, [
          el("button", { type: "button", class: "btn", text: t("btn.open_config_dir"), on: { click: () => onOpenFolder("config") } }),
          el("button", { type: "button", class: "btn", text: t("btn.open_diag_dir"), on: { click: () => onOpenFolder("diagnostics") } }),
          el("button", { type: "button", class: "btn", text: "Routes Folder", on: { click: () => onOpenFolder("routes") } }),
          el("button", { type: "button", class: "btn", text: "Map Data Cache", on: { click: () => onOpenFolder("data") } })
        ])
      }),
      createCard({
        title: "Raw config.json Inspector",
        subtitle: "Edit JSON directly and validate through AppConfig normalization.",
        rows: [jsonArea],
        footer: el("div", { class: "btn-row" }, [
          el("button", {
            type: "button",
            class: "btn btn--primary",
            text: t("btn.apply_json"),
            on: { click: () => onApplyRawJson(jsonArea.value) }
          }),
          el("button", {
            type: "button",
            class: "btn btn--danger",
            text: t("btn.reset_all"),
            on: { click: () => onResetSection("all") }
          })
        ])
      })
    ];
  }

  return {
    general: renderGeneral,
    hud: renderHudRadar,
    hotkeys: renderHotkeys,
    audio: renderAudio,
    gamepad: renderGamepad,
    updates: renderUpdates,
    advanced: renderAdvanced
  };
})();
