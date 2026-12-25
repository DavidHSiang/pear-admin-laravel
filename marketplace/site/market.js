'use strict';

const drivers = new Map([
    ['postgres', 'PostgreSQL'],
    ['sqlite', 'SQLite'],
    ['mysql', 'MySQL'],
]);
const groups = new Map([
    ['all', '全部插件'],
    ['business', '业务功能'],
    ['extension', '扩展工具'],
    ['example', '开发示例'],
]);
const icons = {
    search: 'M20.8 20.8 16 16 M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 0 1 15 0Z',
    download: 'M12 3v12m-5-5 5 5 5-5M4 15v4a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-4',
    external: 'M5 19 19 5M6 5h13v13',
    back: 'M20 12H4m7-7-7 7 7 7',
    chevron: 'm6 9 6 6 6-6',
    copy: 'M8 8h13v13H8zM15 5V3H3v12h2',
    done: 'M4 13l5 5L20 6',
    book: 'M12 6C9.4 4 6 3.8 2 5v14c4-1.2 7.4-1 10 1 2.6-2 6-2.2 10-1V5c-4-1.2-7.4-1-10 1Zm0 0v14',
    github: 'M9 21.5c-4 .9-4-2-5.5-2.5m11 3v-3.6c0-1 .1-1.6-.5-2.2 3.1-.4 6.5-1.5 6.5-7a5.1 5.1 0 0 0-1.4-3.6c.2-.4.6-1.8-.1-3.6-1.3-.4-3.4.9-4.2 1.4a15 15 0 0 0-6.1 0C7.9 2.9 5.8 1.6 4.5 2c-.7 1.8-.3 3.2-.1 3.6A5.1 5.1 0 0 0 3 9.2c0 5.5 3.4 6.6 6.5 7-.5.5-.7 1.3-.7 2.1V22',
    db: 'M3.5 5.5a8.5 3.5 0 1 0 17 0 8.5 3.5 0 1 0-17 0Zm0 0v13a8.5 3.5 0 0 0 17 0v-13m-17 6.5a8.5 3.5 0 0 0 17 0',
    dept: 'M9 2.5h6v5H9zM2 16.5h6v5H2zM16 16.5h6v5h-6zM12 8v4m-7 4v-4h14v4',
    log: 'M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6M8 12h8m-8 4h6',
    mail: 'M5 4h14a2.5 2.5 0 0 1 2.5 2.5v11A2.5 2.5 0 0 1 19 20H5a2.5 2.5 0 0 1-2.5-2.5v-11A2.5 2.5 0 0 1 5 4ZM3 7l9 6 9-6',
    monitor: 'M1.5 12H7l3.5-9 4 18 3-9h5',
    photo: 'M6 2.5h12A3.5 3.5 0 0 1 21.5 6v12a3.5 3.5 0 0 1-3.5 3.5H6A3.5 3.5 0 0 1 2.5 18V6A3.5 3.5 0 0 1 6 2.5Zm-3 15 5-5 3 3 6-6 4 4M10 8a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0Z',
    giftManager: 'M3 8h18v4H3zM5 12v9h14v-9M12 8v13M12 8C2 8 5 0 9 3c2 1.4 3 5 3 5s1-3.6 3-5c4-3 7 5-3 5Z',
    replacePage: 'M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2ZM3 9h18M9 9v12',
    realip: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0ZM2 12h20M12 2a15 15 0 0 1 0 20 15 15 0 0 1 0-20Z',
    code: 'm7 6-5 6 5 6M17 6l5 6-5 6M14 3l-4 18',
};
const notes = {
    dept: '维护部门树，在用户管理中筛选或分配所属部门。停用插件后保留已有部门数据。旧项目如果已内置部门管理，无需重复安装。',
    dict: '在后台维护字典分类和字典项，集中管理业务中使用的选项。',
    log: '查看登录记录和后台操作日志，按条件查找需要核对的操作。',
    mail: '发送邮件并查询发送记录。未配置 MAIL_HOST 时，本地开发使用测试收件箱，不向外投递邮件。',
    monitor: '在系统监控页查看 CPU、内存与磁盘用量。进程操作按钮只显示提示。',
    photo: '管理后台图片，提供上传、预览、删除和个人头像裁剪功能。',
    giftManager: '管理兑换码。首次安装并启动后，运行下方的初始化命令，创建菜单、权限及两条示例记录。',
    realip: '在日志中记录本机反向代理转发的 IP 地址。先启用日志管理，并在本机代理中覆盖客户端传入的转发头。',
    replacePage: '启用后会替换根路径的默认首页。停用并重启即可恢复原首页。',
    helloworld: '用于学习路由和模板注册的简单插件。启动项目后访问 /hello_world/ 查看示例。',
};
const order = ['monitor', 'photo', 'mail', 'dict', 'dept', 'log', 'giftManager', 'realip', 'replacePage', 'helloworld'];
const $ = (selector) => document.querySelector(selector);
const search = $('input[type=search]');
const catalog = $('#catalog');
const { plugins, connector } = catalog ? JSON.parse(catalog.textContent) : { plugins: [] };
const byId = new Map(plugins.map((p) => [p.id, p]));
plugins.sort((a, b) => rank(a.id) - rank(b.id));
function rank(id) {
    const position = order.indexOf(id);
    return position < 0 ? order.length : position;
}

function node(tag, className, ...children) {
    const el = document.createElement(tag);
    el.className = className;
    el.append(...children);
    return el;
}

function icon(key) {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    svg.setAttribute('viewBox', '0 0 24 24');
    svg.setAttribute('aria-hidden', 'true');
    const path = document.createElementNS(svg.namespaceURI, 'path');
    path.setAttribute('d', Object.hasOwn(icons, key) ? icons[key] : icons.code);
    svg.append(path);
    return svg;
}

document.querySelectorAll('[data-icon]').forEach((el) => el.replaceWith(icon(el.dataset.icon)));
function mark(plugin) {
    return node('span', 'mark ' + plugin.id, icon(plugin.id === 'dict' ? 'book' : plugin.id));
}
function link(href, name, ...children) {
    const el = node('a', name, ...children);
    el.href = href;
    return el;
}
function action(name, label, fn) {
    const el = node('button', name, label);
    el.type = 'button';
    el.addEventListener('click', fn);
    return el;
}

function size(bytes) {
    if (bytes < 1024) return bytes + ' B';
    if (bytes < 1024 * 1024) return Number((bytes / 1024).toFixed(1)) + ' KB';
    return (bytes / 1024 / 1024).toFixed(2) + ' MB';
}

let group = 'all';
let driver = 'postgres';
const select = $('.db select');
for (const [key, label] of drivers) select.add(new Option(label, key));
function saveFilters() {
    if (location.protocol === 'file:') return;
    const url = new URL(location.href);
    for (const [key, value] of [
        ['db', driver],
        ['q', search.value.trim()],
        ['category', group],
    ]) {
        if (
            !value ||
            (key === 'category' && value === 'all') ||
            (key === 'db' && value === 'postgres' && !select.disabled)
        )
            url.searchParams.delete(key);
        else url.searchParams.set(key, value);
    }
    history.replaceState(null, '', url);
}

function selectDriver(next) {
    driver = next;
    saveFilters();
    render(false);
}
select.onchange = () => selectDriver(select.value);

function download(plugin, primary = false) {
    const pack = plugin.downloads[driver];
    const el = link(
        pack.file,
        primary ? 'download primary' : 'download',
        icon('download'),
        primary ? '下载 ZIP' : '下载',
    );
    el.download = pack.file.split('/').pop();
    el.setAttribute('aria-label', '下载' + plugin.name + ' ' + drivers.get(driver) + ' ZIP');
    el.title = el.download;
    return el;
}

const filters = new Map();
for (const [key, label] of groups) {
    const count = plugins.filter((p) => key === 'all' || p.category === key).length;
    const button = action('filter', label, () => {
        group = key;
        saveFilters();
        list();
    });
    button.append(node('span', '', String(count)));
    filters.set(key, button);
    $('#categories').append(button);
}

function list() {
    select.value = driver;
    for (const [key, button] of filters) button.setAttribute('aria-pressed', key === group);
    const query = search.value.toLowerCase().trim();
    const visible = plugins.filter(
        (p) =>
            (group === 'all' || group === p.category) &&
            [p.name, p.description, p.id, notes[p.id]].join(' ').toLowerCase().includes(query),
    );
    const grid = $('#plugins');
    grid.replaceChildren();
    $('#results').textContent = '找到 ' + visible.length + ' 个插件';
    for (const p of visible) {
        const title = link('#plugin/' + p.id, 'title', p.name);
        const top = node(
            'div',
            'intro',
            mark(p),
            node('div', 'heading', node('h2', '', title), node('span', 'meta', p.id)),
        );
        const info = node('div', 'stats', 'v' + p.version, node('span', '', size(p.downloads[driver].size)));
        grid.append(
            node(
                'article',
                'plugin',
                top,
                node('p', 'summary', p.description),
                node('div', 'bottom', info, download(p)),
            ),
        );
    }
    if (!visible.length) {
        const reset = action('outline', '清除筛选', () => {
            group = 'all';
            search.value = '';
            saveFilters();
            list();
            search.focus();
        });
        grid.append(
            node(
                'div',
                'empty',
                icon('search'),
                node('h2', '', catalog ? '没有匹配的插件' : '请先构建插件目录'),
                reset,
            ),
        );
    }
}
search.oninput = () => {
    saveFilters();
    list();
};
document.addEventListener('keydown', (event) => {
    if (
        event.key === '/' &&
        !event.ctrlKey &&
        !event.metaKey &&
        !event.altKey &&
        !event.isComposing &&
        !$('#market').hidden &&
        event.target !== search
    ) {
        event.preventDefault();
        search.focus();
    }
});

function snippet(content) {
    const code = node('code', '', content);
    const copy = action('copy', icon('copy'), async () => {
        try {
            await navigator.clipboard.writeText(content);
            copy.replaceChildren(icon('done'), '已复制');
        } catch {
            const range = document.createRange();
            range.selectNodeContents(code);
            const selection = window.getSelection();
            selection.removeAllRanges();
            selection.addRange(range);
            copy.replaceChildren('请手动复制');
        }
        setTimeout(() => copy.replaceChildren(icon('copy')), 2000);
    });
    copy.setAttribute('aria-label', '复制命令');
    return node('div', 'snippet', node('pre', '', code), copy);
}

function dependencies(ids, label) {
    const line = node('div', 'requirements', node('strong', '', label));
    for (const id of ids) {
        const dep = byId.get(id);
        line.append(dep ? link('#plugin/' + id, 'inline', dep.name, icon('external')) : id);
    }
    return line;
}

function installation(p) {
    const pack = p.downloads[driver];
    const path = '"$HOME/Downloads/' + pack.file.split('/').pop() + '"';
    const commands = ['pear-admin-laravel start'];
    if (p.id === 'giftManager') commands.push('pear-admin-laravel artisan gift init');
    const latest = ['pear-admin-laravel plugin install --path ' + path + ' --enable', ...commands];
    const legacy = [
        'dir=$(mktemp -d)',
        'unzip -q ' + path + ' -d "$dir"',
        'pear-admin-laravel plugin install --path "$dir/' + p.id + '" --enable',
        ...commands,
    ];
    const section = node(
        'div',
        'installation',
        node('h2', '', '安装插件'),
        node('p', '', '在后台项目根目录执行。以下命令假设 ZIP 保存在用户的 Downloads 目录。'),
    );
    if (p.required.length) section.append(dependencies(p.required, '先安装并启用'));
    if (p.optional.length) section.append(dependencies(p.optional, '可选依赖'));
    section.append(
        node('h3', '', 'v2.2.0 及以上 · 直接安装 ZIP'),
        snippet(latest.join(' &&\n')),
        node('h3', '', 'v2.1.3 · 解压后安装'),
        snippet(legacy.join(' &&\n')),
    );
    return section;
}

function detail(p) {
    const pack = p.downloads[driver];
    const title = node(
        'div',
        'intro',
        mark(p),
        node('div', 'heading', node('h1', '', p.name), node('span', 'meta', p.id + ' · v' + p.version)),
    );
    const picker = $('.toolbar .db').cloneNode(true);
    const box = picker.querySelector('select');
    box.value = driver;
    box.onchange = () => {
        selectDriver(box.value);
        $('#details select').focus({ preventScroll: true });
    };
    const panel = node(
        'aside',
        'package',
        node('h2', '', '下载源码包'),
        node('p', '', '选择项目使用的数据库'),
        picker,
        download(p, true),
        node('div', 'filename', pack.file.split('/').pop() + ' · ' + size(pack.size)),
        node('h3', '', 'SHA-256'),
        node('code', 'digest', pack.sha256),
        link('#guide', 'inline', '安装指南', icon('external')),
    );
    const body = node(
        'article',
        'readme',
        title,
        node('p', 'description', notes[p.id] || p.description),
        installation(p),
    );
    return node('div', 'detail-layout', body, panel);
}

function connect() {
    const file = connector.file.split('/').pop();
    const get = link(connector.file, 'download primary', icon('download'), '下载后台接入插件');
    get.download = file;
    const endpoint = new URL('index.html', location.href);
    const published = ['https:', 'http:'].includes(endpoint.protocol) && !endpoint.username && !endpoint.password;
    const url = published ? endpoint.href : 'https://example.org/marketplace/index.html';
    const archive = '"$HOME/Downloads/' + file + '"';
    return node(
        'article',
        'guide-page',
        node('h1', '', '接入后台'),
        node('p', '', '将同一个市场放进「系统管理」。后台会自动匹配项目的数据库，用户可在标签页内浏览和下载插件。'),
        node(
            'div',
            'connection',
            get,
            node('div', 'filename', file + ' · ' + size(connector.size)),
            node('code', 'digest', 'SHA-256 ' + connector.sha256),
        ),
        node('h2', '', '安装入口'),
        node('p', '', '仓库演示后台已包含此入口。其他项目下载接入包后，在项目根目录使用 v2.2.0 或更新版本安装。'),
        snippet('pear-admin-laravel plugin install --path ' + archive + ' --enable'),
        node('p', '', '使用 v2.1.3 时，先解压 ZIP，再将 --path 指向解压后的 marketplace 目录。'),
        node('h2', '', '指定市场地址'),
        node(
            'p',
            '',
            published
                ? '使用当前站点时，启动后台前设置以下环境变量。独立站点需要允许后台域名以内嵌方式加载。'
                : '将市场发布到可访问的站点，把以下示例网址换成实际入口。也可以将市场文件放入后台 public/marketplace 目录，省略环境变量。',
        ),
        snippet("export PEAR_MARKETPLACE_URL='" + url.replaceAll("'", '%27') + "'\npear-admin-laravel start"),
        node('p', '', '登录后打开「系统管理 → 插件市场」。普通账号需要由管理员分配“插件市场”权限。'),
    );
}

function guide() {
    const example = byId.get('dict').downloads[driver].file.split('/').pop();
    return node(
        'article',
        'guide-page',
        node('h1', '', '安装指南'),
        node('h2', '', '选择匹配的数据库'),
        node(
            'p',
            '',
            '在项目根目录的 storage/pear-local/settings.json 中查看 driver 字段。选择相同的数据库，再下载插件。请勿分享包含凭据的配置文件。',
        ),
        node('h2', '', '检查源码和依赖'),
        node(
            'p',
            '',
            '插件会参与 Rust 编译，并可能执行数据库迁移。安装前检查来源、依赖和变更，备份业务数据。用 SHA-256 对照下载详情中的校验值。',
        ),
        snippet('shasum -a 256 "$HOME/Downloads/' + example + '"'),
        node('h2', '', '在后台项目中安装'),
        node('p', '', 'v2.2.0 起可直接安装 ZIP。下方以数据字典为例。使用 v2.1.3 时，请在插件详情页查看解压安装命令。'),
        snippet(
            'pear-admin-laravel plugin list\npear-admin-laravel plugin install --path "$HOME/Downloads/' +
                example +
                '" --enable &&\npear-admin-laravel start',
        ),
        node('p', '', '如果项目中已安装同名插件，无需重复安装。已停用的插件可以直接启用。'),
        snippet('pear-admin-laravel plugin enable dict\npear-admin-laravel start'),
        link('#plugin/dict', 'inline', '查看数据字典', icon('external')),
    );
}

function render(navigated = true) {
    const hash = location.hash.slice(1);
    const details = $('#details');
    const item = hash.startsWith('plugin/') && byId.get(hash.slice(7));
    const showGuide = hash === 'guide';
    const showConnect = hash === 'connect' && connector;
    const showDetails = Boolean(item || showGuide || showConnect);
    $('#market').hidden = showDetails;
    details.hidden = !showDetails;
    $('.home').setAttribute('aria-current', showGuide || showConnect ? 'false' : 'page');
    $('.connect').setAttribute('aria-current', showConnect ? 'page' : 'false');
    $('.guide').setAttribute('aria-current', showGuide ? 'page' : 'false');
    document.title =
        (showGuide ? '安装指南' : showConnect ? '接入后台' : item ? item.name : '插件市场') + ' · Pear Admin';
    if (showDetails) {
        details.replaceChildren(
            link('#', 'back', icon('back'), '返回市场'),
            showGuide ? guide() : showConnect ? connect() : detail(item),
        );
    } else {
        list();
    }
    if (navigated) {
        const title = $(showDetails ? '#details h1' : '#market h1');
        title.tabIndex = -1;
        title.focus({ preventScroll: true });
        window.scrollTo(0, 0);
    }
}

const params = new URLSearchParams(location.search);
if (drivers.has(params.get('db'))) driver = params.get('db');
if (params.get('embed') === '1' && drivers.has(params.get('db'))) {
    document.body.classList.add('embedded');
    select.disabled = true;
    select.title = '已匹配当前项目数据库';
}
if (groups.has(params.get('category'))) group = params.get('category');
search.value = params.get('q') || '';
window.addEventListener('hashchange', () => render());
render(false);
