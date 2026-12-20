(() => {
  if (globalThis.__slatBridgeInstalled) {
    return;
  }
  globalThis.__slatBridgeInstalled = true;

  const emit = (payload) => {
    try {
      if (typeof globalThis.__slatEmit === "function") {
        globalThis.__slatEmit(JSON.stringify(payload));
      }
    } catch (_) {}
  };

  const hintTargets = new Map();
  let nextHintId = 1;

  function isEditableElement(el) {
    if (!el || el.nodeType !== 1) return false;
    if (el.isContentEditable) return true;
    const tag = el.tagName;
    if (tag === "TEXTAREA" || tag === "SELECT") return true;
    if (tag === "INPUT") {
      const t = (el.getAttribute("type") || "text").toLowerCase();
      return !["button", "submit", "reset", "checkbox", "radio", "file", "image", "hidden"].includes(t);
    }
    return false;
  }

  function deepActiveElement(root = document) {
    let cur = root.activeElement;
    while (cur && cur.shadowRoot && cur.shadowRoot.activeElement) {
      cur = cur.shadowRoot.activeElement;
    }
    return cur;
  }

  function reportFocus() {
    const active = deepActiveElement();
    emit({ kind: "input_focus", focused: isEditableElement(active) });
  }

  document.addEventListener("focusin", () => reportFocus(), true);
  document.addEventListener("focusout", () => {
    setTimeout(reportFocus, 0);
  }, true);

  function collectClickable(root, out) {
    const selector = [
      "a[href]",
      "button",
      "input:not([type='hidden'])",
      "select",
      "textarea",
      "[role='button']",
      "[role='link']",
      "[role='menuitem']",
      "[tabindex]:not([tabindex='-1'])",
      "[onclick]"
    ].join(",");

    const nodes = root.querySelectorAll(selector);
    for (const el of nodes) {
      const rect = el.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      if (rect.bottom < 0 || rect.right < 0 || rect.top > window.innerHeight || rect.left > window.innerWidth) {
        continue;
      }
      const style = window.getComputedStyle(el);
      if (style.visibility === "hidden" || style.display === "none" || parseFloat(style.opacity || "1") === 0) {
        continue;
      }
      const id = nextHintId++;
      hintTargets.set(id, el);
      out.push({
        id,
        x: rect.left,
        y: rect.top,
        width: rect.width,
        height: rect.height,
        tag: (el.tagName || "a").toLowerCase(),
      });
    }

    for (const host of root.querySelectorAll("*")) {
      if (host.shadowRoot) {
        collectClickable(host.shadowRoot, out);
      }
    }
  }

  function scanHints() {
    hintTargets.clear();
    nextHintId = 1;
    const hints = [];
    collectClickable(document, hints);
    emit({ kind: "hints_scanned", hints });
  }

  function activateHint(targetId, newSlat) {
    const el = hintTargets.get(targetId);
    if (!el) return;
    if (newSlat) {
      const anchor = el.closest ? el.closest("a[href]") : null;
      const href = anchor && anchor.href ? anchor.href : el.href;
      if (href) {
        emit({ kind: "open_requested", url: href });
        return;
      }
    }
    if (typeof el.focus === "function") el.focus();
    if (isEditableElement(el)) {
      reportFocus();
    } else if (typeof el.click === "function") {
      el.click();
    }
  }

  function blurActiveInput() {
    const active = deepActiveElement();
    if (active && typeof active.blur === "function") {
      active.blur();
    }
    emit({ kind: "input_focus", focused: false });
  }

  function injectCosmeticCss(cssText) {
    if (!cssText) return;
    let style = document.getElementById("__slat_cosmetic");
    if (!style) {
      style = document.createElement("style");
      style.id = "__slat_cosmetic";
      (document.head || document.documentElement).appendChild(style);
    }
    style.textContent = cssText;
  }

  function isInputUsable(el) {
    if (!el || el.disabled || el.readOnly) return false;
    const t = (el.getAttribute("type") || "text").toLowerCase();
    if (["hidden", "button", "submit", "reset", "checkbox", "radio", "file", "image"].includes(t)) {
      return false;
    }
    const style = window.getComputedStyle(el);
    return style.display !== "none" && style.visibility !== "hidden";
  }

  function collectInputs(root, out) {
    for (const el of root.querySelectorAll("input")) {
      if (isInputUsable(el)) out.push(el);
    }
    for (const host of root.querySelectorAll("*")) {
      if (host.shadowRoot) {
        collectInputs(host.shadowRoot, out);
      }
    }
  }

  function findFormInputs(scope) {
    const inputs = [];
    collectInputs(scope, inputs);
    const username = inputs.find((el) => {
      const t = (el.type || "text").toLowerCase();
      const ac = (el.autocomplete || "").toLowerCase();
      const name = (el.name || el.id || el.placeholder || el.getAttribute("aria-label") || "").toLowerCase();
      return (
        t === "email" ||
        ac === "username" ||
        ac === "email" ||
        (t === "text" && /(user|email|login|account|handle)/.test(name))
      );
    }) || inputs.find((el) => (el.type || "text").toLowerCase() === "text" || (el.type || "").toLowerCase() === "email");
    const passwords = inputs.filter((el) => (el.type || "").toLowerCase() === "password");
    const otp = inputs.find((el) => {
      const ac = (el.autocomplete || "").toLowerCase();
      const name = (el.name || el.id || el.placeholder || "").toLowerCase();
      return ac === "one-time-code" || /(otp|totp|2fa|mfa|code)/.test(name);
    });
    const isNew = passwords.some(
      (p) => (p.autocomplete || "").toLowerCase() === "new-password"
    ) || passwords.length > 1;
    return { username, password: passwords[0] || null, otp, isNew };
  }

  function scanLoginForms() {
    const forms = Array.from(document.forms);
    const scopes = forms.length > 0 ? forms : [document];
    for (const scope of scopes) {
      const found = findFormInputs(scope);
      if (found.password) {
        emit({
          kind: "login_form",
          has_username: Boolean(found.username),
          has_password: true,
          is_new_password: found.isNew,
        });
        break;
      }
    }
  }

  function setNativeValue(el, value) {
    if (!el || value == null) return;
    if (typeof el.focus === "function") el.focus();
    const proto = el.tagName === "TEXTAREA"
      ? HTMLTextAreaElement.prototype
      : HTMLInputElement.prototype;
    const desc = Object.getOwnPropertyDescriptor(proto, "value");
    if (desc && desc.set) {
      desc.set.call(el, value);
    } else {
      el.value = value;
    }
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }

  function fillCredentials(creds) {
    const active = deepActiveElement();
    const candidates = [];
    if (active && active.form) candidates.push(active.form);
    for (const form of document.forms) {
      if (!candidates.includes(form)) candidates.push(form);
    }
    candidates.push(document);

    let chosen = null;
    for (const scope of candidates) {
      const found = findFormInputs(scope);
      const matchesPassword = Boolean(creds.password && found.password);
      const matchesUser = Boolean(creds.username && found.username);
      const matchesOtp = Boolean(creds.otp && found.otp);
      if (matchesPassword || (matchesUser && !creds.password) || (matchesOtp && !creds.password)) {
        chosen = found;
        break;
      }
      if (!chosen && (found.username || found.password || found.otp)) {
        chosen = found;
      }
    }

    let filledAny = false;
    if (chosen) {
      if (creds.username && chosen.username) {
        setNativeValue(chosen.username, creds.username);
        filledAny = true;
      }
      if (creds.password && chosen.password) {
        setNativeValue(chosen.password, creds.password);
        filledAny = true;
      }
      if (creds.otp && chosen.otp) {
        setNativeValue(chosen.otp, creds.otp);
        filledAny = true;
      }
    }

    if (!filledAny && isEditableElement(active)) {
      const fallbackVal = creds.password || creds.username || creds.otp;
      if (fallbackVal) {
        setNativeValue(active, fallbackVal);
      }
    }
  }

  document.addEventListener("submit", (ev) => {
    const form = ev.target;
    if (!form || !form.querySelectorAll) return;
    const found = findFormInputs(form);
    if (found.password && found.password.value) {
      emit({
        kind: "login_submitted",
        url: location.href,
        title: document.title || "",
        username: found.username ? (found.username.value || "") : "",
        password: found.password.value,
      });
    }
  }, true);

  globalThis.__slatBridge = {
    scanHints,
    activateHint,
    blurActiveInput,
    injectCosmeticCss,
    fillCredentials,
    scanLoginForms,
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", scanLoginForms, { once: true });
  } else {
    scanLoginForms();
  }
  reportFocus();
})();
