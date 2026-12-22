import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync } from 'node:fs';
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
        const app = process.env.PEAR_WIZARD_CLI || join(bin, 'pear-admin-laravel');
        let browser;
        let child;
        t.after(async () => {
            if (child?.exitCode === null) child.kill();
            await browser?.close();
            rmSync(parent, { recursive: true, force: true });
        });
        if (!process.env.PEAR_WIZARD_CLI) execFileSync(launcher, ['install', '--bin-dir', bin], { cwd: parent });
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
        await page.locator('#pluginBox summary').click();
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
        const connection = page.locator('#connection summary');
        const database = page.getByLabel('数据库名', { exact: true });
        const username = page.getByLabel('数据库用户名');
        const password = page.getByLabel('数据库密码');
        const host = page.getByLabel('数据库地址');
        const dbPort = page.getByLabel('数据库端口');
        const httpPort = page.getByLabel('应用端口');
        await connection.click();
        assert.ok(await page.getByRole('radio', { name: '本机独立数据库' }).isChecked());
        assert.ok(await host.isHidden());
        assert.equal(await database.inputValue(), 'pear_app');
        assert.equal(await username.inputValue(), 'pear_local');
        assert.equal(await password.getAttribute('type'), 'password');
        const suggested = Number(await dbPort.inputValue());
        const webPort = Number(await httpPort.inputValue());
        assert.ok(suggested >= 15433 && suggested < 15533);
        assert.ok(webPort >= 18082 && webPort < 18182);
        await capture('wizard-local');
        await httpPort.fill(String(suggested));
        await connection.click();
        await submit.click();
        assert.ok(await httpPort.isVisible());
        assert.ok(await httpPort.evaluate((input) => input.validity.customError));
        await httpPort.fill('18982');
        await password.fill('discard-on-mode-change');
        await page.getByRole('radio', { name: '已有 PostgreSQL' }).check();
        assert.ok(await host.isVisible());
        assert.equal(await dbPort.inputValue(), '5432');
        assert.ok(await password.evaluate((input) => input.validity.valueMissing));
        await database.fill('template1');
        assert.ok(await database.evaluate((input) => input.validity.customError));
        await host.fill('db.example.invalid');
        await database.fill('test_admin');
        await username.fill('project_user');
        await dbPort.fill('16544');
        await page.setViewportSize({ width: 390, height: 844 });
        await capture('wizard-mobile');
        const secret = 'p@ss:#字/+%';
        await password.fill(secret);
        assert.ok(!(await page.locator('aside').innerText()).includes(secret));
        await submit.click();
        await page.getByText('项目已创建').waitFor();
        assert.equal(await page.locator('#commands').textContent(), 'cd demo-admin\npear-admin-laravel start');
        assert.equal(await page.locator('#appUrl').textContent(), 'http://localhost:18982/');
        assert.ok(!(await page.locator('#done').innerText()).includes(secret));
        assert.equal(page.url(), url);
        assert.ok((await password.inputValue()).length === 0);
        await capture('created');
        assert.deepEqual(await exited, [0, null]);
        const dir = join(parent, 'demo-admin');
        const settingsPath = join(dir, 'storage/pear-local/settings.json');
        assert.equal(statSync(settingsPath).mode & 0o777, 0o600);
        const { password: savedPassword, ...settings } = JSON.parse(readFileSync(settingsPath, 'utf8'));
        assert.ok(savedPassword === secret);
        assert.deepEqual(settings, {
            mode: 'external',
            host: 'db.example.invalid',
            db_port: 16544,
            database: 'test_admin',
            username: 'project_user',
            http_port: 18982,
        });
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
