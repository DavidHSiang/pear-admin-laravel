// Opt-in browser acceptance against a fresh loopback app with an isolated PEAR_TEST_THEME_PROJECT.
// Set PEAR_THEME_UI to the local base URL and PEAR_THEME_UI_MARKET_PORT to the port configured
// for the server's /marketplace/ fixture. Run directly with node so the local captcha can be entered.
// Set only PEAR_THEME_PREVIEW_UI=1 to check the shared CLI/admin renderer offline.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline/promises';
import { test } from 'node:test';

const origin = process.env.PEAR_THEME_UI;
const cli = resolve(process.env.PEAR_ADMIN_CLI || 'tools/target/debug/pear-admin-laravel');

function build(work, id, center, target = 'admin') {
    const dir = join(work, id);
    const args = ['plugin', 'init', id, '--kind', 'theme'];
    if (target !== 'admin') args.push('--target', target);
    execFileSync(cli, args, { cwd: work });
    const json = join(dir, 'theme.json');
    const data = JSON.parse(readFileSync(json));
    if (center) {
        data.login = { layout: 'center' };
        const manifest = join(dir, 'plugin.toml');
        writeFileSync(
            manifest,
            readFileSync(manifest, 'utf8')
                .replace('name = "harbor"', 'name = "港湾"\nauthor = "Pear Admin"')
                .replace('harbor 后台主题', '<b>纯文本</b>'),
        );
    } else if (target === 'admin') {
        copyFileSync(join(dir, 'preview.png'), join(dir, 'assets/banner.png'));
        data.login.image = 'assets/banner.png';
    }
    writeFileSync(json, JSON.stringify(data));
    execFileSync(cli, ['plugin', 'build'], { cwd: dir });
    return {
        zip: join(dir, 'dist', id + '-0.1.0.zip'),
        image: readFileSync(join(dir, 'preview.png')),
    };
}

function catalogItem(files, work, id, target) {
    const legacy = target === 'admin';
    const { zip, image } = build(work, id, legacy, target);
    const archive = readFileSync(zip);
    const sha256 = createHash('sha256').update(archive).digest('hex');
    const stem = 'themes/' + id + '-' + sha256;
    const item = {
        api: 1,
        id,
        version: '0.1.0',
        name: legacy ? '港湾' : id,
        author: legacy ? 'Pear Admin' : '',
        description: legacy ? '<b>纯文本</b>' : id + (target === 'both' ? ' 全站主题' : ' 前台主题'),
        file: stem + '.zip',
        preview: stem + '.png',
        sha256,
        size: archive.length,
    };
    files.set(item.file, [archive, 'application/zip']);
    files.set(item.preview, [image, 'image/png']);
    return { ...item, target };
}

async function catalog(port, work) {
    const files = new Map();
    const item = catalogItem(files, work, 'harbor', 'admin');
    const themes = [item, catalogItem(files, work, 'island', 'frontend'), catalogItem(files, work, 'ridge', 'both')];
    files.set('themes.json', [
        JSON.stringify({ format: 1, themes: [{ ...item, target: undefined }] }),
        'application/json',
    ]);
    const enableScopes = () => files.set('themes-v2.json', [JSON.stringify({ format: 2, themes }), 'application/json']);
    const server = createServer((req, res) => {
        const [bytes, mime] = files.get(req.url.slice('/marketplace/'.length)) || [];
        res.writeHead(bytes ? 200 : 404, { 'Content-Type': mime || 'text/plain' });
        res.end(bytes);
    });
    server.listen(port, '127.0.0.1');
    await once(server, 'listening');
    return { server, enableScopes };
}

async function login(page, dir) {
    let challenge;
    page.on('response', (response) => {
        if (new URL(response.url()).pathname === '/system/passport/getCaptcha') challenge = response;
    });
    await page.goto(new URL('/system/dashboard', origin).href);
    if (new URL(page.url()).pathname !== '/system/passport/login') return;
    const prompt = createInterface({ input: process.stdin, output: process.stdout });
    try {
        await page.waitForFunction(() => document.querySelector('#captchaImage')?.naturalWidth);
        writeFileSync(join(dir, 'login.png'), await challenge.body());
        await page.locator('[name=username]').fill(process.env.PEAR_UI_USER || 'admin');
        await page.locator('[name=password]').fill(process.env.PEAR_UI_PASSWORD || '123456');
        const code = await prompt.question('本地测试验证码见 ' + join(dir, 'login.png') + ' 请输入验证码 ');
        await page.locator('[name=captcha]').fill(code.trim());
        const [response] = await Promise.all([
            page.waitForResponse(
                (res) => res.request().method() === 'POST' && new URL(res.url()).pathname === '/system/passport/login',
            ),
            page.locator('button.login').click(),
        ]);
        const result = await response.json();
        assert.equal(result.success, true, result.msg);
        await page.waitForURL((url) => url.pathname === '/' || url.pathname === '/system/dashboard');
    } finally {
        prompt.close();
    }
}

async function checkSnapshotRequests(page, path, side) {
    const front = side === 'frontend';
    const base = front ? '/frontend/theme/current' : '/system/theme/current';
    const requests = [];
    const record = (response) => {
        const route = new URL(response.url()).pathname;
        if (/^\/(system|frontend)\/theme\/current\.(js|json)$/.test(route)) {
            requests.push([route, response.request().resourceType(), response.status()]);
        }
    };
    page.on('response', record);
    await page.goto(new URL(path, origin).href);
    const initial = requests.splice(0);
    assert.deepEqual(initial, [[base + '.js', 'script', 200]]);
    await page.evaluate((front) => (front ? window.PearFrontend : window.PearTheme).refresh(), front);
    page.off('response', record);
    assert.deepEqual(requests, [front ? [base + '.js', 'script', 200] : [base + '.json', 'fetch', 200]]);
    const query = await page.request.get(new URL(base + '.json', origin).href);
    assert.equal(query.status(), 200);
    const live = await page.evaluate(
        (front) => (front ? window.PearFrontendSnapshot : window.PearThemeSnapshot),
        front,
    );
    assert.deepEqual(await query.json(), live);
    console.log(side, { initial, refresh: requests, query: [base + '.json', query.status()] });
}

test(
    'isolated preview follows the selected scope, page and viewport',
    { skip: !origin && !process.env.PEAR_THEME_PREVIEW_UI },
    async (t) => {
        const { chromium } = await import('../reference/node_modules/playwright-core/index.mjs');
        const browser = await chromium.launch({ chromiumSandbox: true });
        t.after(() => browser.close());
        const page = await browser.newPage({ viewport: { width: 960, height: 760 }, offline: true });
        const requests = [];
        page.on('request', (req) => requests.push(req.url()));
        await page.setContent('<main></main>');
        await page.addScriptTag({ path: resolve('tools/cargo/plugins/theme-preview.js') });
        const render = (target, settings = {}) =>
            page.evaluate(
                ({ target, settings }) => {
                    window.PearThemePreview.render(document.querySelector('main'), {
                        theme: {
                            dark: { primary: '#99CCFF' },
                            frontend: { dark: { primary: '#FFCC99' } },
                        },
                        name: '<i>示例项目</i>',
                        mode: 'dark',
                        target,
                        settings,
                    });
                },
                { target, settings },
            );
        const sample = page.locator('.sample');
        const color = () => sample.evaluate((el) => getComputedStyle(el).getPropertyValue('--primary'));
        const fits = () => sample.evaluate((el) => el.scrollWidth <= el.clientWidth);
        await render(undefined);
        assert.equal(await color(), '#99CCFF');
        assert.equal(await page.locator('table').evaluate((el) => getComputedStyle(el).color), 'rgb(242, 244, 250)');
        await page.locator('[data-page="login"]').click();
        await render('frontend', { homepage: 'split', listing: 'magazine', detail: 'aside', radius: 24 });
        assert.equal(await color(), '#FFCC99');
        assert.equal(await page.locator('.site .title').textContent(), '<i>示例项目</i>');
        assert.equal(await page.locator('.login').isHidden(), true);
        assert.equal(await page.locator('.site .banner').isVisible(), true);
        assert.equal(await page.locator('[data-page]:visible').count(), 3);
        assert.equal(await sample.evaluate((el) => getComputedStyle(el).getPropertyValue('--radius')), '24px');
        for (const width of [960, 390, 320]) {
            await page.setViewportSize({ width, height: 760 });
            for (const view of ['home', 'list', 'detail']) {
                await page.locator('[data-page="' + view + '"]').click();
                assert.ok(await fits(), view + ' at ' + width);
                assert.equal(await page.locator('.article').isVisible(), view === 'detail');
                assert.equal(await page.locator('.stories').isVisible(), view !== 'detail');
            }
        }
        await render('frontend', { footer: 'hidden' });
        assert.equal(await page.locator('.site footer').isHidden(), true);
        await render('admin');
        assert.equal(await page.locator('.site').isHidden(), true);
        assert.equal(await page.locator('.shell').isVisible(), true);
        assert.equal(await color(), '#99CCFF');
        assert.deepEqual(requests, []);
    },
);

test(
    'theme manager distinguishes temporary appearance from protected selections',
    {
        skip: !origin && !process.env.PEAR_THEME_PREVIEW_UI,
    },
    async (t) => {
        const { chromium } = await import('../reference/node_modules/playwright-core/index.mjs');
        const browser = await chromium.launch({ chromiumSandbox: true });
        t.after(() => browser.close());
        const page = await browser.newPage({ viewport: { width: 1280, height: 840 } });
        page.setDefaultTimeout(4000);
        const selected = { id: 'ridge', version: '1.0.0', settings: { mode: 'dark' } };
        const previous = { id: 'old', version: '0.9.0', settings: {} };
        const state = {
            revision: 3,
            permissions: ['apply', 'remove', 'preview'],
            items: [
                { ...selected, name: '山岭 <b>测试</b>', target: 'both', theme: {} },
                { ...previous, name: '旧版', target: 'both', theme: {} },
            ],
            active: selected,
            previous,
            fault: null,
            frontend: {
                enabled: true,
                active: selected,
                previous,
                fault: '前台已强制保持原样。取消强制设置并重启后可恢复。',
            },
        };
        const html = readFileSync('resources/views/system/theme/main.html', 'utf8')
            .replace("{% include 'system.common.header' %}", '<meta name="csrf-token" content="test">')
            .replace(/{%[^%]+%}/g, '');
        await page.addInitScript(() => {
            window.PearTheme = { refresh: async () => {} };
        });
        await page.route('**/*', (route) => {
            const path = new URL(route.request().url()).pathname;
            if (path === '/system/theme/')
                return route.fulfill({ contentType: 'text/html; charset=utf-8', body: html });
            if (path === '/system/theme/list') return route.fulfill({ json: state });
            if (path === '/system/theme/apply') {
                assert.equal(route.request().postDataJSON().target, 'both');
                return route.fulfill({ json: state });
            }
            if (path === '/system/theme/preview.js')
                return route.fulfill({ path: resolve('tools/cargo/plugins/theme-preview.js') });
            if (path.startsWith('/static/system/admin/')) return route.fulfill({ path: resolve('public' + path) });
            return route.abort();
        });
        const click = (id) => page.locator('#' + id).click();
        const text = (id) => page.locator('#' + id).textContent();
        const selectedCard = page.locator('.choice[data-id=ridge]');
        const fault = page.getByRole('alert');
        const checkWidth = async () => {
            assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
            assert.ok(await fault.evaluate((el) => el.scrollWidth <= el.clientWidth));
            await page.locator('#rollback').click({ trial: true });
        };
        await page.goto('http://127.0.0.1:43187/system/theme/');
        await selectedCard.waitFor();
        assert.match(await text('byline'), /前台已配置/);
        assert.match(await selectedCard.textContent(), /使用中/);
        await page.locator('#radius').fill('6');
        await click('applyBoth');
        await Promise.all([page.waitForResponse('**/system/theme/apply'), click('agree')]);
        await page.locator('main:not([inert])').waitFor();
        assert.match(await text('message'), /前台.*保持原样/);
        assert.doesNotMatch(await text('message'), /全站已应用/);
        await click('frontend');
        assert.equal(await text('current'), '前台 · 保持原样（临时）');
        assert.match(await fault.textContent(), /山岭 <b>测试<\/b> v1\.0\.0/);
        assert.equal(await fault.locator('b').count(), 0);
        assert.match(await fault.textContent(), /强制/);
        assert.match(await selectedCard.textContent(), /已配置/);
        assert.doesNotMatch(await text('hint'), /当前主题/);
        assert.ok(await page.locator('#remove').isHidden());
        await checkWidth();
        await page.setViewportSize({ width: 390, height: 844 });
        await checkWidth();
        await page.locator('.choice[data-id=old]').click();
        assert.ok(await page.locator('#remove').isHidden());
        assert.ok(await page.locator('#forgetRollback').isVisible());

        state.frontend.fault = null;
        state.fault = '后台主题资源损坏，已临时使用梨青。请重新安装原始主题包或回退。';
        await page.reload();
        await fault.waitFor();
        assert.equal(await text('current'), '后台 · 梨青（临时）');
        assert.match(await fault.textContent(), /资源损坏/);
        assert.match(await selectedCard.textContent(), /已配置/);
        await checkWidth();
        await click('frontend');
        assert.match(await text('byline'), /后台已配置/);
        assert.match(await selectedCard.textContent(), /使用中/);
        assert.equal(await text('current'), '前台 · 山岭 <b>测试</b> v1.0.0');
        assert.ok(await fault.isHidden());

        // Only the other side references these versions. A fault must not unprotect either one.
        const builtin = { id: 'pear', version: '1.0.0', settings: {} };
        state.items.push({ ...builtin, name: '梨青', target: 'both', theme: {} });
        state.frontend = { enabled: false, active: builtin, previous: null, fault: null };
        await page.reload();
        await fault.waitFor();
        await click('frontend');
        assert.equal(await text('current'), '前台 · 保持原样');
        assert.doesNotMatch(await page.locator('.choice[data-id=pear]').textContent(), /使用中/);
        await selectedCard.click();
        assert.match(await text('byline'), /后台已配置/);
        assert.ok(await page.locator('#remove').isHidden());
        await page.locator('.choice[data-id=old]').click();
        assert.match(await text('byline'), /后台上一版/);
        assert.ok(await page.locator('#remove').isHidden());
        assert.ok(await page.locator('#forgetRollback').isHidden());
        state.fault = null;
        state.previous = null;
        await page.reload();
        await selectedCard.waitFor();
        assert.ok(await fault.isHidden());
        assert.match(await selectedCard.textContent(), /使用中/);
        assert.equal(await text('current'), '后台 · 山岭 <b>测试</b> v1.0.0');
        await click('frontend');
        await page.locator('.choice[data-id=old]').click();
        assert.ok(await page.locator('#remove').isVisible());
    },
);

test(
    'admin, frontend and whole-site installation, isolated previews, activation, rollback and removal',
    { skip: !origin },
    async (t) => {
        const { chromium } = await import('../reference/node_modules/playwright-core/index.mjs');
        const port = Number(process.env.PEAR_THEME_UI_MARKET_PORT);
        assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+\/?$/);
        assert.ok(Number.isInteger(port) && port > 1024);
        const work = mkdtempSync(join(tmpdir(), 'pear-ui-'));
        console.log('Browser captures', work);
        const { server, enableScopes } = await catalog(port, work);
        t.after(() => {
            if (server.listening) server.close();
        });
        const { zip } = build(work, 'sea', false);
        const browser = await chromium.launch({ chromiumSandbox: true });
        let manager;
        t.after(async () => {
            if (manager && !manager.isClosed()) {
                console.log(
                    'Status',
                    await manager
                        .locator('#notice')
                        .textContent({ timeout: 500 })
                        .catch(() => ''),
                );
                await manager.screenshot({ path: join(work, 'final.png'), fullPage: true });
            }
            await browser.close();
        });
        const state = process.env.PEAR_THEME_UI_STATE;
        const context = await browser.newContext({
            viewport: { width: 1440, height: 920 },
            storageState: state && existsSync(state) ? state : undefined,
        });
        context.setDefaultTimeout(10000);
        const errors = [];
        context.on('page', (page) => {
            page.on('pageerror', (error) => errors.push(error.message));
            page.on('response', (response) => {
                if (response.status() >= 400) console.log(response.status(), new URL(response.url()).pathname);
            });
        });
        const shell = await context.newPage();
        await login(shell, work);
        if (state) writeFileSync(state, JSON.stringify(await context.storageState()), { mode: 0o600 });
        const screenshot = (page, key) => page.screenshot({ path: join(work, key + '.png'), fullPage: true });
        const waitTheme = (page, id) =>
            page.waitForFunction((key) => document.documentElement.dataset.pearTheme === key, id);
        await shell.locator('#side [menu-url="/system/theme/"]').waitFor({ state: 'attached' });
        await shell.locator('#echarts-records').waitFor();
        await screenshot(shell, 'home');
        const legacy = await browser.newContext({ storageState: { cookies: await context.cookies(), origins: [] } });
        await legacy.addInitScript(() => {
            if (!localStorage.getItem('legacyFixture')) {
                localStorage.setItem('theme-color', '3');
                localStorage.setItem('theme-color-color', '#1E9FFF');
                localStorage.setItem('dark', 'true');
                localStorage.setItem('legacyFixture', 'done');
            }
        });
        const old = await legacy.newPage();
        await old.goto(new URL('/system/user/', origin).href);
        await old.locator('html[data-pear-theme=pear][data-pear-mode=dark]').waitFor();
        assert.equal(await old.evaluate(() => window.PearTheme.preferences.getItem('theme-color')), '3');
        const users = await context.newPage();
        manager = await context.newPage();
        await users.goto(new URL('/system/user/', origin).href);
        const unsaved = users.locator('input[name=realname]').first();
        await unsaved.fill('保留草稿');
        await users.locator('button[lay-event=add]').click();
        const popup = users.frameLocator('iframe[src*="/system/user/add"]');
        await popup.locator('[name=username]').fill('draft-admin');
        const previewRequests = [];
        manager.on('request', (request) => {
            if (request.url().includes('/system/passport/')) previewRequests.push(request.url());
        });
        await checkSnapshotRequests(manager, '/system/theme/', 'admin');
        const choice = (id) => manager.locator('.choice[data-id="' + id + '"]');
        const click = (id) => manager.locator('#' + id).click();
        const accept = async (id) => {
            await click(id);
            await click('agree');
        };
        await choice('pear').waitFor();
        assert.equal(await choice('pear').getAttribute('aria-pressed'), 'true');
        await manager.locator('#file').setInputFiles(zip);
        await click('agree');
        await choice('sea').waitFor();
        await choice('sea').click();
        await manager.locator('#navigation').selectOption('top');
        await manager.locator('#mode').selectOption('dark');
        await manager.locator('#density').selectOption('compact');
        await manager.locator('#radius').fill('10');
        const preview = manager.locator('#preview');
        for (const view of ['login', 'dialog', 'dashboard', 'users']) {
            await preview.locator('[data-page="' + view + '"]').click();
        }
        await screenshot(manager, 'preview');
        assert.deepEqual(previewRequests, []);
        await waitTheme(shell, 'pear');
        await waitTheme(users, 'pear');
        await click('apply');
        await manager.locator('#confirm [value=cancel]').click();
        await waitTheme(shell, 'pear');
        await accept('apply');
        await waitTheme(shell, 'sea');
        await waitTheme(users, 'sea');
        assert.equal(await unsaved.inputValue(), '保留草稿');
        await popup.locator('html[data-pear-theme=sea]').waitFor();
        assert.equal(await popup.locator('[name=username]').inputValue(), 'draft-admin');
        await old.reload();
        assert.equal(await old.evaluate(() => window.PearTheme.preferences.getItem('theme-color')), null);
        assert.equal(await old.evaluate(() => document.documentElement.dataset.pearNavigation), 'top');
        await legacy.close();
        assert.equal(await users.locator('html').getAttribute('data-pear-mode'), 'dark');
        await users.waitForFunction(
            () => getComputedStyle(document.querySelector('.layui-input')).color === 'rgb(242, 244, 250)',
        );
        await screenshot(users, 'popup-dark');
        await users.locator('.layui-layer-close').first().click();
        await users.locator('.layui-layer-iframe').waitFor({ state: 'detached' });
        await screenshot(users, 'users-dark');
        await shell.bringToFront();
        await shell.locator('.pear-top-menu > details > summary').first().focus();
        await shell.keyboard.press('ArrowDown');
        const leaf = shell.locator('.pear-top-menu button').filter({ hasText: '主题管理' });
        await leaf.waitFor();
        await leaf.focus();
        await shell.keyboard.press('Enter');
        const embedded = shell.frameLocator('iframe[src*="/system/theme/"]');
        await embedded.locator('#preview').waitFor();
        await screenshot(shell, 'top');
        await shell.locator('#pear-appearance summary').click();
        await shell.locator('#pear-appearance button[value=light]').click();
        await embedded.locator('html[data-pear-mode=light]').waitFor();
        await screenshot(shell, 'light');
        await shell.setViewportSize({ width: 390, height: 844 });
        await shell.locator('body.pear-mini').waitFor();
        await shell.locator('.pear-collapsed-pe a').click();
        await shell.locator('body:not(.pear-mini)').waitFor();
        await screenshot(shell, 'mobile-menu');
        await shell.keyboard.press('Escape');
        await shell.locator('body.pear-mini').waitFor();
        await manager.setViewportSize({ width: 390, height: 844 });
        await screenshot(manager, 'mobile-manager');
        assert.ok(await manager.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
        const guest = await browser.newPage({ viewport: { width: 1280, height: 820 } });
        await guest.goto(origin);
        await guest.locator('.login-bg-img[src*="/system/theme/image/"]').waitFor();
        await guest.waitForFunction(() => document.querySelector('#captchaImage')?.naturalWidth);
        await screenshot(guest, 'login-themed');
        await accept('rollback');
        await waitTheme(users, 'pear');
        await choice('sea').click();
        assert.equal(await manager.locator('#remove').isVisible(), true);
        await click('market');
        await choice('harbor').waitFor();
        assert.equal(await manager.locator('#description').textContent(), '<b>纯文本</b>');
        assert.equal(await manager.locator('#editor').isHidden(), true);
        await accept('install');
        await manager.locator('#editor').waitFor();
        await accept('apply');
        await waitTheme(users, 'harbor');
        await guest.reload();
        await guest.locator('html[data-pear-login="center"] .login-form').waitFor();
        await guest.waitForFunction(() => document.querySelector('#captchaImage')?.naturalWidth);
        await screenshot(guest, 'login-center');
        assert.equal(await manager.locator('#remove').isHidden(), true);
        await choice('sea').click();
        await click('remove');
        await manager.locator('#purge').check();
        await click('agree');
        await click('agree');
        await choice('sea').waitFor({ state: 'detached' });
        await choice('pear').click();
        await accept('apply');
        await waitTheme(shell, 'pear');
        await choice('harbor').click();
        assert.equal(await manager.locator('#remove').isHidden(), true);
        const forgetRequests = [];
        manager.on('request', (request) => {
            if (request.url().endsWith('/system/theme/forget-rollback')) forgetRequests.push(request);
        });
        await click('forgetRollback');
        await manager.locator('#confirm [value=cancel]').click();
        assert.equal(await manager.locator('#rollback').isVisible(), true);
        assert.equal(forgetRequests.length, 0);
        await accept('forgetRollback');
        await manager.locator('#remove').waitFor();
        assert.equal(forgetRequests.length, 1);
        assert.equal(forgetRequests[0].method(), 'POST');
        assert.deepEqual(Object.keys(forgetRequests[0].postDataJSON()), ['revision']);
        assert.equal(await manager.locator('#rollback').isHidden(), true);
        assert.equal(await choice('harbor').getAttribute('aria-pressed'), 'true');
        await accept('remove');
        await choice('harbor').waitFor({ state: 'detached' });
        await waitTheme(shell, 'pear');
        assert.equal(await unsaved.inputValue(), '保留草稿');
        await embedded.locator('#retry').waitFor();
        enableScopes();
        await manager.setViewportSize({ width: 1440, height: 920 });
        const submit = async (button, path = button) => {
            const [response] = await Promise.all([
                manager.waitForResponse((res) => res.url().endsWith('/system/theme/' + path)),
                accept(button),
            ]);
            const state = await response.json();
            assert.ok(response.ok(), state.msg);
            await manager.locator('main:not([inert])').waitFor();
            return state;
        };
        const filter = async (target, expected) => {
            await manager.locator('#marketFilter').selectOption(target);
            assert.deepEqual(
                await manager.locator('.choice').evaluateAll((cards) => cards.map((card) => card.dataset.id)),
                expected,
            );
        };
        await click('market');
        await filter('all', ['harbor', 'island', 'ridge']);
        await screenshot(manager, 'market-scopes');
        await filter('admin', ['harbor']);
        await filter('both', ['ridge']);
        await filter('frontend', ['island']);
        await submit('install');
        assert.equal(await manager.locator('#frontend').getAttribute('aria-pressed'), 'true');
        assert.match(await manager.locator('#current').textContent(), /保持原样/);
        assert.equal(await manager.locator('#restoreFrontend').isHidden(), true);
        assert.equal(await manager.locator('#applyBoth').isHidden(), true);
        assert.equal(await manager.locator('#rollback').isHidden(), true);
        const choose = (field, value) => manager.locator('#' + field).selectOption(value);
        await choose('navigation', 'center');
        await choose('mode', 'dark');
        await choose('homepage', 'split');
        await choose('listing', 'magazine');
        await choose('detail', 'aside');
        await choose('footer', 'hidden');
        await manager.locator('#allowPersonal').uncheck();
        await manager.locator('#width').fill('1240');
        await manager.locator('#radius').fill('24');
        assert.equal(await preview.locator('.article').isVisible(), true);
        assert.equal(await preview.locator('.site footer').isHidden(), true);
        await preview.locator('[data-page=home]').click();
        await screenshot(manager, 'frontend-preview');
        await manager.setViewportSize({ width: 390, height: 844 });
        await screenshot(manager, 'frontend-mobile');
        assert.ok(await manager.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
        await manager.setViewportSize({ width: 1440, height: 920 });
        const front = await submit('apply');
        assert.equal(front.active.id, 'pear');
        assert.equal(front.frontend.active.id, 'island');
        assert.deepEqual(front.frontend.active.settings, {
            navigation: 'center',
            mode: 'dark',
            homepage: 'split',
            listing: 'magazine',
            detail: 'aside',
            footer: 'hidden',
            allowPersonal: false,
            width: 1240,
            radius: 24,
        });
        await waitTheme(users, 'pear');
        await guest.goto(origin);
        await waitTheme(guest, 'island');
        assert.equal(await guest.locator('html').getAttribute('data-pear-mode'), 'dark');
        assert.equal(await guest.locator('html').getAttribute('data-pear-homepage'), 'split');
        assert.equal(await guest.locator('html').getAttribute('data-pear-listing'), 'magazine');
        assert.equal(await guest.locator('html').getAttribute('data-pear-detail'), 'aside');
        assert.equal(await guest.locator('[data-pear-mode-toggle]').isVisible(), false);
        assert.equal(await guest.locator('[data-pear-slot=footer]').isVisible(), false);
        assert.equal(
            await guest.locator('html').evaluate((el) => getComputedStyle(el).getPropertyValue('--pear-width')),
            '1240px',
        );
        assert.equal(await guest.evaluate(() => 'PearThemeSnapshot' in window), false);
        assert.equal(await users.evaluate(() => 'PearFrontendSnapshot' in window), false);
        await screenshot(guest, 'frontend-live');
        const account = await context.newPage();
        await checkSnapshotRequests(account, '/account', 'frontend');
        await waitTheme(account, 'island');
        assert.equal(await account.locator('html').getAttribute('data-pear-mode'), 'dark');
        await screenshot(account, 'frontend-account');
        await click('installed');
        assert.equal(await choice('island').count(), 0);
        assert.equal(await manager.locator('#rollback').isHidden(), true);
        await click('market');
        await filter('both', ['ridge']);
        await submit('install');
        await choose('navigation', 'side-dark');
        await manager.locator('#radius').fill('6');
        await click('frontend');
        assert.equal(await choice('ridge').getAttribute('aria-pressed'), 'true');
        await choose('detail', 'wide');
        await manager.locator('#radius').fill('20');
        await click('installed');
        assert.equal(await manager.locator('#radius').inputValue(), '6');
        await click('applyBoth');
        assert.match(await manager.locator('#details').textContent(), /后台.*ridge.*\n前台.*ridge/);
        await screenshot(manager, 'whole-site');
        await manager.locator('#confirm [value=cancel]').click();
        await waitTheme(users, 'pear');
        const both = await submit('applyBoth', 'apply');
        assert.equal(both.active.id, 'ridge');
        assert.equal(both.frontend.active.id, 'ridge');
        assert.deepEqual(both.active.settings, { navigation: 'side-dark', radius: 6 });
        assert.deepEqual(both.frontend.active.settings, { detail: 'wide', radius: 20 });
        assert.equal(both.previous.id, 'pear');
        assert.equal(both.frontend.previous.id, 'island');
        await waitTheme(users, 'ridge');
        await waitTheme(account, 'ridge');
        await guest.reload();
        await waitTheme(guest, 'ridge');
        await guest.locator('[data-pear-mode-toggle]').click();
        assert.equal(await guest.locator('html').getAttribute('data-pear-mode'), 'dark');
        assert.equal(await users.locator('html').getAttribute('data-pear-mode'), 'light');
        const restored = await submit('rollback');
        assert.equal(restored.active.id, 'pear');
        assert.equal(restored.frontend.active.id, 'ridge');
        await choice('ridge').click();
        assert.equal(await manager.locator('#remove').isHidden(), true);
        await click('frontend');
        const restoredFront = await submit('rollback');
        assert.deepEqual(restoredFront.frontend.active, front.frontend.active);
        assert.equal(await manager.locator('#radius').inputValue(), '24');
        await choice('ridge').click();
        assert.equal(await manager.locator('#remove').isVisible(), true);
        const single = await submit('apply');
        assert.equal(single.frontend.active.id, 'ridge');
        assert.equal(single.active.id, 'pear');
        await choice('island').click();
        const forgotten = await submit('forgetRollback', 'forget-rollback');
        assert.equal(forgotten.frontend.previous, null);
        assert.equal(await manager.locator('#remove').isVisible(), true);
        await submit('remove');
        await choice('pear').click();
        const builtIn = await submit('apply');
        assert.deepEqual(builtIn.frontend.active.settings, { mode: 'light' });
        await guest.reload();
        await waitTheme(guest, 'pear');
        await click('installed');
        await choice('ridge').click();
        assert.equal(await manager.locator('#remove').isHidden(), true);
        await click('frontend');
        await submit('forgetRollback', 'forget-rollback');
        await submit('remove');
        const reset = await submit('restoreFrontend', 'apply');
        assert.deepEqual(reset.frontend.active.settings, {});
        assert.equal(await manager.locator('#message').textContent(), '已恢复前台原页');
        assert.match(await manager.locator('#current').textContent(), /保持原样/);
        await account.waitForFunction(() => !document.documentElement.hasAttribute('data-pear-theme'));
        await screenshot(manager, 'frontend-reset');
        await guest.goto(origin);
        assert.equal(new URL(guest.url()).pathname, '/system/passport/login');
        await submit('rollback');
        assert.equal(await manager.locator('#restoreFrontend').isVisible(), true);
        await submit('restoreFrontend', 'apply');
        await submit('forgetRollback', 'forget-rollback');
        await waitTheme(users, 'pear');
        assert.equal(await unsaved.inputValue(), '保留草稿');
        assert.deepEqual(previewRequests, []);
        server.close();
        await once(server, 'close');
        await click('market');
        await manager.locator('#retry').waitFor();
        await click('installed');
        await choice('pear').waitFor();
        assert.deepEqual(errors, []);
    },
);
