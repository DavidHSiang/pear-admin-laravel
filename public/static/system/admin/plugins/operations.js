window.createPluginPanel = function createPluginPanel(render, reload) {
    'use strict';
    const $ = selector => document.querySelector(selector);
    const search = $('#search'), filter = $('#filter'), container = $('#plugins');
    const notice = $('#notice'), dialog = $('#confirmation'), password = $('#password');
    const labels = {install: '安装', enable: '启用', disable: '停用', uninstall: '卸载', update: '更新'};
    const categories = {business: '业务', extension: '扩展', example: '示例', theme: '主题'};
    const icons = {business: 'app', extension: 'component', example: 'code-circle', theme: 'theme'};
    let selection, timer, submitting = false, running = false;

    function element(tag, className, text) {
        const node = document.createElement(tag);
        node.className = className;
        if (text) node.textContent = text;
        return node;
    }

    async function request(url, body, timeout = 30000) {
        const headers = {Accept: 'application/json', 'X-Requested-With': 'XMLHttpRequest'};
        const multipart = body instanceof FormData;
        const options = {headers, cache: 'no-store', redirect: 'manual', signal: AbortSignal.timeout(timeout)};
        if (body) {
            if (!multipart) headers['Content-Type'] = 'application/json';
            headers['X-CSRF-TOKEN'] = $('meta[name="csrf-token"]').content;
            options.method = 'POST';
            options.body = multipart ? body : JSON.stringify(body);
        }
        const response = await fetch(url, options);
        if (response.type === 'opaqueredirect' || [401, 419].includes(response.status)) {
            throw Object.assign(Error('登录已过期，请刷新后台'), {status: 401});
        }
        const result = await response.json().catch(() => null);
        if (!response.ok || !result?.success) {
            const message = result?.msg || result?.message || ({
                403: '无操作权限', 409: '插件状态已变更，请刷新后重试', 413: '插件包过大，请检查上传限制',
                422: '请检查插件包及提交内容', 429: '操作频繁，请稍后重试'
            })[response.status];
            throw Object.assign(Error(message || '暂时无法连接服务器'), {status: response.status});
        }
        return result.data;
    }

    function category(item) {
        return categories[item.category] || item.category;
    }

    function cardFor(item, items, options) {
        const card = element('article', 'plugin');
        card.dataset.plugin = item.id;
        const header = element('header', 'identity');
        const icon = element('i', 'icon layui-icon layui-icon-' + (icons[item.category] || 'layer'));
        icon.setAttribute('aria-hidden', 'true');
        const name = element('div', 'plugin-name');
        name.append(element('h2', '', item.name), element('span', '', item.id + ' · v' + item.version));
        if (item.update) name.append(element('strong', 'new-version', ' → v' + item.update.version));
        header.append(icon, name);
        header.append(element('span', 'record-state ' + (options.state || ''), options.badge));
        card.append(header, element('p', 'description', item.description));
        if (item.update?.blocked) card.append(element('p', 'update-blocked', item.update.blocked));

        const foot = element('footer', 'plugin-actions');
        const info = element('details', '');
        const summary = element('summary', '', '详情');
        info.append(summary);
        const details = element('div', 'plugin-details');
        const dependencies = item.required.map(id => items.find(p => p.id === id)?.name || id);
        details.append(element('p', '', '分类　' + category(item)));
        for (const line of options.details) details.append(element('p', '', line));
        details.append(element('p', '', '依赖　' + (dependencies.join('、') || '无')));
        info.append(details);
        foot.append(info);
        if (dialog) {
            const reasons = new Set();
            for (const action of options.actions) {
                const reason = item.blocked?.[action];
                const secondary = action === 'disable' || action === 'uninstall';
                const button = element('button', 'layui-btn layui-btn-sm' + (secondary ? ' layui-btn-primary' : ''), labels[action]);
                button.type = 'button';
                button.dataset.action = action;
                button.disabled = Boolean(reason || busy() || options.disabled);
                if (options.progress) button.textContent = options.progress;
                if (reason) {
                    button.title = reason;
                    reasons.add(reason);
                }
                button.addEventListener('click', () => options.run(action));
                foot.append(button);
            }
            if (reasons.has(item.blocked?.enable)) {
                card.append(element('p', 'blocker', item.blocked.enable));
                reasons.delete(item.blocked.enable);
            }
            if (reasons.size) summary.textContent = options.reason || '操作条件';
            for (const reason of reasons) details.append(element('p', 'blocker', reason));
        }
        card.append(foot);
        return card;
    }

    function list(items, group, card, loadingText, failed = false) {
        container.setAttribute('aria-busy', Boolean(loadingText));
        const q = search.value.trim().toLowerCase();
        const results = items.filter(item => (!filter.value || filter.value === group(item)) &&
            [item.name, item.id, item.description].join(' ').toLowerCase().includes(q));
        container.replaceChildren(...results.map(card));
        $('#empty').hidden = Boolean(results.length || failed);
        $('#empty').textContent = loadingText || '没有符合条件的插件';
    }

    function filters(choices) {
        search.value = '';
        filter.replaceChildren(...Object.entries(choices).map(([key, name]) => new Option(name, key)));
    }

    function feedback(status, message, reload = false) {
        notice.hidden = false;
        notice.dataset.status = status;
        $('#message').textContent = message;
        $('#notice i').className = 'layui-icon layui-icon-' + ({running: 'loading', failed: 'about', success: 'ok-circle'})[status];
        $('#reload-panel').hidden = !reload;
        $('#dismiss').hidden = status === 'running';
    }

    function busy() {
        return running || submitting;
    }

    function track(job, showResult = false) {
        clearTimeout(timer);
        running = job?.status === 'running';
        if (running || (job && showResult)) {
            feedback(job.status, job.message, job.status === 'success');
        } else {
            notice.hidden = true;
        }
        if (running) timer = setTimeout(poll, 2000);
    }

    async function poll() {
        try {
            const current = await request('/system/plugins/status');
            track(current, true);
            if (!running) await reload(current);
        } catch (error) {
            if ([401, 403].includes(error.status)) {
                feedback('failed', error.message, true);
                return;
            }
            feedback('running', '正在重新连接服务…', true);
            timer = setTimeout(poll, 4000);
        }
    }

    function discard(upload) {
        request('/system/plugins/upload/discard', {upload}).catch(() => {});
    }

    function confirm(item, action, revision, preview, source) {
        if (busy() || !dialog) return;
        selection = {action, plugin: item.id, revision};
        $('#upload-preview').hidden = !preview;
        if (preview) {
            selection.revision = preview.revision;
            selection.upload = preview.upload;
            $('#preview-source').textContent = source;
            $('#upload-description').textContent = item.description;
            $('#upload-id').textContent = item.id;
            $('#upload-size').textContent = preview.size.toLocaleString('zh-CN') + ' 字节';
            $('#upload-required').textContent = item.required?.join('、') || '无';
            $('#upload-optional').textContent = item.optional?.join('、') || '无';
            $('#sha256').textContent = preview.sha256;
        }
        showConfirmation(action, item.name + ' · v' + item.version, !preview);
    }

    function confirmUpdates(items, revision) {
        if (busy() || !dialog || !items.length) return;
        const plugins = items.map(({id, update}) => ({id, version: update.version, sha256: update.sha256}));
        selection = {revision, plugins};
        $('#upload-preview').hidden = true;
        const changes = items.map(item => item.name + ' · v' + item.version + ' → v' + item.update.version);
        showConfirmation('update', changes.join('\n'), true);
    }

    function showConfirmation(action, subject, autofocus) {
        $('#operation-title').textContent = labels[action] + '插件';
        $('#selection').textContent = subject;
        const impact = {
            install: '安装时会执行本机代码及插件自带的数据库迁移，之后需单独启用。请仅安装可信插件。',
            update: '将备份源码并重启服务一次。已执行的数据库迁移无法自动撤回。',
            uninstall: '将备份并移除插件源码，保留数据库记录。',
            disable: '插件提供的功能将暂停使用。',
            enable: '插件将开始运行。'
        };
        $('#impact').textContent = impact[action] + (action === 'update' ? '' : '应用变更时服务会短暂重启。');
        $('#confirm').textContent = '确认' + labels[action];
        $('#confirm').classList.toggle('layui-btn-danger', action === 'uninstall');
        $('#error').hidden = true;
        password.autofocus = autofocus;
        dialog.showModal();
    }

    async function submit(event) {
        event.preventDefault();
        if (submitting || !selection) return;
        submitting = true;
        const confirm = $('#confirm'), label = confirm.textContent;
        confirm.disabled = true;
        confirm.textContent = selection.plugins ? '正在下载并校验…' : '正在提交…';
        $('#error').hidden = true;
        try {
            const endpoint = selection.plugins ? '/system/app-store/updates' : '/system/plugins/change';
            const job = await request(endpoint, {...selection, password: password.value}, selection.plugins ? 500000 : 45000);
            selection = null;
            dialog.close();
            track(job, true);
            if (!running) await reload(job);
        } catch (error) {
            if (error.status === 409 || !error.status || error.status >= 500) {
                if (error.status !== 409) selection = null;
                dialog.close();
                submitting = false;
                await reload();
                if (notice.hidden) feedback('failed', error.status === 409 ? error.message : '未收到操作结果，请核对插件状态。');
            } else if (error.status === 401) {
                dialog.close();
                feedback('failed', error.message, true);
            } else {
                $('#error').textContent = error.message;
                $('#error').hidden = false;
                password.focus();
            }
        } finally {
            password.value = '';
            submitting = false;
            confirm.disabled = false;
            confirm.textContent = label;
            if (!dialog.open) render();
        }
    }

    if (dialog) {
        $('#operation').addEventListener('submit', submit);
        dialog.addEventListener('cancel', event => { if (submitting) event.preventDefault(); });
        dialog.addEventListener('close', () => {
            password.value = '';
            if (selection?.upload) discard(selection.upload);
            selection = null;
        });
        for (const button of dialog.querySelectorAll('.record-close, #cancel')) {
            button.addEventListener('click', () => { if (!submitting) dialog.close(); });
        }
    }
    search.addEventListener('input', render);
    filter.addEventListener('change', render);
    $('#refresh').addEventListener('click', () => reload());
    $('#reload-panel').addEventListener('click', () => window.top.location.reload());
    $('#dismiss').addEventListener('click', () => { notice.hidden = true; });
    return {request, cardFor, category, list, filters, busy, track, discard, confirm, confirmUpdates, feedback};
};
