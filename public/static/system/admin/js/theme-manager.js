// Only apply and rollback change the live appearance. The sample reads a local draft.
(() => {
    const el = id => document.getElementById(id);
    const modes = matchMedia('(prefers-color-scheme: dark)');
    const dialog = el('confirm');
    const layouts = { homepage: 'hero', listing: 'grid', detail: 'article', footer: 'simple', width: 1120 };
    const controls = ['navigation', 'mode', 'allowPersonal', 'radius', 'density', 'primary', ...Object.keys(layouts)];
    const labels = { admin: '后台', frontend: '前台', both: '全站' };
    const navigation = {
        admin: { 'side-dark': '深色侧栏', 'side-light': '浅色侧栏', top: '顶部导航' },
        frontend: { top: '顶部导航', center: '居中', minimal: '极简' },
    };
    const same = (a, b) => !!a && !!b && a.id === b.id && a.version === b.version;
    const can = action => registry.permissions.includes(action);
    const installed = item => registry.items.find(entry => same(item, entry));
    const name = item => (installed(item)?.name || item.name || item.id) + ' v' + item.version;
    const size = bytes => (bytes / 1024).toLocaleString('zh-CN', { maximumFractionDigits: 1 }) + ' KB';
    const builtin = item => item.id === 'pear';
    const target = item => item.target || 'admin';
    const state = (side = scope) => side === 'frontend' ? registry.frontend : registry;
    const other = () => scope === 'admin' ? 'frontend' : 'admin';
    const originalPage = item => builtin(item) && item.settings && !Object.keys(item.settings).length;
    const frontendOn = () => registry.frontend.enabled ?? !originalPage(registry.frontend.active);
    const active = (item, side = scope) => same(item, state(side)?.active) && (side !== 'frontend' || frontendOn());
    const currentName = side => side === 'frontend' && !frontendOn() ? '保持原样' : name(state(side).active);
    // A temporary fallback does not release the configured version for removal.
    const usageLabel = side => state(side).fault ? '已配置' : '使用中';
    const fallback = side => side === 'frontend' ? '保持原样（临时）' : '梨青（临时）';
    const saved = (item, side) => same(item, state(side).active)
        ? state(side).active.settings || {}
        : (side === 'frontend' ? item.frontendSettings : item.settings) || {};
    const stale = () => registry?.revision < window.PearThemeSnapshot?.revision;
    const dirty = () => controls.some(key => original[key] !== draft[key]);
    let registry, selection, draft = {}, original = {};
    let scope = 'admin';
    let edits = {};
    let catalog = [];
    let market = false;
    let pending = false;
    let loadId = 0;

    async function request(path, body) {
        const options = { credentials: 'same-origin', cache: 'no-store', headers: { Accept: 'application/json' } };
        if (body) {
            options.method = 'POST';
            options.headers['X-CSRF-TOKEN'] = document.querySelector('meta[name="csrf-token"]').content;
            if (body instanceof FormData) {
                options.body = body;
            } else {
                options.body = JSON.stringify(body);
                options.headers['Content-Type'] = 'application/json';
            }
        }
        const response = await fetch('/system/theme/' + path, options);
        const data = await response.json().catch(() => null);
        if (!response.ok || !data) {
            const reason = { 401: '请重新登录', 403: '权限不足', 409: '主题已更新，请重新载入后预览' };
            throw new Error(data?.msg || reason[response.status] || '无法读取主题，请稍后重试');
        }
        return data;
    }

    function notice(text = '', retry = false) {
        el('notice').hidden = !text;
        el('message').textContent = text;
        el('retry').hidden = !retry;
    }

    function confirmAction(title, details, accept, purge = false) {
        el('question').textContent = title;
        el('details').textContent = details;
        el('agree').textContent = accept;
        el('purgeOption').hidden = !purge;
        el('purge').checked = false;
        dialog.returnValue = '';
        dialog.showModal();
        return new Promise(resolve => {
            dialog.addEventListener('close', () => resolve(dialog.returnValue === 'ok'), { once: true });
        });
    }

    function picture(path, alt) {
        if (!path) return null;
        const url = new URL(path, location.href);
        const local = ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname) && url.protocol === 'http:';
        if (url.origin !== location.origin && !(market && (url.protocol === 'https:' || local))) return null;
        const image = new Image();
        image.alt = alt;
        image.referrerPolicy = 'no-referrer';
        image.loading = 'lazy';
        image.onerror = () => image.remove();
        image.src = url.href;
        return image;
    }

    function card(item) {
        const button = document.createElement('button');
        button.className = 'choice';
        button.dataset.id = item.id;
        button.dataset.version = item.version;
        button.dataset.target = target(item);
        const thumb = document.createElement('span');
        thumb.className = 'thumb';
        const image = picture(item.preview, '');
        if (image) thumb.append(image);
        const title = document.createElement('strong');
        title.textContent = item.name;
        const caption = document.createElement('small');
        const status = market ? (installed(item) ? '已安装' : '可安装')
            : active(item) ? usageLabel(scope)
            : same(item, state().previous) ? '上一版' : builtin(item) ? '内置' : '已安装';
        caption.textContent = ['v' + item.version, labels[target(item)], status].join(' · ');
        const text = document.createElement('span');
        text.append(title, caption);
        button.append(thumb, text);
        button.onclick = () => select(item);
        return button;
    }

    function showItems(items, preferred) {
        el('choices').replaceChildren(...items.map(card));
        el('selection').hidden = !items.length;
        if (items.length) select(items.find(item => same(item, preferred)) || items[0]);
        else notice('暂无可用主题');
    }

    function select(item) {
        selection = item;
        for (const button of el('choices').children) {
            const selected = same(button.dataset, item);
            button.setAttribute('aria-pressed', String(selected));
            if (selected) button.scrollIntoView({ block: 'nearest', inline: 'nearest', container: 'nearest' });
        }
        const current = active(item);
        const preview = !market && can('preview') && !!window.PearThemePreview;
        const description = item.description || '';
        const source = market ? size(item.size) : builtin(item) ? '内置'
            : item.source === 'marketplace' ? '主题市场' : '本地安装';
        el('title').textContent = name(item);
        const otherState = state(other());
        const usage = market ? '' : active(item, other()) ? labels[other()] + usageLabel(other())
            : same(item, otherState?.previous) ? labels[other()] + '上一版' : '';
        el('byline').textContent = [labels[target(item)] + '主题', item.author, item.id, source, usage].filter(Boolean).join(' · ');
        el('description').hidden = !description || builtin(item);
        el('description').textContent = description;
        const reserved = same(item, state().previous);
        el('remove').hidden = market || !can('remove') || builtin(item) || current || reserved || !!usage;
        el('remove').disabled = stale();
        el('forgetRollback').hidden = market || !reserved || !can('apply') || !can('remove');
        el('forgetRollback').disabled = stale();
        el('install').hidden = !market || !can('install') || !!installed(item);
        el('editor').hidden = !preview;
        el('discard').hidden = !preview;
        el('draft').hidden = !preview && (market || !can('apply') || (current && target(item) !== 'both'));
        el('screenshot').hidden = preview || !item.preview;
        if (!el('screenshot').hidden) {
            const image = picture(item.preview, item.name + ' 截图');
            el('screenshot').replaceChildren(...(image ? [image] : []));
        }
        if (market) return;
        original = saved(item, scope);
        draft = same(item, edits[scope]?.item) ? edits[scope].draft : { ...original };
        if (preview) {
            el('navigation').replaceChildren(...Object.entries(navigation[scope]).map(([value, label]) => new Option(label, value)));
            document.querySelectorAll('[data-frontend]').forEach(node => { node.hidden = scope !== 'frontend'; });
            el('radius').max = scope === 'frontend' ? '24' : '16';
            updateEditor();
        } else {
            updateActions();
            el('hint').textContent = '';
        }
    }

    function updateActions() {
        const current = active(selection);
        const unchanged = current && !dirty();
        const elsewhere = active(selection, other());
        el('discard').disabled = same(selection, state().active) && !dirty();
        el('apply').hidden = !can('apply');
        el('apply').disabled = unchanged || stale();
        el('apply').textContent = current ? '保存并应用' : labels[scope] + '启用';
        el('applyBoth').hidden = !can('apply') || target(selection) !== 'both';
        el('applyBoth').disabled = stale() || (unchanged && elsewhere && !same(selection, edits[other()]?.item));
        el('hint').textContent = unchanged ? (state().fault ? '已配置，暂未生效' : '当前主题') : '仅预览，未应用';
    }

    function updateEditor(page) {
        const frontend = scope === 'frontend';
        const theme = (frontend ? selection.theme?.frontend : selection.theme) || {};
        const layout = theme.layout || {};
        if (dirty()) edits[scope] = { item: selection, draft };
        else delete edits[scope];
        const mode = draft.mode || 'light';
        const view = mode === 'system' ? (modes.matches ? 'dark' : 'light') : mode;
        const classic = !frontend && builtin(selection) && !Object.keys(draft).length;
        const primary = theme[view]?.primary || (classic ? '#5FB878' : view === 'dark' ? '#80D7AC' : '#13724E');
        el('mode').value = mode;
        el('allowPersonal').checked = draft.allowPersonal !== false;
        el('navigation').value = draft.navigation || layout.navigation || (frontend ? 'top' : 'side-dark');
        el('density').value = draft.density || layout.density || 'normal';
        el('radius').value = draft.radius ?? layout.radius ?? (frontend ? 8 : 4);
        el('px').value = el('radius').value + ' px';
        if (frontend) {
            for (const [key, fallback] of Object.entries(layouts)) el(key).value = draft[key] ?? layout[key] ?? fallback;
            el('widthPx').value = el('width').value + ' px';
        }
        el('primary').value = draft.primary || primary;
        el('clearColor').disabled = !draft.primary;
        el('defaults').disabled = !Object.keys(draft).length;
        updateActions();
        let projectName;
        try { projectName = window.parent.document.querySelector('.layui-logo .title')?.textContent; } catch {}
        window.PearThemePreview.render(el('preview'), {
            theme: classic ? { light: { primary }, dark: { primary } } : selection.theme,
            settings: draft, mode: view, image: selection.loginImage, name: projectName || 'Pear Admin', target: scope, page,
        });
    }

    function showLibrary(list, preferred) {
        registry = list;
        market = false;
        if (preferred && target(preferred) !== 'both') scope = target(preferred);
        if (!list.frontend) scope = 'admin';
        el('frontend').hidden = !list.frontend;
        el('installed').setAttribute('aria-pressed', String(scope === 'admin'));
        el('frontend').setAttribute('aria-pressed', String(scope === 'frontend'));
        el('market').setAttribute('aria-pressed', 'false');
        el('marketFilter').hidden = true;
        el('library').hidden = false;
        el('library').dataset.scope = scope;
        el('upload').hidden = el('market').hidden = !can('install');
        const { previous, active: current, fault } = state();
        el('restoreFrontend').hidden = scope !== 'frontend' || !can('apply') || !frontendOn();
        el('restoreFrontend').disabled = stale();
        el('rollback').hidden = !can('apply') || !previous;
        el('rollback').disabled = stale();
        el('current').hidden = false;
        el('current').textContent = labels[scope] + ' · ' + (fault ? fallback(scope) : currentName(scope));
        el('fault').hidden = !fault;
        el('fault').textContent = fault && active(current) ? '已配置 ' + name(current) + '。' + fault : fault || '';
        const items = list.items.filter(item => target(item) === scope || target(item) === 'both');
        showItems(items, preferred || edits[scope]?.item || current);
    }

    function filterMarket() {
        const filter = el('marketFilter').value;
        notice();
        showItems(catalog.filter(item => filter === 'all' || target(item) === filter));
    }

    async function load(online) {
        if (pending) return;
        const id = ++loadId;
        if (online) {
            market = true;
            el('library').dataset.scope = 'market';
            el('restoreFrontend').hidden = true;
            el('current').hidden = el('rollback').hidden = el('fault').hidden = el('marketFilter').hidden = true;
            el('installed').setAttribute('aria-pressed', 'false');
            el('frontend').setAttribute('aria-pressed', 'false');
            el('market').setAttribute('aria-pressed', 'true');
        }
        el('selection').hidden = true;
        el('choices').replaceChildren();
        notice(online ? '正在访问主题市场…' : '正在载入主题…');
        try {
            const result = await request(online ? 'market' : 'list');
            if (id !== loadId) return;
            notice();
            if (online) {
                catalog = result.themes;
                el('marketFilter').hidden = false;
                filterMarket();
            } else {
                edits = {};
                showLibrary(result);
            }
        } catch (error) {
            if (id === loadId) notice(error.message, true);
        }
    }

    async function submit(action, data, preferred) {
        if (pending) return;
        pending = true;
        loadId++;
        const main = document.querySelector('main');
        main.inert = true;
        notice('正在处理…');
        try {
            const next = await request(action, data);
            if (action === 'install' && !preferred) {
                preferred = next.items.find(item => !installed(item));
            }
            if (action === 'apply' && data.target === 'both') edits = {};
            if (action === 'apply' || action === 'rollback') delete edits[scope];
            if (action === 'remove') {
                for (const side of Object.keys(edits)) if (same(edits[side].item, data)) delete edits[side];
            }
            showLibrary(next, preferred);
            await window.PearTheme.refresh(true);
            const area = labels[data.target || scope];
            const msg = {
                install: '已安装，请预览后启用',
                apply: data.target === 'frontend' && !frontendOn() ? '已恢复前台原页' : area + '已应用',
                remove: '已卸载',
                rollback: area + '已回退', 'forget-rollback': area + '已放弃回退',
            };
            if (action === 'apply' && data.target === 'both' && (next.fault || next.frontend.fault)) {
                notice(['admin', 'frontend'].map(side => labels[side] + (state(side).fault ? fallback(side) : '已应用')).join('，'));
            } else {
                notice(state().fault && (action === 'apply' || action === 'rollback') ? '配置已保存，临时回退仍有效' : msg[action]);
            }
        } catch (error) {
            notice(error.message, true);
        } finally {
            main.inert = false;
            pending = false;
            el('notice').scrollIntoView({ block: 'nearest' });
        }
    }

    el('retry').onclick = () => load(market && !stale());
    el('market').onclick = () => load(true);
    el('marketFilter').onchange = filterMarket;
    function switchScope(next) {
        const paired = !market && target(selection) === 'both' && (dirty() || (!builtin(selection) && !active(selection)));
        scope = next;
        if (stale()) return load(false);
        loadId++;
        notice();
        showLibrary(registry, paired ? selection : null);
    }
    el('installed').onclick = () => switchScope('admin');
    el('frontend').onclick = () => switchScope('frontend');
    el('upload').onclick = () => el('file').click();
    el('file').onchange = async () => {
        const file = el('file').files[0];
        el('file').value = '';
        if (!file) return;
        if (!/\.zip$/i.test(file.name) || file.size > 8 * 1024 * 1024) {
            notice('请选择不超过 8 MB 的 ZIP 文件');
            return;
        }
        if (!await confirmAction('安装本地主题', file.name + ' · ' + size(file.size) + '\n安装后仍使用当前主题。', '安装')) return;
        const body = new FormData();
        body.append('file', file);
        submit('install', body);
    };
    el('install').onclick = async () => {
        const { id, version, author, sha256, size: bytes } = selection;
        if (await confirmAction('从主题市场安装', [name(selection), author, size(bytes), 'SHA-256 ' + sha256].join('\n'), '安装')) {
            submit('install', { id, version, sha256 }, selection);
        }
    };

    for (const key of controls) {
        el(key).oninput = ({ target }) => {
            draft[key] = target.type === 'range' ? Number(target.value) : key === 'allowPersonal' ? target.checked : target.value;
            updateEditor({ homepage: 'home', listing: 'list', detail: 'detail' }[key]);
        };
    }
    el('defaults').onclick = () => { draft = {}; updateEditor(); };
    el('clearColor').onclick = () => { delete draft.primary; updateEditor(); };
    el('discard').onclick = () => {
        delete edits[scope];
        select(installed(state().active) || registry.items[0]);
    };
    function applicationSettings(side) {
        const settings = same(selection, edits[side]?.item) ? edits[side].draft : saved(selection, side);
        // An empty built-in frontend selection restores the original routes.
        if (side === 'frontend' && builtin(selection) && !Object.keys(settings).length && (can('preview') || !active(selection, side))) {
            return { mode: 'light' };
        }
        return can('preview') ? settings : undefined;
    }
    async function apply(side) {
        const { id, version } = selection;
        const sides = side === 'both' ? ['admin', 'frontend'] : [side];
        const details = sides.map(key => {
            const change = active(selection, key)
                ? (same(selection, edits[key]?.item) ? '更新设置' : '保持不变')
                : currentName(key) + ' → ' + name(selection);
            return labels[key] + ' · ' + change;
        }).join('\n');
        const settings = side === 'both' ? { admin: applicationSettings('admin'), frontend: applicationSettings('frontend') }
            : applicationSettings(side);
        if (await confirmAction(labels[side] + '应用主题', details, '确认应用')) {
            submit('apply', { id, version, settings, ...revision(side) }, selection);
        }
    }
    // Preserve the original wire format for admin-only clients.
    function revision(side = scope) {
        return side === 'admin' ? { revision: registry.revision } : { revision: registry.revision, target: side };
    }
    el('apply').onclick = () => apply(scope);
    el('applyBoth').onclick = () => apply('both');
    el('restoreFrontend').onclick = async () => {
        const { id, version } = registry.items.find(builtin);
        if (await confirmAction('恢复前台原页', '关闭前台主题，恢复原有页面和首页入口。后台保持不变。', '恢复原页')) {
            submit('apply', { id, version, settings: {}, ...revision('frontend') });
        }
    };
    el('rollback').onclick = async () => {
        const previous = state().previous;
        const destination = scope === 'frontend' && originalPage(previous) ? '恢复原页' : name(previous);
        const details = currentName(scope) + ' → ' + destination + '\n恢复上一版主题和设置。';
        if (await confirmAction('回退' + labels[scope] + '主题', details, '确认回退')) submit('rollback', revision());
    };
    el('forgetRollback').onclick = async () => {
        const details = '将永久清除 ' + name(state().previous) + ' 的回退记录。\n当前主题保持不变，此版本及设置仍会保留。';
        if (await confirmAction('放弃' + labels[scope] + '回退', details, '确认放弃回退')) {
            submit('forget-rollback', revision(), selection);
        }
    };
    el('remove').onclick = async () => {
        const { id, version } = selection;
        const last = registry.items.filter(item => item.id === id).length === 1;
        if (!await confirmAction('卸载 ' + name(selection), '默认保留主题设置。', '卸载', last)) return;
        const purge = el('purge').checked;
        if (purge && !await confirmAction('清除主题设置', '卸载后无法恢复 ' + name(selection) + ' 的设置。', '清除并卸载')) return;
        submit('remove', { id, version, purge, revision: registry.revision });
    };
    modes.addEventListener('change', () => { if (!market && !el('editor').hidden) updateEditor(); });
    document.addEventListener('pear:theme', () => {
        if (!pending && stale()) {
            notice('主题已更新，请重新载入后预览', true);
            for (const key of ['apply', 'applyBoth', 'restoreFrontend', 'rollback', 'forgetRollback', 'remove']) el(key).disabled = true;
        }
    });
    load(false);
})();
