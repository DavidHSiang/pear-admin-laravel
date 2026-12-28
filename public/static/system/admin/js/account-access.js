(() => {
    const el = id => document.getElementById(id);
    const dialog = el('details');
    const actions = { claim: '认领后台账号', grant: '开通后台', roles: '调整角色', revoke: '撤销后台访问', disable: '停用整个账号', enable: '恢复账号' };
    const date = seconds => new Date(seconds * 1000).toLocaleString('zh-CN', { hour12: false });
    let page = 1, query = '', state = '', sequence = 0, selected, catalog, submitting = false;
    const roleNames = ids => ids.map(id => {
        const role = catalog.roles[id];
        return role ? role.name + (role.enabled ? '' : '（已停用）') : '角色 #' + id;
    }).join('、') || '无';
    const label = account => account.enabled !== 1 ? '已停用' : account.granted_at == null ? '仅前台' : '前台及后台';

    function node(tag, text) {
        const element = document.createElement(tag);
        element.textContent = text;
        return element;
    }

    async function request(path, body) {
        const options = { cache: 'no-store', headers: { Accept: 'application/json' } };
        if (body) {
            options.method = 'PUT';
            options.headers['X-CSRF-TOKEN'] = document.querySelector('meta[name="csrf-token"]').content;
            options.headers['Content-Type'] = 'application/json';
            options.body = JSON.stringify(body);
        }
        const response = await fetch('/system/user/access/' + path, options);
        const data = await response.json().catch(() => null);
        if (!response.ok || !data || data.success === false) {
            const messages = {
                401: '请重新登录', 403: '没有权限执行此操作', 404: '用户不存在，请刷新列表',
                419: '登录已过期，请刷新页面', 422: '请核对角色、原因和本人密码', 429: '请求过于频繁，请稍后再试'
            };
            throw new Error(data?.msg || messages[response.status] || '请求未完成，请刷新后重试');
        }
        return data;
    }

    function row(item) {
        const a = item.account;
        const tr = document.createElement('tr');
        const identity = node('td', a.name);
        identity.append(node('small', '#' + a.id + (item.self ? ' · 本人' : '')));
        const access = node('td', label(a));
        if (a.granted_at != null) access.className = 'active';
        if (a.enabled !== 1) access.className = 'disabled';
        if (a.granted && a.granted_at == null) access.append(node('small', '后台授权未生效'));
        const manage = document.createElement('td');
        const button = node('button', item.editable ? '管理权限' : '查看详情');
        button.onclick = () => open(item);
        manage.append(button);
        tr.append(identity, node('td', a.email || '—'), node('td', a.is_root ? '超级管理员' : roleNames(item.roles)), access, manage);
        return tr;
    }

    async function load(target, message = '') {
        const current = ++sequence;
        el('notice').textContent = '正在查询…';
        el('users').replaceChildren();
        el('prev').disabled = el('next').disabled = true;
        el('count').textContent = el('page').textContent = '';
        try {
            const result = await request('data?' + new URLSearchParams({ q: query, state, page: target }));
            if (current !== sequence) return;
            if (!result.count && target > 1) return load(1, message);
            page = result.page;
            catalog = result.catalog;
            const pages = Math.max(1, Math.ceil(result.count / result.limit));
            el('users').replaceChildren(...result.items.map(row));
            el('count').textContent = '共 ' + result.count + ' 人';
            el('page').textContent = page + ' / ' + pages;
            el('prev').disabled = page === 1;
            el('next').disabled = page === pages;
            el('notice').textContent = message || (result.count ? '' : '没有匹配的用户，请更换查询条件。');
        } catch (error) {
            if (current === sequence) el('notice').textContent = error.message;
        }
    }

    async function history(item) {
        el('events').replaceChildren(node('li', '正在读取…'));
        try {
            const { events } = await request('events/' + item.account.id);
            if (item !== selected) return;
            el('events').replaceChildren(...events.map(event => {
                const entry = node('li', (actions[event.action] || event.action) + ' · ' + (event.actor || '管理员') + ' #' + event.actor_id);
                entry.append(node('small', date(event.created_at) + ' · 记录 #' + event.id));
                const { reason, before, after } = event.detail || {};
                if (before?.roles && after?.roles) {
                    entry.append(node('div', roleNames(before.roles) + ' → ' + roleNames(after.roles)));
                }
                if (reason) entry.append(node('div', reason));
                return entry;
            }));
            if (!events.length) el('events').append(node('li', '尚无变更记录'));
        } catch (error) {
            if (item === selected) el('events').replaceChildren(node('li', error.message));
        }
    }

    function open(item) {
        selected = item;
        const a = item.account;
        el('change').reset();
        el('error').textContent = '';
        el('title').textContent = a.name + ' · #' + a.id;
        el('current').textContent = [label(a), a.is_root ? '超级管理员' : '角色 ' + roleNames(item.roles),
            a.granted_at == null ? '按原会籍计算' : '管理员永久会员' + (a.granted_at ? ' · ' + date(a.granted_at) + ' 起' : '')
        ].join(' · ');
        el('locked').textContent = item.editable ? '' : a.is_root ? '初始超级管理员受保护。'
            : item.self ? '不能更改自己的权限。' : '当前角色超出你的委派范围。';
        el('operation').hidden = el('confirmation').hidden = el('confirmation').disabled = el('apply').hidden = !item.editable;
        el('cancel').textContent = item.editable ? '取消' : '返回';
        const options = el('action').options;
        options[0].textContent = a.granted ? actions.roles : actions.grant;
        options[0].hidden = options[2].hidden = !a.enabled;
        options[1].hidden = !a.granted;
        options[3].hidden = !!a.enabled;
        el('action').value = a.enabled ? 'grant' : 'enable';
        const roles = Object.values(catalog.roles).filter(role => role.assignable);
        el('roles').replaceChildren(...roles.map(role => {
            const choice = document.createElement('input');
            choice.type = 'checkbox';
            choice.value = role.id;
            choice.checked = !!a.granted && item.roles.includes(role.id);
            const label = document.createElement('label');
            label.append(choice, role.name + ' (#' + role.id + ')');
            return label;
        }));
        if (!roles.length) el('roles').textContent = '没有可委派的角色，请先配置有效角色。';
        el('log').open = false;
        history(item);
        preview();
        dialog.showModal();
        dialog.querySelector('.body').scrollTop = 0;
    }

    function chosen() {
        return [...el('roles').querySelectorAll('input:checked')].map(input => Number(input.value));
    }

    function preview() {
        const a = selected.account;
        const action = selected.editable ? el('action').value : 'view';
        const grant = action === 'grant';
        const ids = grant ? chosen() : selected.roles;
        const roles = ids.map(id => catalog.roles[id]).filter(role => role?.enabled);
        const active = grant ? roles.length > 0 : action === 'enable' ? a.granted && roles.length > 0
            : action === 'view' && a.granted_at != null;
        el('options').hidden = !grant;
        el('apply').disabled = submitting || (grant && (!roles.length || roles.length > 50 ||
            (a.granted && ids.join() === selected.roles.join())));
        if (selected.editable) el('apply').textContent = submitting ? '保存中…' : '验证并' + (grant && a.granted ? actions.roles : actions[action]);
        el('preview').textContent = selected.editable ? '变更后' : '当前权限';
        el('impact').className = ['disable', 'revoke'].includes(action) ? 'warning' : '';
        el('impact').textContent = grant && !roles.length ? '请选择至少一个角色。'
            : action === 'disable' || (action === 'view' && !a.enabled) ? '前后台均不可使用，保留角色和历史会籍。'
            : action === 'revoke' ? '清除后台角色，管理员永久会员资格随之撤销。仍可使用前台，已有会籍继续按原期限生效。'
            : active ? '可进入后台，在授权有效期间享有永久会员资格。原会籍按原期限计时。'
            : '仅可使用前台，按原会籍计算权益。';
        const powerIds = new Set(roles.flatMap(role => role.powers));
        const powers = active ? Object.values(catalog.powers).filter(p => a.is_root || powerIds.has(p.id)) : [];
        const menuIds = new Set([0]);
        const menus = [];
        // An assigned menu with an inaccessible parent does not appear in Pear's navigation.
        for (let i = 0; i < powers.length; i++) {
            const next = powers.filter(p => p.kind !== '2' && menuIds.has(p.parent_id) && !menuIds.has(p.id));
            if (!next.length) break;
            for (const p of next) {
                menuIds.add(p.id);
                if (p.kind === '1') menus.push(p.name);
            }
        }
        el('menus').textContent = menus.join('、') || '无';
        const codes = powers.filter(p => p.code).map(p => node('div', p.name + ' · ' + p.code));
        el('powers').replaceChildren(...codes);
        if (!codes.length) el('powers').textContent = '无';
        if (!a.is_root && powers.some(p => /^(system:(user|role|power)):(add|edit|remove|power)$/.test(p.code))) {
            el('powers').append(node('small', '旧版用户、角色和权限管理页的写入操作仅限超级管理员。'));
        }
    }

    el('change').onsubmit = async event => {
        event.preventDefault();
        if (submitting || !selected.editable || el('apply').disabled) return;
        const { id, version, access_version } = selected.account;
        const action = el('action').value;
        const payload = {
            action, version, access_version, roles: action === 'grant' ? chosen() : [],
            reason: el('reason').value.trim(), password: el('password').value
        };
        submitting = true;
        el('error').textContent = el('password').value = '';
        for (const id of ['action', 'options', 'confirmation', 'close', 'cancel']) el(id).disabled = true;
        preview();
        try {
            const result = await request(id, payload);
            dialog.close();
            await load(page, '用户 #' + id + ' 已完成操作「' + actions[result.action] + '」。');
        } catch (error) {
            el('error').textContent = error.message;
        } finally {
            submitting = false;
            for (const id of ['action', 'options', 'confirmation', 'close', 'cancel']) el(id).disabled = false;
            if (dialog.open) preview();
        }
    };
    dialog.oncancel = event => { if (submitting) event.preventDefault(); };
    dialog.onclose = () => { el('password').value = ''; };
    el('action').onchange = el('roles').onchange = preview;
    el('cancel').onclick = el('close').onclick = () => dialog.close();
    el('prev').onclick = () => load(page - 1);
    el('next').onclick = () => load(page + 1);
    el('filters').onsubmit = event => {
        event.preventDefault();
        query = el('query').value.trim();
        state = el('state').value;
        load(1);
    };
    el('filters').onreset = () => {
        query = state = '';
        load(1);
    };
    load(1);
})();
