// Opt-in browser acceptance against a fresh loopback app with an isolated PEAR_TEST_THEME_PROJECT.
// Set PEAR_THEME_UI to the local base URL and PEAR_THEME_UI_MARKET_PORT to the port configured
// for the server's /marketplace/ fixture. Run directly with node so the local captcha can be entered.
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

function build(work, id, center) {
    const dir = join(work, id);
    execFileSync(cli, ['plugin', 'init', id, '--kind', 'theme'], { cwd: work });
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
    } else {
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

async function catalog(port, work) {
    const id = 'harbor';
    const { zip, image } = build(work, id, true);
    const archive = readFileSync(zip);
    const sha256 = createHash('sha256').update(archive).digest('hex');
    const stem = 'themes/' + id + '-' + sha256;
    const item = {
        api: 1,
        id,
        version: '0.1.0',
        name: '港湾',
        author: 'Pear Admin',
        description: '<b>纯文本</b>',
        file: stem + '.zip',
        preview: stem + '.png',
        sha256,
        size: archive.length,
    };
    const files = new Map([
        ['themes.json', [JSON.stringify({ format: 1, themes: [item] }), 'application/json']],
        [item.file, [archive, 'application/zip']],
        [item.preview, [image, 'image/png']],
    ]);
    const server = createServer((req, res) => {
        const [bytes, mime] = files.get(req.url.slice('/marketplace/'.length)) || [];
        res.writeHead(bytes ? 200 : 404, { 'Content-Type': mime || 'text/plain' });
        res.end(bytes);
    });
    server.listen(port, '127.0.0.1');
    await once(server, 'listening');
    return server;
}

async function login(page, dir) {
    await page.goto(origin);
    if (new URL(page.url()).pathname !== '/system/passport/login') return;
    const prompt = createInterface({ input: process.stdin, output: process.stdout });
    try {
        await page.waitForFunction(() => document.querySelector('#captchaImage')?.naturalWidth);
        await page.screenshot({ path: join(dir, 'login.png') });
        await page.locator('[name=username]').fill(process.env.PEAR_UI_USER || 'admin');
        await page.locator('[name=password]').fill(process.env.PEAR_UI_PASSWORD || '123456');
        const code = await prompt.question('本地测试验证码见 ' + join(dir, 'login.png') + ' 请输入验证码 ');
        await page.locator('[name=captcha]').fill(code.trim());
        await page.locator('button.login').click();
        await page.waitForURL(new URL('/', origin).href);
    } finally {
        prompt.close();
    }
}

test(
    'admin theme installation, isolated preview, live appearance, rollback and removal',
    { skip: !origin },
    async (t) => {
        const { chromium } = await import('../reference/node_modules/playwright-core/index.mjs');
        const port = Number(process.env.PEAR_THEME_UI_MARKET_PORT);
        assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+\/?$/);
        assert.ok(Number.isInteger(port) && port > 1024);
        const work = mkdtempSync(join(tmpdir(), 'pear-ui-'));
        console.log('Browser captures', work);
        const server = await catalog(port, work);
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
        await manager.goto(new URL('/system/theme/', origin).href);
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
        server.close();
        await once(server, 'close');
        await click('market');
        await manager.locator('#retry').waitFor();
        await click('installed');
        await choice('pear').waitFor();
        assert.deepEqual(errors, []);
    },
);
