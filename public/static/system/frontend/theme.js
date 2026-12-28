// Runs in <head>. Theme packages supply validated data only, never scripts or markup.
(() => {
    if (window.PearFrontend) return;
    const root = document.documentElement;
    const system = matchMedia('(prefers-color-scheme: dark)');
    const signal = 'pear:theme:revision';
    const defaults = {
        light: { primary: '#13724E', onPrimary: '#FFFFFF', surface: '#FFFFFF', background: '#F2F5F8',
            text: '#213042', muted: '#596778', border: '#E0E5EB', danger: '#B52A35', success: '#188452', warning: '#9C5204' },
        dark: { primary: '#80D7AC', onPrimary: '#111B2A', surface: '#1D2937', background: '#121B27',
            text: '#F2F4FA', muted: '#B8C0D0', border: '#3A4959', danger: '#FF9099', success: '#80D7AC', warning: '#F2BD73' },
    };
    const variants = { navigation: 'top', homepage: 'hero', listing: 'grid', detail: 'article', footer: 'simple', density: 'normal' };
    let snapshot = window.PearFrontendSnapshot || {};
    const personalKey = () => 'pear:frontend:mode:' + snapshot.scope + ':' + snapshot.id;
    const color = /^#[\da-f]{6}$/i;
    const variables = new Set();
    const reader = !!document.querySelector('link[href="/static/plugins/docs/reader.css"]');
    let readerMode;
    let pending;
    function set(name, value) {
        const prop = '--pear-' + name.replace(/[A-Z]/g, c => '-' + c.toLowerCase());
        variables.add(prop);
        root.style.setProperty(prop, value);
    }

    function foreground(hex) {
        const [r, g, b] = hex.slice(1).match(/../g).map(pair => {
            const v = parseInt(pair, 16) / 255;
            return v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4;
        });
        return r * .2126 + g * .7152 + b * .0722 > .179 ? '#000000' : '#ffffff';
    }

    function paint() {
        for (const name of variables) root.style.removeProperty(name);
        variables.clear();
        const { enabled, theme = {}, settings = {} } = snapshot;
        const personal = enabled && settings.allowPersonal !== false;
        for (const button of document.querySelectorAll('[data-pear-mode-toggle]')) button.hidden = !personal;
        if (reader) {
            const toggle = document.querySelector('.reader-bar .theme');
            if (toggle) toggle.hidden = !!enabled && !personal;
            if (enabled && readerMode === undefined) readerMode = root.dataset.theme;
            if (!enabled && readerMode !== undefined) {
                root.dataset.theme = readerMode;
                readerMode = undefined;
            }
        }
        if (!enabled) {
            for (const key of ['theme', 'mode', ...Object.keys(variants)]) root.removeAttribute('data-pear-' + key);
            return;
        }
        let preference;
        if (personal) {
            try { preference = localStorage.getItem(personalKey()); } catch { /* Browser storage may be unavailable. */ }
        }
        const mode = ['light', 'dark', 'system'].includes(preference) ? preference : settings.mode;
        const dark = mode === 'dark' || (mode === 'system' && system.matches);
        const view = dark ? 'dark' : 'light';
        const palette = { ...defaults[view], ...theme[view] };
        if (color.test(settings.primary)) {
            palette.primary = settings.primary;
            palette.onPrimary = foreground(settings.primary);
        }
        for (const [name, hex] of Object.entries(palette)) {
            if (color.test(hex)) set(name, hex);
        }
        const layout = { ...variants, width: 1120, radius: 8, ...theme.layout, ...settings };
        set('width', layout.width + 'px');
        set('radius', layout.radius + 'px');
        set('space', ({ compact: 14, normal: 22, comfortable: 32 })[layout.density] + 'px');
        root.dataset.pearTheme = snapshot.id;
        root.dataset.pearMode = view;
        if (reader) root.dataset.theme = view;
        for (const key of Object.keys(variants)) root.setAttribute('data-pear-' + key, layout[key]);
        for (const button of document.querySelectorAll('[data-pear-mode-toggle]')) {
            button.setAttribute('aria-label', dark ? '切换到浅色' : '切换到深色');
        }
    }

    function mode(value) {
        if (!snapshot.enabled || snapshot.settings?.allowPersonal === false || !['dark', 'light', 'system', ''].includes(value)) return;
        try { localStorage.setItem(personalKey(), value); } catch { return; }
        paint();
    }

    async function refresh() {
        if (document.hidden) return;
        if (pending) return pending;
        // Gallery CSP permits same-origin scripts but no fetch requests. Never relax it.
        pending = new Promise(resolve => {
            const script = document.createElement('script');
            script.src = '/frontend/theme/current.js';
            script.onload = script.onerror = () => { script.remove(); resolve(); };
            document.head.append(script);
        });
        await pending;
        pending = null;
        const next = window.PearFrontendSnapshot;
        if (next && typeof next.enabled === 'boolean') {
            if (!next.enabled && snapshot.enabled && document.querySelector('.pear-home')) {
                location.reload();
                return;
            }
            snapshot = next;
            paint();
        }
    }
    window.PearFrontend = { mode, refresh };
    paint();
    document.addEventListener('DOMContentLoaded', paint, { once: true });
    // The reader keeps its native preference while the site theme is disabled.
    if (reader) document.addEventListener('click', e => {
        if (snapshot.enabled && e.target.closest('.reader-bar .theme')) {
            e.stopPropagation();
            mode(root.dataset.pearMode === 'dark' ? 'light' : 'dark');
        }
    }, true);
    document.addEventListener('click', e => {
        if (e.target.closest('[data-pear-mode-toggle]')) mode(root.dataset.pearMode === 'dark' ? 'light' : 'dark');
    });
    system.addEventListener('change', paint);
    window.addEventListener('storage', e => {
        if (e.key === personalKey()) paint();
        if (e.key === signal) refresh();
    });
    document.addEventListener('visibilitychange', refresh);
    window.addEventListener('focus', refresh);
    window.addEventListener('pageshow', event => { if (event.persisted) refresh(); });
})();
