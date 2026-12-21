import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { chromium } from './reference/node_modules/playwright-core/index.mjs';

const launcher = fileURLToPath(new URL('../pear-admin-laravel', import.meta.url));
const screenshotDir = process.env.PEAR_WIZARD_SCREENSHOTS;

test(
    'installed init serves one local wizard and writes exactly the selected project',
    { timeout: 90000 },
    async (t) => {
        const parent = realpathSync(mkdtempSync(join(tmpdir(), 'pear-ui-')));
        const bin = join(parent, 'bin');
        const app = join(bin, 'pear-admin-laravel');
        let browser;
        let child;
        t.after(async () => {
            if (child?.exitCode === null) child.kill();
            await browser?.close();
            rmSync(parent, { recursive: true, force: true });
        });
        execFileSync(launcher, ['install', '--bin-dir', bin], { cwd: parent });
        child = spawn(app, ['init', '--no-open'], { cwd: parent, stdio: ['ignore', 'pipe', 'inherit'] });
        const exited = once(child, 'exit');
        browser = await chromium.launch({ headless: true });
        let url;
        for await (const line of createInterface({ input: child.stdout })) {
            if (line.startsWith('http://127.0.0.1:')) {
                url = line;
                break;
            }
        }
        assert.ok(url, 'wizard did not start');
        const attempt = {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: '{"name":"unsafe","modules":[]}',
        };
        assert.equal((await fetch(url, attempt)).status, 403);
        assert.equal((await fetch(new URL('/', url))).status, 404);
        assert.ok(!existsSync(join(parent, 'unsafe')));
        const page = await browser.newPage({ viewport: { width: 1440, height: 940 } });
        const errors = [];
        page.on('pageerror', (e) => errors.push(e.message));
        await page.goto(url);
        async function capture(name) {
            if (screenshotDir) await page.screenshot({ path: join(screenshotDir, name + '.png'), fullPage: true });
            assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth));
        }
        await capture('wizard');
        await page.getByRole('button', { name: '仅基础功能' }).click();
        assert.equal(await page.getByRole('checkbox', { checked: true, includeHidden: true }).count(), 0);
        await page.getByRole('button', { name: '全部功能' }).click();
        await page.locator('summary').click();
        assert.equal(await page.getByRole('checkbox', { checked: true }).count(), 9);
        await page.getByLabel('日志管理', { exact: true }).uncheck();
        const proxy = page.getByLabel('真实 IP', { exact: true });
        assert.equal(await proxy.isChecked(), false);
        assert.equal(await proxy.isDisabled(), true);
        await page.locator('#pluginsActions').getByText('清空').click();
        await page.locator('#featuresActions').getByText('清空').click();
        await page.getByLabel('数据字典', { exact: true }).check();
        await page.getByLabel('邮件管理', { exact: true }).check();
        assert.equal(await page.locator('#selectedCount').textContent(), '2 项');
        assert.equal(await page.locator('#extrasCount').textContent(), '0 项');
        const name = page.getByLabel('项目名称');
        const submit = page.getByRole('button', { name: '创建项目' });
        await name.fill('../escape');
        await submit.click();
        await page.getByRole('alert').waitFor();
        mkdirSync(join(parent, 'already-exists'));
        await name.fill('already-exists');
        await submit.click();
        await page.getByText(/已存在/).waitFor();
        await name.fill('demo-admin');
        await page.setViewportSize({ width: 390, height: 844 });
        await capture('wizard-mobile');
        await submit.click();
        await page.getByText('项目已创建').waitFor();
        assert.equal(await page.locator('#commands').textContent(), 'cd demo-admin\ntools/pear-local start');
        await capture('created');
        assert.deepEqual(await exited, [0, null]);
        const dir = join(parent, 'demo-admin');
        assert.ok(existsSync(join(dir, 'plugins/mail/src/mod.rs')));
        assert.ok(!existsSync(join(dir, 'plugins/monitor')));
        assert.deepEqual(JSON.parse(readFileSync(join(dir, 'plugins/enabled.json'), 'utf8')), ['dict', 'mail']);
        const registry = readFileSync(join(dir, 'plugins/mod.rs'), 'utf8');
        assert.match(registry, /dict\/src\/mod.rs/);
        assert.match(registry, /mail\/src\/mod.rs/);
        assert.doesNotMatch(registry, /log\/src|monitor\/src|photo\/src|giftManager\/src/);
        const states = JSON.parse(execFileSync(app, ['plugin', 'list', '--json'], { cwd: dir, encoding: 'utf8' }));
        assert.deepEqual(
            states.filter((item) => item.installed).map((item) => item.id),
            ['dict', 'mail'],
        );
        assert.deepEqual(errors, []);
    },
);
