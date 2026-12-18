// Reusable DOM components & WebView2 IPC bridge (zero innerHTML sinks).
window.GH_COMPONENTS = (() => {
  let reqSeq = 1;
  const pending = new Map();
  const pushListeners = new Set();

  if (window.chrome && window.chrome.webview) {
    window.chrome.webview.addEventListener("message", (event) => {
      const msg = event.data;
      if (!msg || typeof msg !== "object") return;
      if (msg.push) {
        for (const fn of pushListeners) {
          try {
            fn(msg.push, msg.data);
          } catch (_) {}
        }
        return;
      }
      const entry = pending.get(msg.id);
      if (!entry) return;
      pending.delete(msg.id);
      if (msg.ok) {
        entry.resolve(msg.data);
      } else {
        entry.reject(new Error(msg.error || "Unknown error"));
      }
    });
  }

  function invoke(cmd, payload = {}) {
    if (!window.chrome || !window.chrome.webview) {
      return Promise.reject(new Error("WebView2 IPC bridge unavailable"));
    }
    const id = reqSeq++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      window.chrome.webview.postMessage({ id, cmd, payload });
    });
  }

  function onPush(fn) {
    pushListeners.add(fn);
    return () => pushListeners.delete(fn);
  }

  function el(tag, attrs = {}, children = []) {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) {
      if (v === null || v === undefined || v === false) continue;
      if (k === "class") node.className = v;
      else if (k === "text") node.textContent = v;
      else if (k === "on" && typeof v === "object") {
        for (const [ev, handler] of Object.entries(v)) {
          node.addEventListener(ev, handler);
        }
      } else if (k === "checked" || k === "disabled" || k === "selected") {
        node[k] = Boolean(v);
      } else if (k === "value") {
        node.value = v;
      } else {
        node.setAttribute(k, String(v));
      }
    }
    for (const child of Array.isArray(children) ? children : [children]) {
      if (child === null || child === undefined || child === false) continue;
      node.appendChild(typeof child === "string" ? document.createTextNode(child) : child);
    }
    return node;
  }

  function clear(node) {
    while (node.firstChild) node.removeChild(node.firstChild);
  }

  function createViewHeader(title, subtitle, rightNodes = []) {
    return el("div", { class: "view-header" }, [
      el("div", {}, [
        el("h2", { text: title }),
        subtitle ? el("p", { text: subtitle }) : null
      ]),
      rightNodes.length ? el("div", { class: "header-controls" }, rightNodes) : null
    ]);
  }

  function createCard({ title, subtitle, badge = null, rows = [], footer = null }) {
    const body = el("div", { class: "card-body" }, rows);
    if (footer) body.appendChild(footer);
    return el("section", { class: "card" }, [
      el("div", { class: "card-head" }, [
        el("div", { class: "card-head-titles" }, [
          el("h3", { text: title }),
          subtitle ? el("p", { text: subtitle }) : null
        ]),
        badge
      ]),
      body
    ]);
  }

  function createToggleRow({ label, desc, checked, extraControl = null, onChange }) {
    const input = el("input", {
      type: "checkbox",
      checked: Boolean(checked),
      on: { change: (e) => onChange(e.target.checked) }
    });
    const sw = el("label", { class: "switch" }, [
      input,
      el("span", { class: "switch-track" }, [
        el("span", { class: "switch-knob" })
      ])
    ]);
    return el("div", { class: "setting-row" }, [
      el("div", { class: "setting-info" }, [
        el("div", { class: "setting-label", text: label }),
        desc ? el("div", { class: "setting-desc", text: desc }) : null
      ]),
      el("div", { class: "setting-control" }, [extraControl, sw])
    ]);
  }

  function createSelectRow({ label, desc, value, options, onChange }) {
    const sel = el("select", {
      class: "select",
      on: { change: (e) => onChange(e.target.value) }
    }, options.map((opt) => el("option", {
      value: opt.value,
      text: opt.label,
      selected: String(opt.value) === String(value)
    })));
    sel.value = String(value);
    return el("div", { class: "setting-row" }, [
      el("div", { class: "setting-info" }, [
        el("div", { class: "setting-label", text: label }),
        desc ? el("div", { class: "setting-desc", text: desc }) : null
      ]),
      el("div", { class: "setting-control" }, [sel])
    ]);
  }

  function createNumberRow({ label, desc, value, min, max, step = 1, suffix = "", onChange }) {
    const input = el("input", {
      class: "input input--num",
      type: "number",
      min,
      max,
      step,
      value: String(value),
      on: {
        change: (e) => {
          const parsed = Number(e.target.value);
          if (Number.isFinite(parsed)) onChange(parsed);
        }
      }
    });
    return el("div", { class: "setting-row" }, [
      el("div", { class: "setting-info" }, [
        el("div", { class: "setting-label", text: label }),
        desc ? el("div", { class: "setting-desc", text: desc }) : null
      ]),
      el("div", { class: "setting-control" }, [
        input,
        suffix ? el("span", { class: "setting-desc", text: suffix }) : null
      ])
    ]);
  }

  function createSliderRow({ label, desc, value, min, max, step, format, onChange }) {
    const valEl = el("span", { class: "slider-val", text: format(value) });
    const slider = el("input", {
      class: "slider",
      type: "range",
      min,
      max,
      step,
      value: String(value),
      on: {
        input: (e) => {
          const num = Number(e.target.value);
          valEl.textContent = format(num);
        },
        change: (e) => onChange(Number(e.target.value))
      }
    });
    return el("div", { class: "setting-row" }, [
      el("div", { class: "setting-info" }, [
        el("div", { class: "setting-label", text: label }),
        desc ? el("div", { class: "setting-desc", text: desc }) : null
      ]),
      el("div", { class: "setting-control" }, [
        el("div", { class: "slider-wrap" }, [slider, valEl])
      ])
    ]);
  }

  const CODE_PUNCT_MAP = {
    Backquote: "`", Minus: "-", Equal: "=", BracketLeft: "[", BracketRight: "]",
    Backslash: "\\", Semicolon: ";", Quote: "'", Comma: ",", Period: ".", Slash: "/"
  };

  function captureComboFromEvent(e) {
    const mods = [];
    if (e.ctrlKey) mods.push("ctrl");
    if (e.altKey) mods.push("alt");
    if (e.shiftKey) mods.push("shift");

    if (e.type === "mousedown") {
      const mBtn = e.button === 1 ? "middle" : e.button === 3 ? "mouse4" : e.button === 4 ? "mouse5" : null;
      if (!mBtn) return null;
      return [...mods, mBtn].join("+");
    }

    const code = e.code || "";
    if (["ControlLeft", "ControlRight", "AltLeft", "AltRight", "ShiftLeft", "ShiftRight", "MetaLeft", "MetaRight"].includes(code)) {
      return null;
    }
    let keyName = null;
    if (code.startsWith("Key") && code.length === 4) keyName = code.slice(3).toLowerCase();
    else if (code.startsWith("Digit") && code.length === 6) keyName = code.slice(5);
    else if (/^F\d{1,2}$/.test(code)) keyName = code.toLowerCase();
    else if (CODE_PUNCT_MAP[code]) keyName = CODE_PUNCT_MAP[code];
    else if (["Space", "Tab", "Enter", "Backspace", "Delete", "Insert", "Home", "End", "PageUp", "PageDown"].includes(code)) {
      keyName = code.toLowerCase();
    } else if (e.key && e.key.length === 1) {
      keyName = e.key.toLowerCase();
    }
    if (!keyName) return null;
    return [...mods, keyName].join("+");
  }

  function createHotkeyRow({ label, desc, value, displayName, conflicts = [], onRecord }) {
    const t = (k) => window.GH_UI_I18N.t(k);
    const hasErr = conflicts.some((c) => c.severity === "error");
    const pill = el("button", {
      type: "button",
      class: `hotkey-pill${hasErr ? " has-error" : ""}`,
      text: displayName || value
    });

    let recording = false;
    const stopRec = () => {
      if (!recording) return;
      recording = false;
      pill.classList.remove("is-recording");
      pill.textContent = displayName || value;
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("mousedown", onMouseDown, true);
      invoke("hotkey_recording", { active: false }).catch(() => {});
    };

    const onKeyDown = (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") {
        stopRec();
        return;
      }
      const combo = captureComboFromEvent(e);
      if (combo) {
        stopRec();
        onRecord(combo);
      }
    };

    const onMouseDown = (e) => {
      if (e.target === pill && e.button === 0) return;
      const combo = captureComboFromEvent(e);
      if (combo) {
        e.preventDefault();
        e.stopPropagation();
        stopRec();
        onRecord(combo);
      } else if (e.button === 0) {
        stopRec();
      }
    };

    pill.addEventListener("click", () => {
      if (recording) {
        stopRec();
        return;
      }
      recording = true;
      pill.classList.add("is-recording");
      pill.textContent = t("hk.press_key");
      window.addEventListener("keydown", onKeyDown, true);
      window.addEventListener("mousedown", onMouseDown, true);
      invoke("hotkey_recording", { active: true }).catch(() => {});
    });

    const conflictNodes = conflicts.map((c) => {
      const sev = c.severity === "error" ? "error" : c.severity === "info" ? "info" : "warning";
      return el("div", {
        class: `conflict-tag conflict-tag--${sev}`,
        text: c.message || c.code || sev
      });
    });

    return el("div", { class: "setting-row" }, [
      el("div", { class: "setting-info" }, [
        el("div", { class: "setting-label", text: label }),
        desc ? el("div", { class: "setting-desc", text: desc }) : null,
        conflictNodes.length ? el("div", { class: "conflict-list" }, conflictNodes) : null
      ]),
      el("div", { class: "setting-control" }, [
        el("code", { class: "ver-code", text: value }),
        pill
      ])
    ]);
  }

  function createGamepadRow({
    label,
    desc,
    value,
    displayName,
    isRecording = false,
    liveDisplay = "",
    conflicts = [],
    onStartRecord,
    onCancelRecord,
    onClear
  }) {
    const t = (k) => window.GH_UI_I18N.t(k);
    const hasErr = conflicts.some((c) => c.severity === "error");
    const pillText = isRecording
      ? (liveDisplay || t("gp.press_chord"))
      : (displayName || value || "Unbound");
    const pill = el("button", {
      type: "button",
      class: `hotkey-pill${isRecording ? " is-recording" : ""}${hasErr ? " has-error" : ""}`,
      text: pillText,
      on: {
        click: () => {
          if (isRecording) onCancelRecord();
          else onStartRecord();
        }
      }
    });
    const clearBtn = value
      ? el("button", {
          type: "button",
          class: "btn btn--icon-clear",
          text: "×",
          title: "Clear binding",
          on: { click: () => onClear() }
        })
      : null;

    const conflictNodes = conflicts.map((c) => {
      const sev = c.severity === "error" ? "error" : c.severity === "info" ? "info" : "warning";
      return el("div", {
        class: `conflict-tag conflict-tag--${sev}`,
        text: c.message || c.code || sev
      });
    });

    return el("div", { class: "setting-row" }, [
      el("div", { class: "setting-info" }, [
        el("div", { class: "setting-label", text: label }),
        desc ? el("div", { class: "setting-desc", text: desc }) : null,
        conflictNodes.length ? el("div", { class: "conflict-list" }, conflictNodes) : null
      ]),
      el("div", { class: "setting-control" }, [
        value ? el("code", { class: "ver-code", text: value }) : null,
        el("div", { class: "gp-pill-wrap" }, [pill, clearBtn])
      ])
    ]);
  }

  return {
    invoke,
    onPush,
    el,
    clear,
    createViewHeader,
    createCard,
    createToggleRow,
    createSelectRow,
    createNumberRow,
    createSliderRow,
    createHotkeyRow,
    createGamepadRow
  };
})();
