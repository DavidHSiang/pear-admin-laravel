// Only apply and rollback change the live appearance. The sample reads a local draft.
(() => {
    const el = id => document.getElementById(id);
    const modes = matchMedia('(prefers-color-scheme: dark)');
    const dialog = el('confirm');
    const controls = ['navigation', 'mode', 'allowPersonal', 'radius', 'density', 'primary'];
    const same = (a, b) => !!a && !!b && a.id === b.id && a.version === b.version;
    const can = action => registry.permissions.includes(action);
    const installed = item => registry.items.find(entry => same(item, entry));
    const name = item => (installed(item)?.name || item.name || item.id) + ' v' + item.version;
    const size = bytes => (bytes / 1024).toLocaleString('zh-CN', { maximumFractionDigits: 1 }) + ' KB';
    const builtin = item => item.id === 'pear';
    const stale = () => registry?.revision < window.PearThemeSnapshot?.revision;
    const dirty = () => controls.some(key => original[key] !== draft[key]);
    let registry, selection, draft = {}, original = {};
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
        const thumb = document.createElement('span');
        thumb.className = 'thumb';
        const image = picture(item.preview, '');
        if (image) thumb.append(image);
        const title = document.createElement('strong');
        title.textContent = item.name;
        const caption = document.createElement('small');
        const current = same(item, registry.active);
        const status = current ? '使用中' : market ? (installed(item) ? '已安装' : '可安装')
            : same(item, registry.previous) ? '上一版' : builtin(item) ? '内置' : '已安装';
        caption.textContent = 'v' + item.version + ' · ' + status;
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
            button.setAttribute('aria-pressed', String(same(button.dataset, item)));
        }
        const current = same(item, registry.active);
        const preview = !market && can('preview') && !!window.PearThemePreview;
        const description = item.description || '';
        const source = market ? size(item.size) : builtin(item) ? '内置'
            : item.source === 'marketplace' ? '主题市场' : '本地安装';
        el('title').textContent = name(item);
        el('byline').textContent = [item.author, item.id, source].filter(Boolean).join(' · ');
        el('description').hidden = !description || builtin(item);
        el('description').textContent = description;
        const removable = !market && can('remove') && !builtin(item) && !current;
        const reserved = same(item, registry.previous);
        el('remove').hidden = !removable || reserved;
        el('forgetRollback').hidden = !removable || !reserved || !can('apply');
        el('forgetRollback').disabled = stale();
        el('install').hidden = !market || !can('install') || !!installed(item);
        el('editor').hidden = !preview;
        el('draft').hidden = !preview && (market || !can('apply') || current);
        el('screenshot').hidden = preview || !item.preview;
        if (!el('screenshot').hidden) {
            const image = picture(item.preview, item.name + ' 截图');
            el('screenshot').replaceChildren(...(image ? [image] : []));
        }
        original = (current ? registry.active.settings : item.settings) || {};
        draft = { ...original };
        if (preview) updateEditor();
        else {
            el('apply').hidden = !can('apply');
            el('apply').disabled = stale();
            el('hint').textContent = '';
            el('discard').disabled = false;
        }
    }

    function updateEditor() {
        const theme = selection.theme || {};
        const layout = theme.layout || {};
        const current = same(selection, registry.active);
        const mode = draft.mode || 'light';
        const view = mode === 'system' ? (modes.matches ? 'dark' : 'light') : mode;
        const classic = builtin(selection) && !Object.keys(draft).length;
        const primary = theme[view]?.primary || (classic ? '#5FB878' : view === 'dark' ? '#80D7AC' : '#13724E');
        el('mode').value = mode;
        el('allowPersonal').checked = draft.allowPersonal !== false;
        el('navigation').value = draft.navigation || layout.navigation || 'side-dark';
        el('density').value = draft.density || layout.density || 'normal';
        el('radius').value = draft.radius ?? layout.radius ?? 4;
        el('px').value = el('radius').value + ' px';
        el('primary').value = draft.primary || primary;
        el('clearColor').disabled = !draft.primary;
        el('defaults').disabled = !Object.keys(draft).length;
        el('discard').disabled = !dirty() && current;
        el('apply').hidden = !can('apply');
        el('apply').disabled = (current && !dirty()) || stale();
        el('apply').textContent = current ? '保存并应用' : '全站启用';
        el('hint').textContent = current && !dirty() ? '当前主题' : '仅预览，未应用';
        let projectName;
        try { projectName = window.parent.document.querySelector('.layui-logo .title')?.textContent; } catch {}
        window.PearThemePreview.render(el('preview'), {
            theme: classic ? { light: { primary }, dark: { primary } } : theme,
            settings: draft, mode: view, image: selection.loginImage, name: projectName || 'Pear Admin',
        });
    }

    function showLibrary(list, preferred = list.active) {
        registry = list;
        market = false;
        el('installed').setAttribute('aria-pressed', 'true');
        el('market').setAttribute('aria-pressed', 'false');
        el('library').hidden = false;
        el('upload').hidden = el('market').hidden = !can('install');
        el('rollback').hidden = !can('apply') || !list.previous;
        el('current').textContent = '当前 · ' + (list.fault ? '梨青（临时）' : name(list.active));
        el('fault').hidden = !list.fault;
        el('fault').textContent = list.fault || '';
        showItems(list.items, preferred);
    }

    async function load(online) {
        if (pending) return;
        const id = ++loadId;
        if (online) {
            market = true;
            el('installed').setAttribute('aria-pressed', 'false');
            el('market').setAttribute('aria-pressed', 'true');
        }
        el('selection').hidden = true;
        el('choices').replaceChildren();
        notice(online ? '正在访问主题市场…' : '正在载入主题…');
        try {
            const result = await request(online ? 'market' : 'list');
            if (id !== loadId) return;
            notice();
            if (online) showItems(result.themes);
            else showLibrary(result);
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
            showLibrary(next, preferred || next.active);
            await window.PearTheme.refresh(true);
            const msg = {
                install: '已安装，请预览后启用', apply: '已全站应用', remove: '已卸载',
                rollback: '已回退', 'forget-rollback': '已放弃回退，现在可以卸载此版本',
            };
            notice(next.fault || msg[action]);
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
    el('installed').onclick = () => {
        if (stale()) return load(false);
        loadId++;
        notice();
        showLibrary(registry);
    };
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
            draft[key] = key === 'radius' ? Number(target.value) : key === 'allowPersonal' ? target.checked : target.value;
            updateEditor();
        };
    }
    el('defaults').onclick = () => { draft = {}; updateEditor(); };
    el('clearColor').onclick = () => { delete draft.primary; updateEditor(); };
    el('discard').onclick = () => select(installed(registry.active) || registry.items[0]);
    el('apply').onclick = async () => {
        const { id, version } = selection;
        const details = name(registry.active) + ' → ' + name(selection) + '\n所有用户的后台和登录页将同步切换。';
        if (await confirmAction('全站应用主题', details, '确认应用')) {
            submit('apply', { id, version, settings: can('preview') ? draft : null, revision: registry.revision }, selection);
        }
    };
    el('rollback').onclick = async () => {
        const details = name(registry.active) + ' → ' + name(registry.previous) + '\n全站恢复到上一版主题和设置。';
        if (await confirmAction('回退主题', details, '确认回退')) submit('rollback', { revision: registry.revision });
    };
    el('forgetRollback').onclick = async () => {
        const details = '将永久清除 ' + name(registry.previous) + ' 的回退记录。\n当前主题保持不变，此版本及设置仍会保留。';
        if (await confirmAction('放弃回退', details, '确认放弃回退')) {
            submit('forget-rollback', { revision: registry.revision }, selection);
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
    modes.addEventListener('change', () => { if (!el('editor').hidden) updateEditor(); });
    document.addEventListener('pear:theme', () => {
        if (!pending && stale()) {
            notice('主题已更新，请重新载入后预览', true);
            el('apply').disabled = true;
            el('forgetRollback').disabled = true;
        }
    });
    load(false);
})();
