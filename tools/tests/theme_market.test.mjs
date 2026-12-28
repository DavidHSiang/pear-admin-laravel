// Run against the sibling marketplace's disposable PostgreSQL, worker and browser fixture.
// PEAR_ADMIN_CLI, PEAR_MARKET_ARCHIVE and DATABASE_URL mirror tests/compat/market.mjs.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test } from 'node:test';

const compat = resolve(import.meta.dirname, '../../../pear-admin-marketplace/tests/compat');
const enabled = process.env.PEAR_THEME_CLI === '1';

test('theme CLI, live preview, market review, distribution and restricted access', { skip: !enabled }, async () => {
    assert.ok(
        ['127.0.0.1', 'localhost', '[::1]'].includes(new URL(process.env.DATABASE_URL).hostname),
        'Only the local PostgreSQL fixture may be used',
    );
    const cli = resolve(process.env.PEAR_ADMIN_CLI);
    const { run, sha256 } = await import(join(compat, 'market.mjs'));
    const { button, register, until, withPortal } = await import(join(compat, 'portal.mjs'));
    const { openReview, staff } = await import(join(compat, 'publishing.mjs'));
    await withPortal(async (market) => {
        assert.equal(new URL(market.origin).hostname, '127.0.0.1');
        const root = market.cwd;
        const env = { ...market.env, PEAR_MARKETPLACE_URL: market.origin + '/marketplace/' };
        const call = (cwd, args, input, success = true) => {
            const result = spawnSync(cli, args, { cwd, env, input, timeout: 60000, encoding: 'utf8' });
            if (result.error) throw result.error;
            assert.equal(result.status === 0, success, result.stderr);
            return result.stdout + result.stderr;
        };
        const project = join(root, 'host');
        mkdirSync(join(project, 'src'), { recursive: true });
        writeFileSync(join(project, 'pear-project.json'), '{"format":2}');
        writeFileSync(join(project, 'src/lib.rs'), '// test host');
        writeFileSync(
            join(project, 'src/theme_store.rs'),
            readFileSync(resolve(import.meta.dirname, '../cargo/theme_store.rs')),
        );
        const catalog = async (file = 'themes.json') => {
            const response = await fetch(env.PEAR_MARKETPLACE_URL + file, {
                redirect: 'error',
            });
            assert.equal(response.status, 200);
            return (await response.json()).themes;
        };
        const approve = async (reviewer, id) => {
            await openReview(reviewer, id);
            await button(reviewer, '通过并发布').click();
            await button(reviewer, '确认发布').click();
            await reviewer.waitForURL('**/reviews');
        };
        const key = 'lagoon';
        const free = join(root, key);
        call(root, ['plugin', 'init', key, '--kind', 'theme']);
        const site = join(root, 'lagoonsite');
        call(root, ['plugin', 'init', 'lagoonsite', '--kind', 'theme', '--target', 'both']);
        const preview = spawn(cli, ['plugin', 'dev', '--watch', '--no-open'], { cwd: site, env });
        const page = await market.pageFor();
        const errors = [];
        page.on('pageerror', (e) => errors.push(e.message));
        try {
            let log = '';
            preview.stdout.on('data', (chunk) => (log += chunk));
            const url = await until(
                () => log.match(/http:\/\/127\.0\.0\.1:\d+\/[0-9a-f]{32}\//)?.[0],
                'Missing loopback preview URL',
            );
            await page.goto(url);
            const sample = page.locator('.sample');
            await sample.waitFor();
            for (const control of ['工作台', '用户管理', '登录页', '弹窗', '深色', '窄屏'])
                await button(page, control).click();
            const selected = await sample.getAttribute('aria-label');
            assert.match(selected, /深色窄屏/);
            const path = join(site, 'theme.json');
            const data = JSON.parse(readFileSync(path));
            writeFileSync(path, '{');
            await page.locator('output').filter({ hasText: '保留上次预览' }).waitFor();
            data.layout.radius = 12;
            writeFileSync(path, JSON.stringify(data));
            await page.locator('.sample[style*="--radius: 12px"]').waitFor();
            assert.equal(await sample.getAttribute('aria-label'), selected);
            const scope = page.getByRole('combobox', { name: '预览范围' });
            await scope.selectOption('frontend');
            for (const view of ['home', 'list', 'detail']) await page.locator('[data-page="' + view + '"]').click();
            await scope.selectOption('admin');
            await button(page, '用户管理').click();
            assert.deepEqual(errors, []);
        } finally {
            await page.close();
            if (preview.exitCode === null && preview.kill('SIGINT')) await once(preview, 'close');
        }
        const owner = await market.pageFor();
        const account = await register(market, owner);
        call(root, ['login', '--email', account.email, '--password-stdin'], account.password + '\n');
        const reviewer = await staff(market, 'reviewer');
        const publish = ['plugin', 'publish', '--changelog', '主题首版'];
        assert.match(call(free, [...publish, '--access', 'private'], undefined, false), /官方/);
        assert.match(call(free, publish), /已提交审核/);
        assert.match(call(free, publish), /未重复提交/);
        assert.deepEqual(await catalog(), []);
        await approve(reviewer, key);
        const entries = await catalog();
        assert.equal(entries.length, 1);
        const [entry] = entries;
        assert.equal(entry.id, key);
        assert.equal(entry.api, 1);
        const screenshot = await fetch(env.PEAR_MARKETPLACE_URL + entry.preview, {
            redirect: 'error',
        });
        assert.equal(screenshot.status, 200);
        assert.match(screenshot.headers.get('content-type'), /image\/png/);
        const res = await fetch(env.PEAR_MARKETPLACE_URL + entry.file, { redirect: 'error' });
        assert.equal(res.status, 200);
        const bytes = Buffer.from(await res.arrayBuffer());
        assert.equal(bytes.length, entry.size);
        assert.equal(sha256(bytes), entry.sha256);
        assert.deepEqual(bytes, readFileSync(join(free, 'dist', key + '-0.1.0.zip')));
        const file = join(root, 'public.zip');
        writeFileSync(file, bytes);
        call(project, ['plugin', 'install', '--path', file]);
        call(project, ['theme', 'use', key]);
        assert.equal(JSON.parse(call(project, ['theme', 'list', '--json'])).active.id, key);
        assert.match(call(site, publish), /已提交审核/);
        await approve(reviewer, 'lagoonsite');
        assert.deepEqual(await catalog(), entries);
        const combined = await catalog('themes-v2.json');
        assert.equal(combined.find((item) => item.id === key).target, 'admin');
        const whole = combined.find((item) => item.id === 'lagoonsite');
        assert.equal(whole.target, 'both');
        const siteRes = await fetch(env.PEAR_MARKETPLACE_URL + whole.file, { redirect: 'error' });
        assert.equal(siteRes.status, 200);
        const siteBytes = Buffer.from(await siteRes.arrayBuffer());
        assert.equal(sha256(siteBytes), whole.sha256);
        const siteFile = join(root, 'site.zip');
        writeFileSync(siteFile, siteBytes);
        call(project, ['plugin', 'install', '--path', siteFile, '--enable']);
        const list = () => JSON.parse(call(project, ['theme', 'list', '--json']));
        assert.equal(list().frontend.active.id, 'lagoonsite');
        assert.equal(list().active.id, 'lagoonsite');
        call(project, ['theme', 'rollback']);
        assert.equal(list().active.id, key);
        assert.equal(list().frontend.active.id, 'lagoonsite');
        run(
            market.binary,
            ['marketplace:role', String(account.id), 'official', '--actor', 'local-admin', '--reason', '主题发布联调'],
            { cwd: market.cwd, env: market.service },
        );
        call(root, ['plugin', 'init', 'personaltheme', '--kind', 'theme', '--target', 'frontend']);
        call(root, ['plugin', 'init', 'officialtheme', '--kind', 'theme']);
        assert.match(call(join(root, 'personaltheme'), [...publish, '--access', 'private']), /已存入个人插件库/);
        call(root, ['plugin', 'download', 'personaltheme']);
        const saved = join(root, 'personaltheme-0.1.0.zip');
        assert.deepEqual(readFileSync(saved), readFileSync(join(root, 'personaltheme/dist/personaltheme-0.1.0.zip')));
        call(project, ['plugin', 'install', '--path', saved, '--enable']);
        assert.equal(list().frontend.active.id, 'personaltheme');
        assert.equal(list().active.id, key);
        call(project, ['theme', 'rollback', '--target', 'frontend']);
        assert.equal(list().frontend.active.id, 'lagoonsite');
        assert.match(
            call(join(root, 'officialtheme'), [...publish, '--access', 'paid', '--price', '12.09']),
            /已提交审核/,
        );
        await approve(reviewer, 'officialtheme');
        assert.deepEqual(await catalog(), entries);
        assert.deepEqual(await catalog('themes-v2.json'), combined);
        const legacy = await fetch(env.PEAR_MARKETPLACE_URL + 'catalog.json');
        assert.equal(legacy.status, 200);
        assert.doesNotMatch(await legacy.text(), /lagoon|personaltheme|officialtheme/);
    });
});
