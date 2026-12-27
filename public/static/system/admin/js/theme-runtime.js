// Loaded synchronously in the common head, before the login app or any Pear widgets.
(() => {
    if (window.PearTheme) return;

    const root = document.documentElement;
    const defaultTheme = { id: 'pear', revision: 0, theme: {}, settings: {}, scope: 'local' };
    const system = matchMedia('(prefers-color-scheme: dark)');
    const narrow = matchMedia('(max-width: 768px)');
    const signal = 'pear:theme:revision';
    const safeColor = /^#[\da-f]{6}$/i;
    const defaults = {
        light: {
            primary: '#13724E', onPrimary: '#FFFFFF', surface: '#FFFFFF', background: '#F2F5F8',
            text: '#213042', muted: '#596778', border: '#E0E5EB', danger: '#B52A35',
            success: '#188452', warning: '#9C5204', disabled: '#78828B', chart2: '#61B3C4', chart3: '#BD791F',
        },
        dark: {
            primary: '#80D7AC', onPrimary: '#111B2A', surface: '#1D2937', background: '#121B27',
            text: '#F2F4FA', muted: '#B8C0D0', border: '#3A4959', danger: '#FF9099',
            success: '#80D7AC', warning: '#F2BD73', disabled: '#91A0AD', chart2: '#90CFDB', chart3: '#EEBB7D',
        },
    };
    let snapshot = window.PearThemeSnapshot || defaultTheme;
    let shell;
    let navigation;
    let refreshId = 0;
    let lastLoaded = 0;
    let navigationData = [];
    let menuWidth = -1;
    const memory = new Map();
    const read = key => {
        try { return localStorage.getItem(key); }
        catch { return memory.get(key) ?? null; }
    };
    function write(key, value) {
        try { localStorage.setItem(key, String(value)); }
        catch { memory.set(key, String(value)); }
    }

    // Older clients stored preferences at origin scope. Import them once, only for the original Pear theme.
    const legacyKeys = {
        'theme-color': /^[1-5]$/,
        'theme-color-color': /^(?:#[0-9a-f]{6}|darkgray)$/i,
        'theme-menu': /^(?:light|dark)-theme$/,
        'theme-header': /^(?:light|dark|auto)-theme$/,
        'theme-banner': /^(true|false)$/,
        'auto-head': /^(true|false)$/,
        'muilt-tab': /^(true|false)$/,
        'control': /^(true|false)$/,
        'footer': /^(true|false)$/,
        dark: /^(true|false)$/,
    };
    const prefix = () => 'pear:ui:' + encodeURIComponent(snapshot.scope || 'local') + ':' + snapshot.id + ':';
    const managed = () => snapshot.id !== 'pear' || Object.keys(snapshot.settings || {}).length !== 0;
    const preferences = {
        getItem(key) {
            const value = read(prefix() + key);
            if (key === 'appearance') return ['system', 'light', 'dark'].includes(value) ? value : null;
            return legacyKeys[key]?.test(value) ? value : null;
        },
        setItem(key, value) {
            if (key === 'appearance' || legacyKeys[key]?.test(String(value))) write(prefix() + key, value);
        },
    };
    function importLegacy() {
        if (managed() || snapshot.scope === 'anonymous' || read('pear:ui:migrated') !== null || snapshot === defaultTheme) return;
        for (const [key, rule] of Object.entries(legacyKeys)) {
            const value = read(key);
            if (rule.test(value) && preferences.getItem(key) === null) preferences.setItem(key, value);
        }
        write('pear:ui:migrated', 'true');
    }
    function luminance(color) {
        const [r, g, b] = [1, 3, 5].map(i => {
            const c = parseInt(color.slice(i, i + 2), 16) / 255;
            return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
        });
        return r * 0.2126 + g * 0.7152 + b * 0.0722;
    }
    function palette(mode) {
        const supplied = snapshot.theme?.[mode] || {};
        const colors = { ...defaults[mode], ...supplied };
        const override = snapshot.settings?.primary;
        if (safeColor.test(override)) {
            colors.primary = override;
            colors.onPrimary = luminance(override) > 0.179 ? '#000000' : '#FFFFFF';
        }
        if (!managed()) {
            colors.primary = preferences.getItem('theme-color-color') || (snapshot.scope === 'anonymous' ? '#16BAAA' : '#5FB878');
            colors.onPrimary = '#FFFFFF';
        }
        const primary = luminance(colors.primary);
        const surface = luminance(colors.surface);
        colors.link = (Math.max(primary, surface) + 0.05) / (Math.min(primary, surface) + 0.05) >= 4.5
            ? colors.primary : colors.text;
        colors.chart1 ||= colors.primary;
        colors.onDanger = luminance(colors.danger) > 0.179 ? '#000000' : '#FFFFFF';
        colors.onWarning = luminance(colors.warning) > 0.179 ? '#000000' : '#FFFFFF';
        colors.focus ||= colors.link;
        colors.hover ||= 'color-mix(in srgb, var(--pear-primary) 8%, var(--pear-surface))';
        colors.selected ||= 'color-mix(in srgb, var(--pear-primary) 15%, var(--pear-surface))';
        return colors;
    }
    function loginImage() {
        const path = snapshot.loginImage;
        if (!path || !/^\/[^/\\]/.test(path)) return null;
        const url = new URL(path, location.href);
        return url.origin === location.origin ? url.href : null;
    }
    function activeMode() {
        if (!managed()) return preferences.getItem('dark') === 'true' ? 'dark' : 'light';
        const settings = snapshot.settings || {};
        const personal = settings.allowPersonal === false ? null : preferences.getItem('appearance');
        const mode = personal || settings.mode || 'light';
        return mode === 'system' ? (system.matches ? 'dark' : 'light') : mode;
    }

    function updateShell(dark) {
        if (!shell) return;
        shell.isdrak = dark;
        shell.menuSkin(navigation === 'side-light' ? 'light-theme' : 'dark-theme');
        shell.headerSkin(managed() ? 'light-theme' : preferences.getItem('theme-header') || 'light-theme');
        shell.bannerSkin(!managed() && preferences.getItem('theme-banner') === 'true');
        shell.footer(preferences.getItem('footer') === 'true');
        document.querySelectorAll('.layui-header .setting').forEach(el => el.hidden = managed());
        const menu = document.getElementById('pear-appearance');
        if (menu) {
            menu.hidden = !managed() || snapshot.settings?.allowPersonal === false;
            const options = menu.querySelectorAll('button');
            const value = preferences.getItem('appearance') || '';
            for (const el of options) el.setAttribute('aria-pressed', String(el.value === value));
        }
        renderNavigation();
    }

    function paint() {
        const mode = activeMode();
        const colors = palette(mode);
        const settings = snapshot.settings || {};
        const layout = snapshot.theme?.layout || {};
        const dark = mode === 'dark';
        const previous = root.dataset.pearNavigation;
        navigation = managed() ? settings.navigation || layout.navigation || 'side-dark'
            : preferences.getItem('theme-menu') === 'light-theme' ? 'side-light' : 'side-dark';
        root.dataset.pearTheme = snapshot.id;
        root.dataset.pearMode = mode;
        root.dataset.pearLogin = snapshot.theme?.login?.layout || 'split';
        root.dataset.pearNavigation = navigation;
        root.dataset.pearDensity = settings.density || layout.density || 'normal';
        root.toggleAttribute('data-pear-managed', managed());
        for (const [key, color] of Object.entries(colors)) {
            root.style.setProperty('--pear-' + key.replace(/[A-Z]/g, x => '-' + x.toLowerCase()), color);
        }
        root.style.setProperty('--global-primary-color', colors.primary);
        root.style.setProperty('--global-border-radius', (settings.radius ?? layout.radius ?? 4) + 'px');
        document.body?.classList.toggle('pear-admin-dark', dark);
        const banner = document.querySelector('body > .login-page .login-bg-img');
        if (banner) {
            const fallback = '/static/system/admin/images/banner.png';
            banner.onerror = () => { banner.onerror = null; banner.src = fallback; };
            banner.src = loginImage() || fallback;
        }
        updateShell(dark);
        document.dispatchEvent(new CustomEvent('pear:theme', { detail: { mode, colors, snapshot } }));
        if (previous && previous !== navigation) {
            // Move only the shell. Editors, open dialogs, and their unsaved inputs keep their DOM.
            requestAnimationFrame(() => window.dispatchEvent(new Event('resize')));
        }
    }
    function receive(next) {
        if (!next || !next.id || !Number.isSafeInteger(next.revision)) return;
        // Revision zero also signals a forced or fault-tolerant fallback to built-in Pear.
        if (next.revision !== 0 && next.scope === snapshot.scope && next.revision < snapshot.revision) return;
        snapshot = window.PearThemeSnapshot = next;
        importLegacy();
        paint();
        for (const frame of document.querySelectorAll('iframe')) {
            try { frame.contentWindow?.PearTheme?.receive(next); }
            catch { /* The remote marketplace and other origins manage their own appearance. */ }
        }
    }
    function repaint() { receive(snapshot); }

    function owner() {
        try { return window.parent !== window && window.parent.PearTheme; }
        catch { return null; }
    }
    async function refresh(announce = false) {
        const parent = owner();
        if (parent) return parent.refresh(announce);
        const request = ++refreshId;
        const response = await fetch('/system/theme/current.json', { cache: 'no-store', credentials: 'same-origin' });
        if (!response.ok) throw new Error('外观更新失败，请刷新页面');
        const next = await response.json();
        if (request === refreshId) {
            lastLoaded = Date.now();
            if (next.scope !== snapshot.scope || next.revision !== snapshot.revision || next.id !== snapshot.id) {
                receive(next);
            }
        }
        if (announce) write(signal, Date.now() + ':' + next.revision);
    }

    // The top bar mirrors the role-filtered Pear menu and delegates every leaf back to its original link.
    function makeItem(item) {
        if (String(item.type) === '0') {
            const branches = (item.children || []).map(makeItem).filter(Boolean);
            if (!branches.length) return null;
            return group(item.title, branches);
        }
        if (String(item.type) !== '1') return null;
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = item.title;
        button.dataset.id = item.id;
        button.addEventListener('click', () => {
            const link = Array.from(document.querySelectorAll('#side a[menu-id]')).find(
                el => el.getAttribute('menu-id') === String(item.id),
            );
            if (!link) return;
            link.click();
            const top = button.closest('.pear-top-menu');
            top.querySelectorAll('details[open]').forEach(el => el.open = false);
            top.querySelectorAll('[aria-current]').forEach(el => el.removeAttribute('aria-current'));
            button.setAttribute('aria-current', 'page');
            const parent = button.closest('.pear-top-menu > details');
            if (parent) parent.querySelector('summary')?.focus();
        });
        return button;
    }
    function group(title, children) {
        const details = document.createElement('details');
        const summary = document.createElement('summary');
        summary.textContent = title;
        const list = document.createElement('div');
        list.append(...children);
        details.append(summary, list);
        return details;
    }
    function renderNavigation() {
        const menu = document.querySelector('.pear-top-menu');
        if (!menu) return;
        if (navigation !== 'top' || narrow.matches || !navigationData.length) {
            menuWidth = -1;
            menu.replaceChildren();
            return;
        }
        if (menuWidth === menu.clientWidth) return;
        menuWidth = menu.clientWidth;
        const children = navigationData.map(makeItem).filter(Boolean);
        menu.replaceChildren(...children);
        if (menu.scrollWidth <= menu.clientWidth) return;
        const overflow = group('更多', []);
        menu.append(overflow);
        while (menu.scrollWidth > menu.clientWidth && children.length) {
            overflow.lastChild.prepend(children.pop());
        }
    }
    function bindNavigation() {
        const menu = document.querySelector('.pear-top-menu');
        if (!menu) return;
        menu.addEventListener('toggle', event => {
            const target = event.target;
            if (!target.open || target.parentElement !== menu) return;
            for (const sibling of menu.children) if (sibling !== target && sibling.open) sibling.open = false;
            const panel = target.lastElementChild;
            panel.style.right = panel.getBoundingClientRect().right > document.documentElement.clientWidth - 12 ? '0' : '';
        }, true);
        document.addEventListener('click', event => {
            for (const dropdown of document.querySelectorAll('.pear-top-menu > details[open], #pear-appearance details[open]')) {
                if (!dropdown.contains(event.target)) dropdown.open = false;
            }
        });
        document.addEventListener('keydown', event => {
            if (event.key !== 'Escape') return;
            const dropdown = event.target.closest('details[open]');
            if (dropdown && dropdown.closest('.pear-top-menu, #pear-appearance')) {
                dropdown.open = false;
                dropdown.querySelector('summary').focus();
            } else if (narrow.matches && !document.body.classList.contains('pear-mini')) {
                document.querySelector('.pear-cover')?.click();
                document.querySelector('.pear-collapsed-pe a')?.focus();
            }
        });
        menu.addEventListener('keydown', event => {
            if (!['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(event.key)) return;
            event.preventDefault();
            const parent = event.target.closest('.pear-top-menu > details, .pear-top-menu > button');
            if (event.key === 'ArrowDown' && event.target.tagName === 'SUMMARY') event.target.parentElement.open = true;
            const horizontal = event.key === 'ArrowLeft' || event.key === 'ArrowRight';
            const targets = Array.from(menu.querySelectorAll(horizontal ? ':scope > button, :scope > details > summary' : 'button, summary'))
                .filter(el => el.getClientRects().length);
            const pos = targets.indexOf(horizontal && parent?.tagName === 'DETAILS' ? parent.firstChild : event.target);
            const shift = event.key === 'ArrowDown' || event.key === 'ArrowRight' ? 1 : -1;
            targets[(pos + shift + targets.length) % targets.length]?.focus();
        });
        new ResizeObserver(renderNavigation).observe(menu);
    }
    function mount(admin) {
        shell = admin;
        const appearance = document.querySelector('#pear-appearance details');
        appearance?.addEventListener('click', ({ target }) => {
            if (target.tagName !== 'BUTTON' || snapshot.settings?.allowPersonal === false) return;
            preferences.setItem('appearance', target.value);
            appearance.open = false;
            appearance.querySelector('summary').focus();
            repaint();
        });
        bindNavigation();
        paint();
    }
    function menuReady(items) {
        navigationData = items;
        menuWidth = -1;
        renderNavigation();
    }

    window.PearTheme = { mount, menuReady, repaint, refresh, receive, preferences, loginImage, managed };
    importLegacy();
    paint();
    document.addEventListener('DOMContentLoaded', () => paint(), { once: true });
    system.addEventListener('change', () => paint());
    window.addEventListener('storage', ({ key }) => {
        if (key === signal) {
            if (!owner()) refresh().catch(() => {});
        } else if (key?.startsWith(prefix())) paint();
    });
    const check = () => {
        if (!document.hidden && !owner() && Date.now() - lastLoaded > 2000) refresh().catch(() => {});
    };
    document.addEventListener('visibilitychange', check);
    window.addEventListener('focus', check);
    window.addEventListener('pageshow', event => { if (event.persisted) check(); });
})();
