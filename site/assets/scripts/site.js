(() => {
  // Click-to-copy buttons for build and CLI snippets
  document.querySelectorAll('[data-copy]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const text = btn.getAttribute('data-copy') || '';
      const label = btn.getAttribute('data-label') || 'Copy';
      const done = () => {
        btn.textContent = 'Copied';
        btn.classList.add('is-copied');
        window.setTimeout(() => {
          btn.textContent = label;
          btn.classList.remove('is-copied');
        }, 1200);
      };
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(done).catch(done);
      } else {
        done();
      }
    });
  });

  // Homepage interactive Strip / Adaptive Tile inspector
  const layoutRoot = document.querySelector('[data-layout-root]');
  if (layoutRoot) {
    const stage = layoutRoot.querySelector('[data-layout-stage]');
    const modeLabel = layoutRoot.querySelector('[data-layout-label]');
    const summaryEl = layoutRoot.querySelector('[data-layout-summary]');
    const pillEl = layoutRoot.querySelector('[data-layout-pill]');
    const buttons = layoutRoot.querySelectorAll('[data-layout-btn]');
    const slats = Array.from(layoutRoot.querySelectorAll('[data-slot]'));

    const modes = {
      strip: {
        badge: 'STRIP MODE',
        summary: 'Horizontal scrolling rail · widths 50% / 75% / 100% · ±1 preload margin',
        pill: '',
        items: [
          { title: 'Issue Queue', url: 'linear.app/team/inbox', meta: '50% preset', badge: 'SHIELD ON', state: 'VISIBLE', cls: '' },
          { title: 'Slat Architecture', url: 'github.com/xchrisbailey/slat', meta: '75% preset', badge: 'SHIELD ON', state: 'FOCUSED', cls: 'is-focused' },
          { title: 'CEF 158 Docs', url: 'docs.example/cef-osr', meta: '100% preset', badge: 'AWAKE', state: 'PRELOAD ±1', cls: 'is-preload' },
          { title: 'Archive Notes', url: 'notes.example/archive', meta: '75% preset', badge: 'HIDDEN', state: 'CULLED', cls: 'is-culled' },
        ],
      },
      'tile-2': {
        badge: 'TILE 1×2',
        summary: 'Side-by-side split · zero overlap · equal viewport halves',
        pill: '',
        items: [
          { title: 'Slat Architecture', url: 'github.com/xchrisbailey/slat', meta: 'Left half', badge: 'SHIELD ON', state: 'FOCUSED', cls: 'is-focused' },
          { title: 'CEF 158 Docs', url: 'docs.example/cef-osr', meta: 'Right half', badge: 'SHIELD ON', state: 'VISIBLE', cls: '' },
        ],
      },
      'tile-3': {
        badge: 'TILE 1+2',
        summary: 'Primary left pane + two stacked secondary panes on the right',
        pill: '',
        items: [
          { title: 'Slat Architecture', url: 'github.com/xchrisbailey/slat', meta: 'Primary pane', badge: 'SHIELD ON', state: 'FOCUSED', cls: 'is-focused' },
          { title: 'Issue Queue', url: 'linear.app/team/inbox', meta: 'Right top', badge: 'SHIELD ON', state: 'VISIBLE', cls: '' },
          { title: 'CEF 158 Docs', url: 'docs.example/cef-osr', meta: 'Right bottom', badge: 'SHIELD ON', state: 'VISIBLE', cls: '' },
        ],
      },
      'tile-4': {
        badge: 'TILE 2×2',
        summary: 'Balanced 2×2 grid · maximum 4 simultaneous live Slats',
        pill: '',
        items: [
          { title: 'Slat Architecture', url: 'github.com/xchrisbailey/slat', meta: 'Top left', badge: 'SHIELD ON', state: 'FOCUSED', cls: 'is-focused' },
          { title: 'Issue Queue', url: 'linear.app/team/inbox', meta: 'Top right', badge: 'SHIELD ON', state: 'VISIBLE', cls: '' },
          { title: 'CEF 158 Docs', url: 'docs.example/cef-osr', meta: 'Bottom left', badge: 'SHIELD ON', state: 'VISIBLE', cls: '' },
          { title: 'DevTools', url: '127.0.0.1/devtools/inspector', meta: 'Bottom right', badge: 'OSR SLAT', state: 'VISIBLE', cls: '' },
        ],
      },
      'tile-5': {
        badge: 'TILE 5+ WINDOW',
        summary: 'Sliding 4-Slat window tracks the focused Slat across 7 open pages',
        pill: '2–5 of 7',
        items: [
          { title: 'Pull Request #24', url: 'github.com/xchrisbailey/slat/pulls', meta: 'Slat 2 of 7', badge: 'SHIELD ON', state: 'VISIBLE', cls: '' },
          { title: 'Slat Architecture', url: 'github.com/xchrisbailey/slat', meta: 'Slat 3 of 7', badge: 'SHIELD ON', state: 'FOCUSED', cls: 'is-focused' },
          { title: 'Deadbolt Vault', url: 'daemon.sock // local', meta: 'Slat 4 of 7', badge: 'LIVE', state: 'VISIBLE', cls: '' },
          { title: 'CEF 158 Docs', url: 'docs.example/cef-osr', meta: 'Slat 5 of 7', badge: 'SHIELD ON', state: 'VISIBLE', cls: '' },
        ],
      },
    };

    const applyMode = (key) => {
      const cfg = modes[key];
      if (!cfg || !stage) return;
      stage.setAttribute('data-layout-mode', key);
      if (modeLabel) modeLabel.textContent = cfg.badge;
      if (summaryEl) summaryEl.textContent = cfg.summary;
      if (pillEl) {
        if (cfg.pill) {
          pillEl.textContent = cfg.pill;
          pillEl.hidden = false;
        } else {
          pillEl.hidden = true;
        }
      }
      buttons.forEach((btn) => {
        const active = btn.getAttribute('data-layout-btn') === key;
        btn.classList.toggle('is-active', active);
        btn.setAttribute('aria-pressed', active ? 'true' : 'false');
      });
      slats.forEach((el, idx) => {
        const item = cfg.items[idx];
        if (!item) {
          el.hidden = true;
          return;
        }
        el.hidden = false;
        el.className = 'layout-slat' + (item.cls ? ` ${item.cls}` : '');
        const stateEl = el.querySelector('[data-slat-state]');
        const titleEl = el.querySelector('[data-slat-title]');
        const urlEl = el.querySelector('[data-slat-url]');
        const metaEl = el.querySelector('[data-slat-meta]');
        const badgeEl = el.querySelector('[data-slat-badge]');
        if (stateEl) stateEl.textContent = item.state;
        if (titleEl) titleEl.textContent = item.title;
        if (urlEl) urlEl.textContent = item.url;
        if (metaEl) metaEl.textContent = item.meta;
        if (badgeEl) badgeEl.textContent = item.badge;
      });
    };

    buttons.forEach((btn) => {
      btn.addEventListener('click', () => {
        applyMode(btn.getAttribute('data-layout-btn') || 'strip');
      });
    });
  }

  // Mobile docs sidebar toggle
  const navToggle = document.querySelector('[data-nav-toggle]');
  const sidebar = document.querySelector('[data-docs-sidebar]');
  if (navToggle && sidebar) {
    navToggle.addEventListener('click', () => {
      const open = sidebar.classList.toggle('is-open');
      navToggle.setAttribute('aria-expanded', open ? 'true' : 'false');
    });
    sidebar.querySelectorAll('a').forEach((link) => {
      link.addEventListener('click', () => {
        sidebar.classList.remove('is-open');
        navToggle.setAttribute('aria-expanded', 'false');
      });
    });
  }
})();
