(() => {
    'use strict';
    const $ = selector => document.querySelector(selector);
    const panel = window.createPluginPanel(render, load);
    const errorBox = $('#market-error');
    let items = [], loading = false, downloading;

    function card(item) {
        const details = [];
        if (item.installed_version) details.push('本机版本　v' + item.installed_version);
        if (item.size) details.push('大小　' + item.size.toLocaleString('zh-CN') + ' 字节');
        if (item.optional?.length) details.push('可选依赖　' + item.optional.join('、'));
        return panel.cardFor(item, items, {
            badge: item.installed ? '已安装' : panel.category(item),
            state: item.installed ? 'active' : '',
            details,
            actions: item.installed ? [] : ['install'],
            reason: '安装条件',
            disabled: loading || downloading,
            progress: downloading === item ? '下载中…' : '',
            run: () => preview(item)
        });
    }

    function render() {
        $('#refresh').disabled = loading || Boolean(downloading) || panel.busy();
        $('#market span').textContent = loading || !errorBox.hidden ? '' : items.length;
        panel.list(items, item => item.category, card, loading && '正在连接应用市场…', !errorBox.hidden);
    }

    async function load() {
        if (loading || downloading) return;
        loading = true;
        items = [];
        errorBox.hidden = true;
        $('#market-driver').textContent = '';
        render();
        try {
            const data = await panel.request('/system/app-store/catalog', null, 45000);
            items = data.items;
            $('#market-driver').textContent = {postgres:'PostgreSQL', sqlite:'SQLite', mysql:'MySQL'}[data.driver] || data.driver;
        } catch (error) {
            $('#market-error span').textContent = error.status ? error.message : '无法连接应用市场';
            errorBox.hidden = false;
        } finally {
            loading = false;
            render();
        }
    }

    async function preview(item) {
        if (downloading || loading || panel.busy()) return;
        downloading = item;
        $('#notice').hidden = true;
        render();
        try {
            const data = await panel.request('/system/app-store/preview', {
                plugin:item.id, version:item.version, sha256:item.sha256
            }, 190000);
            panel.confirm(data.item, 'install', data.revision, data, 'pear.davidhsiang.top');
        } catch (error) {
            panel.feedback('failed', error.status ? error.message : '下载未完成，请检查网络后重试。');
        } finally {
            downloading = null;
            render();
        }
    }

    panel.filters({'': '全部分类', business: '业务', extension: '扩展', example: '示例'});
    $('#market-retry').addEventListener('click', load);
    load();
})();
