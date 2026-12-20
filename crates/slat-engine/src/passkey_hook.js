(() => {
  const NONCE = __SLAT_PASSKEY_NONCE__;
  const marker = Symbol.for("slat.deadbolt.passkeys");
  const proto = globalThis.CredentialsContainer?.prototype;
  if (!proto || proto[marker]) {
    return;
  }
  const ERRORS = new Set([
    "NotAllowedError",
    "SecurityError",
    "InvalidStateError",
    "AbortError",
    "NotSupportedError",
    "TypeError",
  ]);

  let port = null;
  let seq = 0;
  const waiting = new Map();
  const pendingSend = [];

  function flushOutbox() {
    if (!port || pendingSend.length === 0) return;
    while (pendingSend.length > 0) {
      port.postMessage(pendingSend.shift());
    }
  }

  function postToRelay(msg) {
    if (port) {
      port.postMessage(msg);
    } else {
      pendingSend.push(msg);
    }
  }

  window.addEventListener(
    "message",
    function accept(event) {
      if (
        !event.isTrusted ||
        port ||
        event.source !== window ||
        !event.data ||
        event.data.__slatPasskeyPort !== NONCE ||
        !event.ports ||
        !event.ports[0]
      ) {
        return;
      }
      event.stopImmediatePropagation();
      window.removeEventListener("message", accept, true);
      port = event.ports[0];
      port.onmessage = (m) => {
        const data = m.data;
        if (!data) return;
        const w = waiting.get(data.id);
        if (!w) return;
        waiting.delete(data.id);
        if (data.fallback) {
          return w.resolve({ fallback: true });
        }
        if (data.ok) {
          return w.resolve(data.result);
        }
        const name =
          data.error && typeof data.error.name === "string" && ERRORS.has(data.error.name)
            ? data.error.name
            : "NotAllowedError";
        const msg =
          (data.error && typeof data.error.message === "string" && data.error.message) ||
          "The operation either timed out or was not allowed.";
        if (name === "TypeError") {
          return w.reject(new TypeError(msg));
        }
        return w.reject(new DOMException(msg, name));
      };
      flushOutbox();
    },
    true,
  );

  function ask(op, payload, signal) {
    const id = ++seq;
    return new Promise((resolve, reject) => {
      let timer;
      const abort = () => {
        clearTimeout(timer);
        if (signal) signal.removeEventListener("abort", abort);
        if (!waiting.delete(id)) return;
        postToRelay({ id, op: "cancel" });
        reject(
          signal && signal.reason !== undefined
            ? signal.reason
            : new DOMException("The operation was aborted.", "AbortError"),
        );
      };
      const settle = (fn) => (v) => {
        clearTimeout(timer);
        if (signal) signal.removeEventListener("abort", abort);
        fn(v);
      };
      waiting.set(id, { resolve: settle(resolve), reject: settle(reject) });
      if (op === "capabilities") {
        timer = setTimeout(() => {
          const pending = waiting.get(id);
          if (waiting.delete(id) && pending) {
            pending.resolve({ ready: false });
          }
        }, 2000);
      }
      postToRelay({ id, op, payload });
      if (signal) {
        signal.addEventListener("abort", abort);
      }
    });
  }

  function bytes(source) {
    if (source instanceof ArrayBuffer) return new Uint8Array(source);
    if (ArrayBuffer.isView(source)) {
      return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
    }
    return undefined;
  }

  function b64url(source) {
    const b = bytes(source);
    if (!b) return undefined;
    let s = "";
    for (let i = 0; i < b.length; i++) s += String.fromCharCode(b[i]);
    return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }

  function fromB64url(s) {
    const pad = "=".repeat((4 - (s.length % 4)) % 4);
    const bin = atob(s.replace(/-/g, "+").replace(/_/g, "/") + pad);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out.buffer;
  }

  function materialize(list) {
    if ((typeof list !== "object" && typeof list !== "function") || list === null) {
      return list;
    }
    const iterator = list[Symbol.iterator];
    if (typeof iterator !== "function") return list;
    return Array.from({ [Symbol.iterator]: () => iterator.call(list) });
  }

  const LISTS = {
    get: ["allowCredentials"],
    create: ["excludeCredentials", "pubKeyCredParams"],
  };

  const own = (target, key, value) =>
    Object.defineProperty(target, key, {
      value,
      enumerable: true,
      configurable: true,
      writable: true,
    });

  function snapshot(kind, options, publicKey) {
    const pk = Object.create(publicKey);
    for (const key of LISTS[kind]) {
      own(pk, key, materialize(publicKey[key]));
    }
    return own(Object.create(options), "publicKey", pk);
  }

  function ids(list, skipNonPublicKey) {
    if (list === undefined || list === null) return undefined;
    if (typeof list !== "object" || typeof list[Symbol.iterator] !== "function") {
      throw new TypeError("credential list is invalid");
    }
    const out = [];
    for (const c of list) {
      const id = c && c.type === "public-key" ? b64url(c.id) : undefined;
      if (!id) {
        if (skipNonPublicKey) {
          continue;
        }
        out.push(null);
      } else {
        out.push(id);
      }
    }
    return out;
  }

  function algorithms(list) {
    if (list === undefined) return undefined;
    if (!Array.isArray(list)) {
      throw new TypeError("pubKeyCredParams must be a sequence");
    }
    return list.map((p) => (p && p.type === "public-key" && typeof p.alg === "number" ? p.alg : null));
  }

  function unsupportedExtensions(publicKey, kind) {
    let extensions;
    try {
      extensions = publicKey && publicKey.extensions;
    } catch {
      return true;
    }
    if (typeof extensions !== "object" || extensions === null) return false;
    try {
      const enforcedProtection = extensions.enforceCredentialProtectionPolicy === true;
      for (const [key, value] of Object.entries(extensions)) {
        if (value === undefined || value === null) continue;
        if (key === "credProps" || key === "uvm" || key === "minPinLength") continue;
        if (key === "appidExclude" && kind === "create") continue;
        if (key === "enforceCredentialProtectionPolicy" && value === false) continue;
        if (key === "credentialProtectionPolicy" && !enforcedProtection) continue;
        if (
          key === "largeBlob" &&
          kind === "create" &&
          !(value && typeof value === "object" && value.support === "required")
        ) {
          continue;
        }
        if (key === "hmacCreateSecret" && value === false) continue;
        if (
          key === "payment" &&
          (!value || (typeof value === "object" && value.isPayment === false))
        ) {
          continue;
        }
        return true;
      }
    } catch {
      return true;
    }
    return false;
  }

  function asksCredProps(options) {
    try {
      return Boolean(options.publicKey.extensions && options.publicKey.extensions.credProps);
    } catch {
      return false;
    }
  }

  const text = (v) => (typeof v === "string" ? v : undefined);

  function serializeGet(options) {
    const pk = options.publicKey;
    const challenge = b64url(pk.challenge);
    if (!challenge) {
      throw new TypeError("missing challenge");
    }
    return {
      challenge,
      rpId: text(pk.rpId),
      allow: ids(pk.allowCredentials, false),
      userVerification: text(pk.userVerification),
      mediation: text(options.mediation),
      hasUnsupportedExtensions: unsupportedExtensions(pk, "get"),
    };
  }

  function serializeCreate(options) {
    const pk = options.publicKey;
    const challenge = b64url(pk.challenge);
    const userId = b64url(pk.user && pk.user.id);
    if (!challenge || !userId) {
      throw new TypeError("missing challenge or user.id");
    }
    const select = pk.authenticatorSelection || {};
    return {
      challenge,
      rpId: text(pk.rp && pk.rp.id),
      user: {
        id: userId,
        name: String((pk.user && pk.user.name) ?? ""),
        displayName: String((pk.user && pk.user.displayName) ?? ""),
      },
      algorithms: algorithms(pk.pubKeyCredParams),
      exclude: ids(pk.excludeCredentials, true) || [],
      userVerification: text(select.userVerification),
      attachment: text(select.authenticatorAttachment),
      attestation: text(pk.attestation),
      hasUnsupportedExtensions: unsupportedExtensions(pk, "create"),
    };
  }

  const define = (target, props) => {
    for (const [key, value] of Object.entries(props)) {
      Object.defineProperty(target, key, {
        value,
        writable: typeof value === "function",
        enumerable: false,
        configurable: true,
      });
    }
    return target;
  };

  const tryDefine = (target, key, value) => {
    try {
      const desc = Object.getOwnPropertyDescriptor(target, key);
      if (desc && desc.configurable === false) return false;
      Object.defineProperty(target, key, {
        value,
        writable: typeof value === "function",
        enumerable: desc ? desc.enumerable : false,
        configurable: true,
      });
      return true;
    } catch {
      return false;
    }
  };

  const TRANSPORTS = ["internal"];

  function buildCredential(kind, r, credProps) {
    const PKC = globalThis.PublicKeyCredential;
    const rawId = fromB64url(r.credentialId);
    const clientDataJSON = fromB64url(r.clientDataJSON);
    let response;
    let jsonResponse;
    if (kind === "create") {
      const authenticatorData = fromB64url(r.authenticatorData);
      const publicKey = fromB64url(r.publicKey);
      response = Object.create(
        globalThis.AuthenticatorAttestationResponse?.prototype ?? Object.prototype,
      );
      define(response, {
        clientDataJSON,
        attestationObject: fromB64url(r.attestationObject),
        getTransports: () => TRANSPORTS.slice(),
        getAuthenticatorData: () => authenticatorData.slice(0),
        getPublicKey: () => publicKey.slice(0),
        getPublicKeyAlgorithm: () => -7,
      });
      jsonResponse = {
        clientDataJSON: r.clientDataJSON,
        attestationObject: r.attestationObject,
        authenticatorData: r.authenticatorData,
        publicKey: r.publicKey,
        publicKeyAlgorithm: -7,
        transports: TRANSPORTS.slice(),
      };
    } else {
      response = Object.create(
        globalThis.AuthenticatorAssertionResponse?.prototype ?? Object.prototype,
      );
      define(response, {
        clientDataJSON,
        authenticatorData: fromB64url(r.authenticatorData),
        signature: fromB64url(r.signature),
        userHandle: r.userHandle ? fromB64url(r.userHandle) : null,
      });
      jsonResponse = {
        clientDataJSON: r.clientDataJSON,
        authenticatorData: r.authenticatorData,
        signature: r.signature,
        userHandle: r.userHandle ? r.userHandle : null,
      };
    }

    const extensions = kind === "create" && credProps ? { credProps: { rk: true } } : {};
    const cred = Object.create(PKC?.prototype ?? Object.prototype);
    define(cred, {
      id: r.credentialId,
      rawId,
      type: "public-key",
      response,
      authenticatorAttachment: "platform",
      getClientExtensionResults: () => ({ ...extensions }),
      toJSON: () => ({
        id: r.credentialId,
        rawId: r.credentialId,
        type: "public-key",
        authenticatorAttachment: "platform",
        clientExtensionResults: { ...extensions },
        response: jsonResponse,
      }),
    });
    return cred;
  }

  tryDefine(proto, marker, true);

  const PKC = globalThis.PublicKeyCredential;
  if (PKC) {
    const ready = async () => {
      if (!window.isSecureContext) return false;
      try {
        const res = await ask("capabilities", null);
        return Boolean(res && res.ready === true);
      } catch {
        return false;
      }
    };

    for (const name of [
      "isUserVerifyingPlatformAuthenticatorAvailable",
      "isConditionalMediationAvailable",
    ]) {
      const native = PKC[name];
      tryDefine(PKC, name, async () => {
        if (await ready()) return true;
        return typeof native === "function" ? Boolean(await native.call(PKC)) : false;
      });
    }

    const nativeCapabilities = PKC.getClientCapabilities;
    tryDefine(PKC, "getClientCapabilities", async () => {
      const native =
        typeof nativeCapabilities === "function" ? await nativeCapabilities.call(PKC) : {};
      if (!(await ready())) return native;
      return {
        ...native,
        conditionalGet: true,
        passkeyPlatformAuthenticator: true,
        userVerifyingPlatformAuthenticator: true,
        relatedOrigins: false,
      };
    });
  }

  const originalGet = proto.get;
  const originalCreate = proto.create;

  const hook = (kind, original, self, given) => {
    const publicKey = given && given.publicKey;
    if (!publicKey || (typeof publicKey !== "object" && typeof publicKey !== "function")) {
      return original.call(self, given);
    }
    let options;
    try {
      options = snapshot(kind, given, publicKey);
    } catch (err) {
      return Promise.reject(err);
    }
    const native = () => original.call(self, options);
    if (!window.isSecureContext) return native();
    let payload;
    try {
      payload = kind === "get" ? serializeGet(options) : serializeCreate(options);
    } catch {
      return native();
    }
    if (options.signal && options.signal.aborted) {
      return Promise.reject(
        options.signal.reason !== undefined
          ? options.signal.reason
          : new DOMException("The operation was aborted.", "AbortError"),
      );
    }
    return (async () => {
      const r = await ask(kind, payload, options.signal);
      if (r && r.fallback) {
        return native();
      }
      return buildCredential(kind, r, kind === "create" && asksCredProps(options));
    })();
  };

  for (const [name, original] of [
    ["get", originalGet],
    ["create", originalCreate],
  ]) {
    if (typeof original !== "function") continue;
    const fn = function (options) {
      return hook(name, original, this, options);
    };
    if (!tryDefine(proto, name, fn)) {
      try {
        proto[name] = fn;
      } catch (_) {}
    }
  }
})();
