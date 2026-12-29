(() => {
    'use strict';
    const $ = selector => document.querySelector(selector);
    const available = $('#available');
    const updateBar = $('#update-bar'), updateStatus = $('#update-status'), updateAll = $('#update-all');
    const uploadDialog = $('#upload-dialog'), uploadButton = $('#upload-install'), dropZone = $('#drop-zone');
    const sources = {builtin: 'Pear 内置', local: '本地插件包', backup: '卸载备份'};
    const panel = window.createPluginPanel(render, loadList);
    let items = [], revision, local = false, loading = false, uploading = false;

    function displayState(item) {
        if (item.active !== item.enabled) return 'pending';
        return item.active ? 'active' : 'inactive';
    }

    function pluginCard(item) {
        const state = displayState(item);
        const pending = state === 'pending';
        const status = pending ? (item.active ? '仍在运行' : '未生效') : (item.active ? '已启用' : '已停用');
        const essential = item.blocked.disable && item.blocked.disable === item.blocked.uninstall;
        const users = items.filter(p => p.installed && p.required.includes(item.id));
        const actions = local ? ['install'] : [item.enabled ? 'disable' : 'enable', 'uninstall'];
        if (item.update && !item.update.blocked) actions.unshift('update');
        return panel.cardFor(item, items, {
            badge: local ? sources[item.source] : status,
            state: local ? '' : pending ? 'warning' : state,
            details: local ? [] : [
                '配置　' + (item.enabled ? '启用' : '停用'),
                '运行　' + (item.active ? '已启用' : '已停用')
            ],
            actions,
            reason: essential ? '项目必需' : users.length ? '被 ' + users.length + ' 个插件依赖' : '操作条件',
            disabled: loading || uploading,
            run: action => action === 'update' ? panel.confirmUpdates([item], revision) : panel.confirm(item, action, revision)
        });
    }

    function updatable() {
        return items.filter(item => item.update && !item.update.blocked);
    }

    async function checkUpdates(rows) {
        updateStatus.textContent = '正在检查更新…';
        updateBar.classList.remove('failed');
        try {
            const {items: updates, matched, total} = await panel.request('/system/app-store/updates', null, 45000);
            if (rows !== items || loading) return;
            for (const item of rows) {
                if (item.installed) item.update = updates.find(update => update.id === item.id);
            }
            const count = updatable().length;
            const message = [];
            if (count) message.push(count + ' 个可更新');
            if (updates.length > count) message.push((updates.length - count) + ' 个暂不可更新');
            if (!matched) message.push('应用市场暂无匹配版本');
            else if (matched < total) message.push('应用市场已匹配 ' + matched + '/' + total);
            if (!updates.length && matched) message.push('暂无更新');
            updateStatus.textContent = message.join(' · ');
            if (updates.length) render();
        } catch (error) {
            if (rows !== items || loading) return;
            updateBar.classList.add('failed');
            updateStatus.textContent = '检查更新失败 · ' + (error.status ? error.message : '请刷新重试');
        }
    }

    function render() {
        if (uploadButton) uploadButton.disabled = uploading || loading || !revision || panel.busy();
        $('#refresh').disabled = loading || uploading || panel.busy();
        if (updateBar) updateBar.hidden = local || loading || panel.busy() || !updateStatus.textContent;
        if (updateAll) {
            updateAll.hidden = !updatable().length;
            updateAll.disabled = uploading || loading || panel.busy();
        }
        const rows = items.filter(item => item.installed !== local);
        $('#installed span').textContent = loading ? '' : rows.length;
        panel.list(rows, local ? item => item.source : displayState, pluginCard, loading && '正在加载插件…',
            !rows.length && (panel.busy() || !revision));
    }

    function switchList(showLocal) {
        local = showLocal;
        $('#installed').firstChild.textContent = local ? '本地包 ' : '已安装 ';
        available.textContent = local ? '返回已安装' : '本地包';
        available.setAttribute('aria-pressed', local);
        panel.filters(local ? {'': '全部来源', ...sources} :
            {'': '全部状态', active: '已启用', inactive: '已停用', pending: '配置未生效'});
        render();
    }

    async function loadList(completed) {
        if (loading) return;
        loading = true;
        render();
        try {
            const data = await panel.request('/system/plugins/data');
            items = data.items.sort((a, b) =>
                Number(b.category === 'business') - Number(a.category === 'business'));
            revision = data.revision;
            panel.track(data.job, Boolean(completed));
            if (updateBar) {
                updateStatus.textContent = '';
                if (data.job?.status !== 'running' && items.some(item => item.id === 'appStore' && item.active)) {
                    checkUpdates(items);
                }
            }
            if (completed?.status === 'success' && ['install', 'uninstall'].includes(completed.action)) {
                switchList(completed.action === 'uninstall');
            }
        } catch (error) {
            items = [];
            revision = null;
            if (updateBar) updateStatus.textContent = '';
            panel.feedback('failed', error.message, true);
        } finally {
            loading = false;
            render();
        }
    }

    async function previewArchive(files) {
        if (uploading) return;
        const file = files[0], error = $('#upload-error'), progress = $('#upload-progress');
        error.hidden = true;
        if (files.length !== 1 || !/\.zip$/i.test(file.name) || !file.size || file.size > 64 * 1024 * 1024) {
            error.textContent = '请选择一个非空的 ZIP 插件包，最大 64 MiB。';
            error.hidden = false;
            return;
        }
        const form = new FormData();
        form.append('archive', file);
        uploading = dropZone.disabled = uploadButton.disabled = true;
        dropZone.querySelector('i').className = 'layui-icon layui-icon-loading';
        progress.textContent = '正在上传并校验 ' + file.name + '…';
        progress.hidden = false;
        try {
            const preview = await panel.request('/system/plugins/upload', form, 190000);
            if (!uploadDialog.open) {
                panel.discard(preview.upload);
                return;
            }
            uploadDialog.close();
            panel.confirm(preview.item, 'install', revision, preview, '上传安装');
        } catch (reason) {
            error.textContent = reason.status ? reason.message : '上传未完成，请检查网络后重试。';
            error.hidden = false;
        } finally {
            uploading = dropZone.disabled = false;
            dropZone.querySelector('i').className = 'layui-icon layui-icon-upload-drag';
            progress.hidden = true;
            render();
        }
    }

    function bindUpload() {
        const archive = $('#archive');
        uploadButton.addEventListener('click', () => {
            $('#upload-error').hidden = true;
            uploadDialog.showModal();
        });
        $('#upload-cancel').addEventListener('click', () => uploadDialog.close());
        dropZone.addEventListener('click', () => archive.click());
        archive.addEventListener('change', () => {
            if (archive.files.length) previewArchive(archive.files);
            archive.value = '';
        });
        uploadDialog.addEventListener('dragover', event => {
            event.preventDefault();
            if (!uploading) dropZone.classList.add('dragging');
        });
        uploadDialog.addEventListener('dragleave', () => dropZone.classList.remove('dragging'));
        uploadDialog.addEventListener('drop', event => {
            event.preventDefault();
            dropZone.classList.remove('dragging');
            previewArchive(event.dataTransfer.files);
        });
    }

    if (updateBar) {
        const refresh = $('#refresh');
        refresh.title = '刷新列表并检查更新';
        refresh.setAttribute('aria-label', refresh.title);
    }
    if (uploadButton) bindUpload();
    updateAll?.addEventListener('click', () => panel.confirmUpdates(updatable(), revision));
    available.addEventListener('click', () => switchList(!local));
    switchList(false);
    loadList();
})();
