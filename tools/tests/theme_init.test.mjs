// PEAR_THEME_INIT=1 node --test tools/tests/theme_init.test.mjs
// Requires a checkout build, Chrome and the project's cached Cargo dependencies.
// The browser submits the actual three-step wizard. Only the public catalog is simulated.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { homedir, tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';

const cli = resolve(process.env.PEAR_ADMIN_CLI || 'tools/target/debug/pear-admin-laravel');
const shots = process.env.PEAR_THEME_INIT_SHOTS;

function run(cwd, args, env) {
    return execFileSync(cli, args, { cwd, env, timeout: 30000, encoding: 'utf8' });
}

function theme(work, env, id, name, target = 'admin') {
    const folder = join(work, id);
    run(work, ['plugin', 'init', id, '--kind', 'theme', '--target', target], env);
    const path = join(folder, 'plugin.toml');
    writeFileSync(
        path,
        readFileSync(path, 'utf8').replace('name = "' + id + '"', 'name = "' + name + '"\nauthor = "Pear Admin"'),
    );
    run(folder, ['plugin', 'build'], env);
    const bytes = readFileSync(join(folder, 'dist', id + '-0.1.0.zip'));
    const sha256 = createHash('sha256').update(bytes).digest('hex');
    const stem = 'themes/' + id + '-' + sha256;
    return {
        entry: {
            id,
            name,
            target,
            description: id + ' ' + { admin: '后台', frontend: '前台', both: '全站' }[target] + '主题',
            author: 'Pear Admin',
            version: '0.1.0',
            api: 1,
            size: bytes.length,
            sha256,
            file: stem + '.zip',
            preview: stem + '.png',
        },
        bytes,
        preview: readFileSync(join(folder, 'preview.png')),
    };
}

async function market(themes) {
    const requests = [];
    let state = 'ok';
    const server = createServer((req, res) => {
        const file = req.url.slice('/marketplace/'.length);
        requests.push({ url: req.url, referer: req.headers.referer });
        const reply = (type, data) =>
            res.writeHead(200, { 'content-type': type, 'cache-control': 'no-store' }).end(data);
        if (req.method !== 'GET' || !req.url.startsWith('/marketplace/')) return res.writeHead(403).end();
        if (file === 'catalog.json') return reply('application/json', JSON.stringify({ format: 1, plugins: [] }));
        if (file === 'themes-v2.json') {
            if (state === 'offline') return res.writeHead(503).end();
            if (state === 'split' || state === 'site')
                return reply('application/json', JSON.stringify({ format: 2, themes: themes.map((t) => t.entry) }));
            return res.writeHead(404).end();
        }
        if (file === 'themes.json') {
            const legacy = themes
                .filter((t) => t.entry.target === 'admin')
                .map((t) => ({ ...t.entry, target: undefined }));
            return reply('application/json', JSON.stringify({ format: 1, themes: legacy }));
        }
        for (const t of themes) {
            if (file === t.entry.preview) return reply('image/png', t.preview);
            if (file === t.entry.file)
                return reply('application/zip', state === 'corrupt' ? Buffer.alloc(t.bytes.length) : t.bytes);
        }
        res.writeHead(404).end();
    });
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    return {
        url: 'http://127.0.0.1:' + server.address().port + '/marketplace/index.html',
        requests,
        mode(value) {
            state = value;
            requests.length = 0;
        },
        close: () => server[Symbol.asyncDispose](),
    };
}

async function capture(page, label) {
    if (shots) await page.screenshot({ path: join(shots, label + '.png'), fullPage: true });
    const overflow = await page.evaluate(() => {
        const root = document.documentElement;
        const el = document.querySelector('.theme-field');
        return { viewport: root.clientWidth, content: root.scrollWidth, theme: el.clientWidth, inside: el.scrollWidth };
    });
    assert.ok(
        overflow.content <= overflow.viewport + 1 && overflow.inside <= overflow.theme + 1,
        label + ' horizontal overflow ' + JSON.stringify(overflow),
    );
    if (label === 'desktop') {
        const top = await page
            .locator('#themeOptions button > :first-child')
            .evaluateAll((items) => items.map((item) => item.getBoundingClientRect().top));
        assert.equal(top.length, 3);
        assert.ok(Math.max(...top) - Math.min(...top) <= 1, 'Theme previews are misaligned');
    }
}

async function wizard({ browser, work, env, fixture, selection, front }, name, width) {
    fixture.mode(name);
    const target = join(work, name);
    const page = await browser.newPage({ locale: 'zh-CN', viewport: { width, height: 850 } });
    page.setDefaultTimeout(12000);
    const failures = [];
    page.on('pageerror', (e) => failures.push(e.message));
    const marketArgs = name === 'disabled' ? ['--no-marketplace'] : ['--marketplace-url', fixture.url];
    const child = spawn(cli, ['init', name, '--no-open', ...marketArgs], {
        cwd: work,
        env,
        stdio: ['ignore', 'pipe', 'pipe'],
    });
    const done = once(child, 'close');
    let log = '';
    child.stdout.on('data', (chunk) => (log += chunk));
    child.stderr.on('data', (chunk) => (log += chunk));
    const element = (id) => page.locator('#' + id);
    const submit = async () => {
        await element('submit').click();
        await element('error').or(element('done')).filter({ visible: true }).waitFor({ timeout: 75000 });
    };
    try {
        let url;
        for (let i = 0; i < 200 && !url && child.exitCode === null; i++) {
            await delay(100);
            url = log.match(/http:\/\/127\.0\.0\.1:\d+\/[a-zA-Z0-9_-]+\//)?.[0];
        }
        assert.ok(url, log);
        await page.goto(url);
        assert.equal(await element('name').inputValue(), name);
        await element('displayName').fill('Pear Demo');
        await element('driver').selectOption('sqlite');
        await element('submit').click();
        const pass = randomBytes(18).toString('hex') + 'Aa1!';
        await element('adminUsername').fill('theme_owner');
        await element('adminPassword').fill(pass);
        await element('adminConfirmPassword').fill(pass);
        await element('submit').click();
        await element('modules').waitFor();
        const requestPaths = () => fixture.requests.map((req) => req.url);
        assert.deepEqual(requestPaths(), name === 'disabled' ? [] : ['/marketplace/catalog.json']);
        assert.match(await element('themeName').innerText(), /梨青/);
        if (name === 'disabled') {
            assert.equal(await element('browseThemes').isVisible(), false);
        } else if (name !== 'builtin') {
            await element('browseThemes').click();
            if (name === 'offline') {
                await element('themeStatus').filter({ hasText: '暂不可用' }).waitFor();
                assert.match(await element('themeStatus').innerText(), /梨青/);
                await capture(page, name);
            } else {
                const choices = page.locator('#themeOptions button');
                const switchTab = (target) => page.locator('#themeTargets [data-target="' + target + '"]').click();
                if (name === 'site') await switchTab('both');
                const chosen = choices.filter({ hasText: selection.name });
                await chosen.waitFor();
                assert.equal(await choices.count(), name === 'site' ? 2 : name === 'split' ? 4 : 3);
                assert.equal(await choices.first().getAttribute('aria-pressed'), 'true');
                await chosen.scrollIntoViewIfNeeded();
                await page.waitForFunction(() =>
                    Array.from(document.querySelectorAll('#themeOptions img')).every((img) => img.naturalWidth > 0),
                );
                await chosen.click();
                assert.equal(await chosen.getAttribute('aria-pressed'), 'true');
                assert.equal(await choices.first().getAttribute('aria-pressed'), 'false');
                assert.ok((await element('themeName').innerText()).includes(selection.name));
                if (name === 'split') {
                    await switchTab('frontend');
                    assert.equal(await choices.filter({ hasText: selection.name }).count(), 0);
                    await choices.filter({ hasText: front.name }).click();
                    assert.ok((await element('themeName').innerText()).includes(front.name));
                    await switchTab('admin');
                    assert.equal(await chosen.getAttribute('aria-pressed'), 'true');
                }
                await capture(page, name);
                await element('browseThemes').click();
                await element('back').click();
                await element('submit').click();
                await element('modules').waitFor();
                assert.ok((await element('themeName').innerText()).includes(selection.name));
                assert.equal(requestPaths().filter((url) => url.endsWith('themes-v2.json')).length, 1);
                assert.equal(
                    requestPaths().filter((url) => url.endsWith('themes.json')).length,
                    ['site', 'split'].includes(name) ? 0 : 1,
                );
                assert.equal(
                    requestPaths().some((url) => url.endsWith('.zip')),
                    false,
                );
                if (name === 'corrupt') {
                    await submit();
                    assert.match(await element('error').innerText(), /SHA-256/);
                    assert.equal(existsSync(target), false);
                    await element('browseThemes').click();
                    await choices.first().click();
                }
            }
        }
        await submit();
        assert.equal(await element('error').isVisible(), false, await element('error').innerText());
        assert.equal(await element('done').isVisible(), true);
        assert.match(await element('commands').innerText(), /pear-admin-laravel start/);
        assert.equal((await done)[0], 0, log);
        const result = JSON.parse(run(target, ['theme', 'list', '--json'], env));
        const selected = ['desktop', 'mobile', 'site', 'split'].includes(name);
        assert.equal(result.active.id, selected ? selection.id : 'pear');
        assert.equal(result.frontend.active.id, name === 'site' ? selection.id : name === 'split' ? front.id : 'pear');
        assert.equal(result.frontend.fault, null);
        assert.equal(result.items.length, name === 'split' ? 3 : selected ? 2 : 1);
        assert.equal(result.fault, null);
        if (selected) {
            const active = result.items.find((item) => item.id === selection.id);
            assert.equal(active.digest, selection.sha256);
            assert.equal(active.source, 'marketplace');
        }
        const downloads = requestPaths().filter((path) => path.endsWith('.zip'));
        const expected = selected || name === 'corrupt' ? ['/marketplace/' + selection.file] : [];
        if (name === 'split') expected.push('/marketplace/' + front.file);
        assert.deepEqual(downloads, expected);
        if (name === 'builtin') assert.deepEqual(requestPaths(), ['/marketplace/catalog.json']);
        if (name === 'disabled') assert.deepEqual(requestPaths(), []);
        assert.ok(
            fixture.requests.every((r) => !r.referer),
            'Wizard token leaked in a referrer',
        );
        assert.deepEqual(failures, []);
    } finally {
        if (child.exitCode === null && child.signalCode === null) child.kill('SIGINT');
        await done;
        await page.close();
        rmSync(target, { recursive: true, force: true });
    }
}

test(
    'init wizard creates a themed project and recovers locally when the theme market fails',
    { skip: process.env.PEAR_THEME_INIT !== '1', timeout: 240000 },
    async (t) => {
        const { chromium } = await import('../reference/node_modules/playwright-core/index.mjs');
        const work = mkdtempSync(join(tmpdir(), 'pear-theme-init-'));
        t.after(() => rmSync(work, { recursive: true, force: true }));
        const env = {
            HOME: work,
            TMPDIR: work,
            PATH: process.env.PATH,
            CARGO_NET_OFFLINE: 'true',
            CARGO_HOME: process.env.CARGO_HOME || join(homedir(), '.cargo'),
            RUSTUP_HOME: process.env.RUSTUP_HOME || join(homedir(), '.rustup'),
        };
        const sea = theme(work, env, 'sea', '海风');
        const long = theme(work, env, 'harbor', 'SeasideHarborLongThemeNameWithoutSpaces');
        const front = theme(work, env, 'island', '海岛', 'frontend');
        const site = theme(work, env, 'lagoon', '浅湾', 'both');
        const fixture = await market([sea, long, front, site]);
        t.after(() => fixture.close());
        const browser = await chromium.launch({ channel: 'chrome', chromiumSandbox: true });
        t.after(() => browser.close());
        for (const [name, width, selection] of [
            ['desktop', 1440, sea],
            ['mobile', 390, long],
            ['split', 390, sea],
            ['site', 1440, site],
            ['builtin', 1440, sea],
            ['disabled', 390, sea],
            ['offline', 390, sea],
            ['corrupt', 1440, sea],
        ]) {
            await t.test(name, () =>
                wizard({ browser, work, env, fixture, selection: selection.entry, front: front.entry }, name, width),
            );
        }
    },
);
