(() => {
  if (globalThis.__slatPasskeyRelayInstalled) {
    return;
  }
  globalThis.__slatPasskeyRelayInstalled = true;

  const NONCE = __SLAT_PASSKEY_NONCE__;
  const channel = new MessageChannel();

  channel.port1.onmessage = (ev) => {
    try {
      if (typeof globalThis.__slatPasskeyEmit === "function") {
        globalThis.__slatPasskeyEmit(JSON.stringify(ev.data));
      }
    } catch (_) {}
  };

  globalThis.__slatPasskeyDeliver = (msg) => {
    try {
      channel.port1.postMessage(msg);
    } catch (_) {}
  };

  window.postMessage({ __slatPasskeyPort: NONCE }, "*", [channel.port2]);
})();
