// This preview runs locally in the CLI and the admin. Never load live login or business pages here.
(() => {
    const adminPages = { dashboard: '工作台', users: '用户管理', login: '登录页', dialog: '弹窗' };
    const frontPages = { home: '首页', list: '列表', detail: '详情' };
    const styles = `
        :host { display:block; width:100%; min-width:0; container-type:inline-size; }
        * { box-sizing:border-box; font:inherit; }
        [hidden] { display:none!important; }
        .tools, .tabs, .heading, .bar, .brand, .shell, .login { display:flex; align-items:center; }
        .tools { justify-content:space-between; gap:8px; flex-wrap:wrap; margin-bottom:14px; }
        .tabs { flex-wrap:wrap; gap:2px; }
        button { cursor:pointer; background:none; color:inherit; border:1px solid transparent; font-size:13px; padding:8px 11px; border-radius:6px; }
        button:hover { background:color-mix(in srgb, currentColor 6%, transparent); }
        button[aria-pressed=true] { background:color-mix(in srgb, currentColor 9%, transparent); border-color:color-mix(in srgb, currentColor 11%, transparent); font-weight:600; }
        button:focus-visible { outline:2px solid currentColor; }
        .sample { container-type:inline-size; position:relative; margin:auto; border-radius:8px; overflow:hidden; background:var(--bg); color:var(--fg);
                  border:1px solid var(--line); font:13px/1.55 system-ui,"PingFang SC",sans-serif; }
        .sample.mobile { max-width:375px; }
        .shell { align-items:stretch; min-height:349px; }
        .nav { background:var(--nav); color:var(--nav-text); padding:0 10px; flex-shrink:0; min-width:140px; border-right:1px solid var(--line); }
        .brand { gap:9px; font-size:16px; font-weight:650; min-width:0; }
        .title { max-width:163px; overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
        .brand svg { width:22px; height:29px; color:var(--primary); flex:none; }
        .nav .brand { height:58px; padding-inline:7px; }
        .nav .item { padding:9px 12px; border-radius:var(--radius); margin-block:4px; }
        .item.selected { background:var(--primary); color:var(--on); }
        .top .shell { flex-direction:column; }
        .top .nav { display:flex; gap:6px; align-items:center; border:none; }
        .top .item { white-space:nowrap; }
        .main { flex:1; min-width:0; }
        .bar { justify-content:space-between; padding:12px 16px; background:var(--surface); border-bottom:1px solid var(--line); }
        .box { background:var(--surface); border-radius:var(--radius); margin:15px; padding:17px; }
        .heading { justify-content:space-between; gap:6px; margin-bottom:12px; }
        strong { font-weight:600; font-size:15px; }
        .muted, th { color:var(--muted); }
        .action { display:block; padding:7px 13px; color:var(--on); background:var(--primary); border-radius:var(--radius); text-align:center; }
        table { width:100%; border-collapse:collapse; text-align:left; color:inherit; }
        td, th { padding:var(--gap) 8px; border-bottom:1px solid var(--line); white-space:nowrap; }
        th { background:var(--bg); padding-block:9px; }
        td:last-child { color:var(--link); }
        tbody tr:last-child td { border:0; }
        .status { display:inline-block; width:7px; height:7px; background:var(--success); border-radius:50%; margin-right:6px; }
        .paused .status { background:var(--muted); }
        .columns { display:flex; justify-content:space-between; gap:3%; align-items:end; padding-inline:2%; height:153px; border-bottom:1px solid var(--line); }
        .column { height:100%; width:13%; display:flex; align-items:end; justify-content:center; gap:3px; }
        .column i { width:36%; background:var(--chart1); border-radius:2px 2px 0 0; }
        .column i + i { background:var(--chart2); }
        .days { display:flex; justify-content:space-around; margin-top:9px; font-size:12px; color:var(--muted); }
        .login { min-height:349px; justify-content:center; gap:4%; padding:22px; }
        .art { width:42%; min-width:0; }
        .art img,.art svg { display:block; width:100%; object-fit:contain; max-height:265px; border-radius:var(--radius); }
        .form { background:var(--surface); border-radius:var(--radius); padding:22px; width:min(100%,266px); box-shadow:0 8px 26px rgba(20,38,73,.09); }
        .form .brand { justify-content:center; margin:5px 0 20px; }
        .field { display:flex; justify-content:space-between; padding:9px 11px; border:1px solid var(--line); border-radius:var(--radius); margin:8px 0 12px; color:var(--muted); }
        .field em { font:italic 600 15px monospace; color:var(--link); letter-spacing:3px; }
        .overlay { position:absolute; inset:0; display:grid; place-items:center; padding:15px; background:#10162660; }
        .overlay .form { width:min(100%,300px); }
        .overlay .field { color:var(--fg); }
        .overlay .heading:last-child { margin:0; justify-content:end; gap:18px; }
        .site { --pad:calc(var(--gap) + 4px); padding-inline:12px; min-height:350px; }
        .site > * { width:max(min(100%,460px),var(--width)); margin-inline:auto; }
        .site header, .site nav, .site footer, .banner { display:flex; align-items:center; gap:18px; }
        .site header, .site footer { justify-content:space-between; padding-block:var(--pad); }
        .site nav span:first-child, .more { color:var(--link); font-weight:600; }
        .site[data-navigation=center] header { flex-direction:column; gap:8px; }
        .site[data-navigation=minimal] header { padding-block:8px; }
        .site[data-navigation=minimal] .brand { font-size:13px; }
        .site[data-navigation=minimal] .brand svg { width:16px; height:20px; }
        .site footer { font-size:12px; color:var(--muted); }
        .site[data-footer=center] footer { justify-content:center; }
        .site[data-footer=hidden] footer { display:none; }
        .site[data-footer=hidden] { padding-bottom:var(--pad); }
        .banner, .story, .feature, .related { border-radius:var(--radius); background:var(--surface); overflow:hidden; }
        .banner { justify-content:space-between; margin-bottom:var(--pad); background:color-mix(in srgb,var(--primary) 12%,var(--surface)); }
        .banner .intro { padding:calc(2 * var(--pad)); }
        .banner .action { width:fit-content; margin-top:var(--pad); }
        .banner .landscape { width:48%; min-height:150px; align-self:stretch; height:auto; }
        .site[data-homepage=hero] .banner { position:relative; isolation:isolate; justify-content:center; text-align:center; }
        .site[data-homepage=hero] .banner .action { margin-inline:auto; }
        .site[data-homepage=hero] .banner .landscape { position:absolute; z-index:-1; right:0; height:100%; width:100%; mask-image:linear-gradient(to top,black,transparent 75%); }
        .site[data-homepage=compact] .banner .landscape { display:none; }
        .site[data-homepage=compact] .intro { padding:var(--pad); width:100%; display:flex; align-items:center; gap:var(--gap); flex-wrap:wrap; }
        .site[data-homepage=compact] .action { margin:0 0 0 auto; }
        .site h2 { font-size:clamp(18px,3cqi,26px); margin:0 0 4px; font-weight:660; }
        .stories { display:grid; grid-template-columns:repeat(3,minmax(0,1fr)); gap:var(--gap); }
        .landscape { display:block; width:100%; height:88px; }
        .stories .story:nth-child(2) .landscape { transform:scaleX(-1); color:var(--chart2); }
        .stories .story:nth-child(3) .landscape { color:var(--chart1); }
        .story div, .feature, .related { padding:var(--pad); }
        .story div span { display:block; font-size:12px; color:var(--muted); margin-top:4px; }
        .site[data-listing=list] .stories { grid-template-columns:1fr; }
        .site[data-listing=list] .story { display:flex; align-items:center; }
        .site[data-listing=list] .landscape { width:30%; }
        .site[data-listing=magazine] .stories { grid-template-columns:repeat(2,minmax(0,1fr)); }
        .site[data-listing=magazine] .story:first-child { grid-column:1/-1; }
        .article { display:grid; gap:var(--gap); }
        .article .landscape { height:135px; margin-block:var(--pad); border-radius:var(--radius); }
        .article p { margin:6px 0 0; line-height:1.8; }
        .site[data-detail=article] .article { width:min(100%,var(--width),530px); }
        .site[data-detail=aside] .article { grid-template-columns:minmax(0,1fr) 25%; align-items:start; }
        .site:not([data-detail=aside]) .related { display:none; }
        @container (max-width:740px) {
            .dept, .top .item:last-child { display:none; }
            .nav { min-width:119px; }
            .nav .brand { font-size:14px; }
            .nav .title { max-width:103px; }
            .box { margin:10px; padding:13px; }
            td, th { padding-inline:6px; }
        }
        @container (max-width:585px) {
            .site > *, .site[data-detail=article] .article { width:100%; }
            .site nav { gap:10px; }
            .site .title { max-width:100px; }
            .site[data-homepage=split] .banner { flex-direction:column; align-items:start; gap:0; }
            .site .banner .intro { padding:var(--pad); }
            .site .banner .landscape { width:100%; min-height:78px; height:78px; }
            .site .stories { grid-template-columns:repeat(2,minmax(0,1fr)); }
            .site[data-listing=grid] .story:last-child { grid-column:1/-1; }
            .site[data-detail=aside] .article { grid-template-columns:1fr; }
            .shell { display:block; min-height:318px; }
            .nav { display:flex; align-items:center; width:100%; gap:8px; }
            .nav .brand { flex:1; height:50px; }
            .nav .item:not(.selected),.art,.bar { display:none; }
            .nav .item.selected { display:block; white-space:nowrap; }
            .box { margin:8px; padding:11px; }
            .login { min-height:318px; padding:18px; }
        }
        @container (max-width:385px) {
            .site header { gap:4px; }
            .site nav span:nth-child(2) { display:none; }
            .role { display:none; }
            button { padding-inline:8px; }
            td, th { padding-inline:4px; }
        }
        @media (pointer:coarse) { button { min-height:44px; } }
    `;
    const brand = `<div class="brand"><svg viewBox="0 0 30 34" aria-hidden="true">
        <path d="M14 8c-6 0-5 6-9 11C-3 31 12 34 19 32s11-8 6-15c-4-5-4-9-11-9M16 7Q20-1 28 2q-3 8-12 5" fill="currentColor"/>
        <path d="M8 22q-2 4 3 6" stroke="var(--on)" stroke-width="2" fill="none" stroke-linecap="round"/>
    </svg><span class="title"></span></div>`;
    const hills = [
        'M0 123 77 61 144 96 240 22 337 89 400 51V155H0Z',
        'M0 93Q71 68 130 90T264 88 400 76V155H0Z',
        'M0 36 47 42 96 75 132 48 227 109 312 80 400 45V155H0Z',
    ];
    const landscape = (variant = 0) => `<svg class="landscape" aria-hidden="true">
        <rect width="100%" height="100%" fill="var(--primary)" opacity=".12" />
        <circle cx="73%" cy="31%" r="${variant ? 10 : 15}" fill="white" opacity=".9" />
        <svg viewBox="0 0 400 155" preserveAspectRatio="none">
            <path d="${hills[variant]}" fill="var(--primary)" opacity=".36"/>
            <path d="M0 87Q56 62 133 111T307 96 400 85V155H0Z" fill="currentColor" opacity=".28"/>
            <path d="M0 149Q89 113 184 130T337 111 400 101V155H0Z" fill="var(--primary)"/>
        </svg>
    </svg>`;
    const site = `<div class="site" hidden>
        <header>${brand}<nav><span>首页</span><span>归档</span><span>关于</span></nav></header>
        <div class="banner"><div class="intro"><h2>山野来信</h2>用镜头记录四季<span class="action">浏览作品</span></div>${landscape()}</div>
        <div class="stories">
            ${['山间的清晨', '听海的声音', '暮色里的小径']
                .map(
                    (name, i) =>
                        `<div class="story">${landscape(i)}<div><strong>${name}</strong><span>摄影 · 07 月 ${26 - i * 7} 日</span></div></div>`,
                )
                .join('')}
        </div>
        <div class="article">
            <div class="feature"><h2>山间的清晨</h2><span class="muted">林晓 · 07 月 26 日</span>${landscape()}
                <strong>日出之前</strong><p>沿着山脊向东走，雾气慢慢散开。第一束光越过山峰，落在脚下的草地上。</p></div>
            <div class="related"><strong>相关阅读</strong><p class="more">听海的声音</p><p class="more">暮色里的小径</p></div>
        </div>
        <footer><span>© 山野来信</span><span>关于　联系</span></footer>
    </div>`;
    const markup = `<style>${styles}</style>
        <div class="tools">
            <div class="tabs" role="group" aria-label="样例页面">
                ${Object.entries({ ...adminPages, ...frontPages })
                    .map(([key, title]) => `<button type="button" data-page="${key}">${title}</button>`)
                    .join('')}
            </div>
            <div class="tabs" role="group" aria-label="预览视图">
                <button type="button" data-mode="light">浅色</button>
                <button type="button" data-mode="dark">深色</button>
                <button type="button" data-mobile aria-pressed="false">窄屏</button>
            </div>
        </div>
        <div class="sample" role="img" aria-live="polite">
            ${site}
            <div class="shell">
                <div class="nav">${brand}
                    <div class="item" data-tab="dashboard">工作台</div>
                    <div class="item" data-tab="users">用户管理</div>
                    <div class="item">角色管理</div><div class="item">插件市场</div>
                </div>
                <div class="main">
                    <div class="bar"><span class="path"></span><span>林晓　⌄</span></div>
                    <div class="box dashboard">
                        <div class="heading"><strong>访问趋势</strong><span class="muted">近 7 天</span></div>
                        <div class="columns"></div><div class="days"><span>周一</span><span>周二</span><span>周三</span><span>周四</span><span>周五</span><span>周六</span><span>周日</span></div>
                    </div>
                    <div class="box users">
                        <div class="heading"><strong>用户管理</strong><span class="action">＋ 新增用户</span></div>
                        <table><thead><tr><th>用户名</th><th class="role">角色</th><th class="dept">所属部门</th><th>状态</th><th>操作</th></tr></thead>
                        <tbody><tr><td>林晓</td><td class="role">超级管理员</td><td class="dept">研发部</td><td><i class="status"></i>正常</td><td>编辑</td></tr>
                        <tr><td>陈默</td><td class="role">管理员</td><td class="dept">产品部</td><td><i class="status"></i>正常</td><td>编辑</td></tr>
                        <tr><td>周宁</td><td class="role">运营专员</td><td class="dept">运营部</td><td><i class="status"></i>正常</td><td>编辑</td></tr>
                        <tr><td>杨奕</td><td class="role">访客</td><td class="dept">市场部</td><td class="paused"><i class="status"></i>停用</td><td>编辑</td></tr></tbody></table>
                    </div>
                </div>
            </div>
            <div class="overlay">
                <div class="form"><div class="heading"><strong>编辑用户</strong><span class="muted">×</span></div>
                姓名<div class="field">林晓</div>状态<div class="field">正常<span>⌄</span></div>
                <div class="heading"><span>取消</span><span class="action">保存</span></div></div>
            </div>
            <div class="login">
                <div class="art">
                    <img alt="" hidden>
                    <svg aria-hidden="true" viewBox="0 0 280 218">
                        <circle cx="140" cy="109" r="107" fill="var(--primary)" opacity=".09"/>
                        <rect x="33" y="37" width="212" height="143" rx="12" fill="var(--surface)"/>
                        <path d="M51 148L84 98l41 21 51-45 36 12" fill="none" stroke="var(--primary)" stroke-width="6" stroke-linecap="round"/>
                        <circle cx="216" cy="154" r="38" fill="var(--primary)"/>
                        <path d="m202 155 10 11 20-24" fill="none" stroke="var(--on)" stroke-width="6" stroke-linecap="round"/>
                    </svg>
                </div>
                <div class="form">${brand}<div class="field">账号</div><div class="field">密码</div>
                    <div class="field">验证码 <em>7K2P</em></div><span class="action">登 录</span>
                </div>
            </div>
        </div>`;

    const previews = new WeakMap();
    function create(host) {
        const root = host.attachShadow({ mode: 'open' });
        root.innerHTML = markup;
        const graph = root.querySelector('.columns');
        for (const n of [49, 72, 58, 81, 67, 84, 94]) {
            const column = document.createElement('div');
            column.className = 'column';
            for (const v of [n, n - 23]) column.appendChild(document.createElement('i')).style.height = v + '%';
            graph.appendChild(column);
        }
        const state = { root, page: 'users', mobile: false };
        root.addEventListener('click', ({ target }) => {
            if (!target.matches('button')) return;
            if (target.dataset.mode) state.mode = target.dataset.mode;
            if (target.dataset.page) state.page = target.dataset.page;
            if (target.hasAttribute('data-mobile')) state.mobile = !state.mobile;
            draw(state);
        });
        previews.set(host, state);
        return state;
    }

    function draw({ root, page, mobile, mode, options }) {
        const sample = root.querySelector('.sample');
        const dark = mode === 'dark';
        const frontend = options.target === 'frontend';
        const pages = frontend ? frontPages : adminPages;
        const theme = (frontend ? options.theme?.frontend : options.theme) || {};
        const settings = options.settings || {};
        const colors = theme[mode] || {};
        const layout = theme.layout || {};
        const navigation = settings.navigation || layout.navigation || (frontend ? 'top' : 'side-dark');
        const primary = settings.primary || colors.primary || (dark ? '#80D7AC' : '#13724E');
        const onPrimary = settings.primary ? contrast(primary) : colors.onPrimary || (dark ? '#111B2A' : '#FFFFFF');
        const fg = colors.text || (dark ? '#f2f4fa' : '#213042');
        const surface = colors.surface || (dark ? '#1D2937' : '#ffffff');
        const lightNav = navigation === 'side-light';
        const vars = {
            primary,
            on: onPrimary,
            fg,
            surface,
            link: contrast(primary) === contrast(surface) ? fg : primary,
            muted: colors.muted || (dark ? '#b8c0d0' : '#596778'),
            line: colors.border || (dark ? '#3A4959' : '#E0E5EB'),
            bg: colors.background || (dark ? '#121b27' : '#f2f5f8'),
            nav: lightNav ? surface : dark ? '#151e2c' : '#28333e',
            'nav-text': lightNav ? fg : '#eff3fa',
            success: colors.success || (dark ? '#80d7ac' : '#188452'),
            chart1: colors.chart1 || primary,
            chart2: colors.chart2 || (dark ? '#90CFDB' : '#61B3C4'),
        };
        for (const [k, v] of Object.entries(vars)) {
            if (/^#[0-9a-f]{6}$/i.test(v)) sample.style.setProperty('--' + k, v);
        }
        const radius = settings.radius ?? layout.radius ?? (frontend ? 8 : 4);
        sample.style.setProperty('--radius', Math.min(Math.max(radius, 0), frontend ? 24 : 16) + 'px');
        sample.style.setProperty(
            '--gap',
            { comfortable: '13px', compact: '7px' }[settings.density || layout.density] || '10px',
        );
        sample.classList.toggle('top', navigation === 'top');
        sample.classList.toggle('mobile', mobile);
        sample.setAttribute('aria-label', pages[page] + (dark ? '深色' : '浅色') + (mobile ? '窄屏' : '') + '预览');
        root.querySelector('.path').textContent = '首页 / ' + (page === 'dashboard' ? '工作台' : '用户管理');
        root.querySelectorAll('.title').forEach((el) => {
            el.textContent = options.name || 'Pear Admin';
        });
        root.querySelectorAll('[data-tab]').forEach((el) =>
            el.classList.toggle('selected', el.dataset.tab === (page === 'dashboard' ? page : 'users')),
        );
        root.querySelectorAll('button').forEach((el) => {
            if (el.dataset.page) el.hidden = !Object.hasOwn(pages, el.dataset.page);
            const selected =
                el.dataset.page === page || el.dataset.mode === mode || (el.hasAttribute('data-mobile') && mobile);
            el.setAttribute('aria-pressed', String(selected));
        });
        const site = root.querySelector('.site');
        site.hidden = !frontend;
        if (frontend) {
            const width = settings.width ?? layout.width ?? 1120;
            site.style.setProperty('--width', Math.min(Math.max(width, 720), 1600) / 16 + '%');
            site.dataset.navigation = navigation;
            site.dataset.homepage = settings.homepage || layout.homepage || 'hero';
            site.dataset.listing = settings.listing || layout.listing || 'grid';
            site.dataset.detail = settings.detail || layout.detail || 'article';
            site.dataset.footer = settings.footer || layout.footer || 'simple';
            site.querySelector('.banner').hidden = page !== 'home';
            site.querySelector('.stories').hidden = page === 'detail';
            site.querySelector('.article').hidden = page !== 'detail';
        }
        root.querySelector('.shell').hidden = frontend || page === 'login';
        root.querySelector('.dashboard').hidden = page !== 'dashboard';
        root.querySelector('.users').hidden = page === 'dashboard';
        root.querySelector('.overlay').hidden = page !== 'dialog';
        root.querySelector('.login').hidden = page !== 'login';
        root.querySelector('.art').hidden = theme.login?.layout === 'center';
        const image = root.querySelector('.art img');
        const src =
            !frontend &&
            options.image &&
            (/^data:image\/(png|jpeg|webp);base64,/i.test(options.image) || /^\/[^/\\]/.test(options.image))
                ? options.image
                : '';
        image.hidden = !src;
        root.querySelector('.art svg').hidden = !!src;
        if (src && image.getAttribute('src') !== src) image.src = src;
        if (!src) image.removeAttribute('src');
    }

    function contrast(color) {
        const [r, g, b] = [1, 3, 5].map((i) => {
            const c = parseInt(color.slice(i, i + 2), 16) / 255;
            return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
        });
        return r * 0.2126 + g * 0.7152 + b * 0.0722 > 0.179 ? '#000000' : '#ffffff';
    }

    window.PearThemePreview = {
        render(host, options) {
            const state = previews.get(host) || create(host);
            const frontend = options.target === 'frontend';
            const pages = frontend ? frontPages : adminPages;
            if (!state.options || state.options.mode !== options.mode || state.options.target !== options.target)
                state.mode = options.mode === 'dark' ? 'dark' : 'light';
            if (Object.hasOwn(pages, options.page)) state.page = options.page;
            else if (!Object.hasOwn(pages, state.page)) state.page = frontend ? 'home' : 'users';
            state.options = options;
            draw(state);
        },
    };
})();
