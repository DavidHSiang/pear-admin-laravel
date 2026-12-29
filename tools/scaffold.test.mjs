import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { pbkdf2Sync } from 'node:crypto';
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
        child = spawn(app, ['init', '--no-open', '--no-marketplace'], {
            cwd: parent,
            stdio: ['ignore', 'pipe', 'inherit'],
        });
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
        const next = page.getByRole('button', { name: '下一步' });
        const back = page.getByRole('button', { name: '上一步' });
        const submit = page.getByRole('button', { name: '创建项目' });
        const project = page.getByRole('group', { name: '项目设置' });
        const name = project.getByLabel('项目目录名');
        const displayName = project.getByLabel('系统显示名称');
        const httpPort = project.getByLabel('应用端口');
        const title = 'Test Admin 1.0';
        const preview = page.locator('#displayNamePreview');
        async function expectStep(step) {
            const panel = page.locator('.panel:visible');
            await page.locator('#' + step).waitFor();
            assert.equal(await panel.count(), 1);
            assert.equal(
                await page.locator('.steps [aria-current="step"] span').textContent(),
                { project: '1', admin: '2', modules: '3' }[step],
            );
            assert.equal(await submit.isVisible(), step === 'modules');
            assert.equal(await back.isVisible(), step !== 'project');
            assert.ok(!existsSync(join(parent, 'test-admin')));
        }
        await expectStep('project');
        assert.equal(await displayName.inputValue(), '');
        assert.equal(await preview.textContent(), 'my-admin');
        assert.ok(await page.locator('#folder').isHidden());
        assert.ok(await page.locator('#adminPreview').isHidden());
        assert.equal(await page.locator('#connection').getByLabel('应用端口').count(), 0);
        assert.ok(await page.locator('#connection').getByLabel('数据库端口').isVisible());
        await capture('wizard');
        await name.fill('../escape');
        await next.click();
        await page.getByRole('alert').waitFor();
        mkdirSync(join(parent, 'already-exists'));
        await name.fill('already-exists');
        await next.click();
        await page.getByText(/已存在/).waitFor();
        await name.fill('test-admin');
        assert.equal(await preview.textContent(), 'test-admin');
        for (const invalid of ['<b>系统名</b>', '名'.repeat(65)]) {
            await displayName.fill(invalid);
            await next.click();
            assert.ok(await displayName.evaluate((input) => input.validity.customError));
            assert.equal(await preview.textContent(), invalid);
            await expectStep('project');
        }
        await displayName.fill('运营 & "销售"');
        assert.ok(await displayName.evaluate((input) => input.validity.valid));
        await displayName.fill(' ' + title + ' ');
        assert.equal(await preview.textContent(), title);
        assert.ok(await page.locator('#folder').isVisible());
        assert.equal(await page.locator('#folder').textContent(), 'test-admin/');
        assert.ok((await page.locator('#path').textContent()).endsWith('/test-admin'));
        const database = page.getByLabel('数据库名', { exact: true });
        const username = page.getByLabel('数据库用户名');
        const password = page.getByLabel('数据库密码');
        const host = page.getByLabel('数据库地址');
        const dbPort = page.getByLabel('数据库端口');
        const driver = page.getByRole('combobox', { name: '数据库类型' });
        const redis = page.getByLabel('启用 Redis');
        const redisHost = page.getByLabel('Redis 地址');
        const redisPort = page.getByLabel('Redis 端口');
        const redisUsername = page.getByLabel('Redis 用户名');
        const redisPassword = page.getByLabel('Redis 密码');
        const sessionDb = page.getByLabel('会话库编号');
        const cacheDb = page.getByLabel('缓存库编号');
        async function validateSelection() {
            const request = page.waitForRequest((r) => r.url() === url && r.method() === 'POST');
            await next.click();
            await expectStep('admin');
            await back.click();
            await expectStep('project');
            const submitted = (await request).postDataJSON();
            assert.equal(submitted.action, 'validate');
            assert.equal(submitted.name, 'test-admin');
            assert.equal(submitted.display_name, title);
            assert.equal((await displayName.inputValue()).trim(), title);
            return submitted.settings;
        }
        assert.equal(await driver.inputValue(), 'postgres');
        assert.ok(!(await redis.isChecked()));
        assert.ok(await page.locator('#redisPreview').isHidden());
        assert.ok(await redisHost.isHidden());
        assert.ok(await page.getByRole('radio', { name: '本机独立数据库' }).isChecked());
        assert.ok(await host.isHidden());
        assert.equal(await database.inputValue(), 'pear_app');
        assert.equal(await username.inputValue(), 'pear_local');
        assert.equal(await password.getAttribute('type'), 'password');
        const suggested = Number(await dbPort.inputValue());
        const webPort = Number(await httpPort.inputValue());
        assert.ok(suggested >= 15433 && suggested < 15533);
        assert.ok(webPort >= 18082 && webPort < 18182);
        await httpPort.fill(String(suggested));
        await next.click();
        assert.ok(await httpPort.isVisible());
        assert.ok(await httpPort.evaluate((input) => input.validity.customError));
        await httpPort.fill('18982');
        assert.equal(await page.locator('#urlPreview').textContent(), 'http://localhost:18982');
        await password.fill('discard-on-driver-change');
        await driver.selectOption('sqlite');
        assert.equal(await httpPort.inputValue(), '18982');
        assert.ok(await httpPort.isVisible());
        const sqliteFile = page.getByLabel('数据库文件名');
        assert.equal(await sqliteFile.inputValue(), 'pear_app.sqlite');
        assert.equal(await password.inputValue(), '');
        for (const field of [host, dbPort, username, password]) {
            assert.ok(await field.isHidden());
            assert.ok(await field.isDisabled());
        }
        assert.equal(await page.getByRole('radio').count(), 0);
        await sqliteFile.fill('../outside.db');
        await next.click();
        assert.ok(await sqliteFile.evaluate((input) => input.validity.customError));
        await sqliteFile.fill('test_admin.sqlite3');
        await capture('sqlite');
        assert.deepEqual(await validateSelection(), {
            driver: 'sqlite',
            mode: 'local',
            database: 'test_admin.sqlite3',
            http_port: 18982,
        });
        await redis.check();
        assert.ok(await page.locator('#redisPreview').isVisible());
        assert.equal(await redisHost.inputValue(), '127.0.0.1');
        assert.equal(await redisPort.inputValue(), '6379');
        assert.equal(await sessionDb.inputValue(), '0');
        assert.equal(await cacheDb.inputValue(), '1');
        assert.equal(await redisPassword.getAttribute('type'), 'password');
        await redisPort.fill('18982');
        assert.ok(await redisPort.evaluate((input) => input.validity.customError));
        await redisPort.fill('6379');
        await cacheDb.fill('65536');
        assert.ok(await cacheDb.evaluate((input) => input.validity.rangeOverflow));
        await cacheDb.fill('1');
        await sqliteFile.fill('app.db');
        assert.deepEqual((await validateSelection()).redis, {
            host: '127.0.0.1',
            port: 6379,
            username: '',
            password: '',
            db: 0,
            cache_db: 1,
        });
        await driver.selectOption('mysql');
        assert.equal(await page.getByRole('radio').count(), 0);
        assert.equal(await dbPort.inputValue(), '3306');
        assert.equal(await username.inputValue(), 'root');
        assert.ok(await password.evaluate((input) => input.validity.valueMissing));
        await database.fill('mysql');
        assert.ok(await database.evaluate((input) => input.validity.customError));
        await database.fill('mysql_admin');
        await password.fill('mysql-test-only');
        await redisPort.fill('3306');
        assert.ok(await redisPort.evaluate((input) => input.validity.customError));
        await redisPort.fill('6380');
        await redisHost.fill('cache.example.invalid');
        await sessionDb.fill('2');
        await cacheDb.fill('5');
        await redisUsername.fill('cache-user');
        const redisSecret = 'redis-test-#字/+%';
        await redisPassword.fill(redisSecret);
        assert.ok(!(await page.locator('aside').innerText()).includes(redisSecret));
        assert.equal(await page.locator('#redisPreview').innerText(), 'cache.example.invalid:6380');
        await capture('mysql-redis');
        await page.setViewportSize({ width: 320, height: 780 });
        await capture('mysql-redis-mobile');
        const redisConfig = { host: 'cache.example.invalid', port: 6380, username: 'cache-user', db: 2, cache_db: 5 };
        assert.deepEqual(await validateSelection(), {
            driver: 'mysql',
            mode: 'external',
            host: '127.0.0.1',
            db_port: 3306,
            database: 'mysql_admin',
            username: 'root',
            password: 'mysql-test-only',
            http_port: 18982,
            redis: { ...redisConfig, password: redisSecret },
        });
        await redis.uncheck();
        assert.ok(await redisHost.isHidden());
        assert.equal(await redisPassword.inputValue(), '');
        assert.ok(!('redis' in (await validateSelection())));
        await driver.selectOption('postgres');
        assert.equal(await dbPort.inputValue(), String(suggested));
        assert.equal(await password.inputValue(), '');
        assert.equal(await username.inputValue(), 'pear_local');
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
        await redis.check();
        await redisPassword.fill(redisSecret);
        const secret = 'p@ss:#字/+%';
        await password.fill(secret);
        assert.ok(!(await page.locator('aside').innerText()).includes(secret));
        await next.click();
        await expectStep('admin');
        await capture('admin-mobile');
        await page.setViewportSize({ width: 1440, height: 940 });
        await capture('admin');
        const account = page.getByLabel('管理员账号');
        const adminPassword = page.getByLabel('管理员密码');
        const confirmation = page.getByLabel('确认密码');
        for (const field of [account, adminPassword, confirmation]) {
            assert.equal(await field.inputValue(), '');
            assert.ok(await field.evaluate((input) => input.validity.valueMissing));
        }
        for (const field of [adminPassword, confirmation]) {
            assert.equal(await field.getAttribute('type'), 'password');
            assert.equal(await field.getAttribute('autocomplete'), 'new-password');
        }
        const adminSecret = ' 字符 &+%=密碼# ';
        for (const available of ['test', 'wind']) {
            await account.fill(available);
            assert.ok(await account.evaluate((input) => input.validity.valid));
        }
        await account.fill('two names');
        await adminPassword.fill('123456');
        for (const field of [account, adminPassword]) {
            assert.ok(await field.evaluate((input) => input.validity.customError));
        }
        await account.fill('owner@Accounts.INVALID');
        await adminPassword.fill('界'.repeat(25));
        for (const field of [account, adminPassword]) {
            assert.ok(await field.evaluate((input) => input.validity.customError));
        }
        await account.fill('运营.owner');
        await adminPassword.fill(adminSecret);
        await confirmation.fill('mismatch');
        await next.click();
        assert.ok(await confirmation.evaluate((input) => input.validity.customError));
        assert.ok(!existsSync(join(parent, 'my-admin')));
        await confirmation.fill(adminSecret);
        await confirmation.press('Enter');
        await expectStep('modules');
        const minimal = page.getByRole('button', { name: '仅基础功能' });
        const full = page.getByRole('button', { name: '全部功能' });
        const checkedModules = page.locator('#modules input:checked');
        assert.equal(await minimal.getAttribute('aria-pressed'), 'true');
        assert.equal(await full.getAttribute('aria-pressed'), 'false');
        assert.equal(await checkedModules.count(), 0);
        assert.equal(await page.locator('#featureCount').textContent(), '0 / 5');
        assert.equal(await page.locator('[data-id="photo"]').count(), 0);
        assert.equal(await page.locator('#pluginCount').textContent(), '0 / 4');
        await capture('modules');
        const core = page.locator('#selectionPreview details');
        assert.ok(await core.locator('p').isHidden());
        await core.locator('summary').click();
        assert.ok(await core.locator('p').isVisible());
        assert.doesNotMatch(await core.innerText(), /部门/);
        await core.locator('summary').click();
        const departments = page.getByLabel('部门管理', { exact: true });
        assert.ok(!(await departments.isChecked()));
        await departments.check();
        assert.equal(await page.locator('#selected').innerText(), '部门管理');
        await back.click();
        await next.click();
        await expectStep('modules');
        assert.ok(await departments.isChecked());
        await departments.uncheck();
        await page.getByLabel('数据字典', { exact: true }).check();
        assert.equal(await checkedModules.count(), 1);
        assert.equal(await minimal.getAttribute('aria-pressed'), 'false');
        await minimal.click();
        assert.ok(await page.locator('#selectedCount').isHidden());
        assert.ok(await page.locator('#extrasCount').isHidden());
        assert.equal(await checkedModules.count(), 0);
        await full.click();
        assert.ok(await page.locator('#extrasCount').isVisible());
        await page.locator('#pluginBox summary').click();
        assert.equal(await page.getByRole('checkbox', { checked: true }).count(), 9);
        assert.ok(await departments.isChecked());
        await page.getByLabel('日志管理', { exact: true }).uncheck();
        const proxy = page.getByLabel('真实 IP', { exact: true });
        assert.equal(await proxy.isChecked(), false);
        assert.equal(await proxy.isDisabled(), true);
        assert.ok(await page.getByText('依赖日志管理').isVisible());
        await page.locator('#pluginsActions').getByText('清空').click();
        await page.locator('#featuresActions').getByText('清空').click();
        await page.getByLabel('数据字典', { exact: true }).check();
        await page.getByLabel('邮件管理', { exact: true }).check();
        assert.equal(await page.locator('#selectedCount').textContent(), '2 项');
        assert.equal(await page.locator('#extrasCount').textContent(), '0 项');
        assert.ok(await page.locator('#extrasCount').isHidden());
        assert.ok(await page.locator('#selectedCount').isVisible());
        await capture('market-selected');
        await back.click();
        await expectStep('admin');
        assert.equal(await account.inputValue(), '运营.owner');
        assert.ok((await adminPassword.inputValue()) === adminSecret);
        await back.click();
        await expectStep('project');
        assert.ok((await password.inputValue()) === secret);
        assert.equal(await name.inputValue(), 'test-admin');
        assert.equal((await displayName.inputValue()).trim(), title);
        assert.equal(await httpPort.inputValue(), '18982');
        assert.ok((await redisPassword.inputValue()) === redisSecret);
        assert.equal(await host.inputValue(), 'db.example.invalid');
        await next.click();
        await expectStep('admin');
        await next.click();
        await expectStep('modules');
        assert.equal(await page.locator('#selectedCount').textContent(), '2 项');
        assert.equal(await page.locator('#adminPreview').textContent(), '运营.owner');
        assert.equal(await preview.textContent(), title);
        assert.ok(!(await page.locator('aside').innerText()).includes(adminSecret));
        assert.ok(!(await page.locator('aside').innerText()).includes(secret));
        // A race after the initial check must return to the first page with all choices preserved.
        mkdirSync(join(parent, 'test-admin'));
        await submit.click();
        await page.getByText(/已存在/).waitFor();
        assert.ok(await name.isVisible());
        rmSync(join(parent, 'test-admin'), { recursive: true });
        await next.click();
        await expectStep('admin');
        await next.click();
        await expectStep('modules');
        await page.setViewportSize({ width: 390, height: 844 });
        await capture('modules-mobile');
        const creation = page.waitForRequest((r) => r.url() === url && r.method() === 'POST');
        await submit.click();
        assert.equal((await creation).postDataJSON().display_name, title);
        await page.getByText('项目已创建').waitFor();
        assert.ok(await page.locator('.steps').isHidden());
        assert.ok(await page.locator('#optionalNotice').isHidden());
        assert.equal(await page.locator('#commands').textContent(), 'cd test-admin\npear-admin-laravel start');
        assert.equal(await page.locator('#appUrl').textContent(), 'http://localhost:18982/');
        assert.equal(await page.locator('#appUrl').getAttribute('href'), 'http://localhost:18982/');
        assert.ok(!(await page.locator('#done').innerText()).includes(secret));
        assert.ok(!(await page.locator('#done').innerText()).includes(adminSecret));
        assert.ok(!(await page.locator('#done').innerText()).includes(redisSecret));
        assert.equal(await adminPassword.inputValue(), '');
        assert.equal(await redisPassword.inputValue(), '');
        assert.equal(await confirmation.inputValue(), '');
        assert.equal(page.url(), url);
        assert.ok((await password.inputValue()).length === 0);
        await capture('created');
        assert.deepEqual(await exited, [0, null]);
        const dir = join(parent, 'test-admin');
        assert.equal(JSON.parse(readFileSync(join(dir, 'pear-project.json'), 'utf8')).display_name, title);
        assert.match(readFileSync(join(dir, 'Cargo.toml'), 'utf8'), /^name = "test-admin"$/m);
        const adminPath = join(dir, 'storage/pear-local/admin.json');
        assert.equal(statSync(adminPath).mode & 0o777, 0o600);
        const admin = JSON.parse(readFileSync(adminPath, 'utf8'));
        assert.deepEqual(Object.keys(admin).sort(), ['password_hash', 'username']);
        assert.equal(admin.username, '运营.owner');
        const seed = JSON.parse(readFileSync(join(dir, 'resources/pear/seed.json'), 'utf8'));
        assert.equal(seed.users.length, 1);
        assert.equal(seed.users[0].initial_admin, true);
        assert.deepEqual(seed.users[0].role_ids, [1]);
        const [method, salt, hash] = admin.password_hash.split('$');
        assert.equal(method, 'pbkdf2:sha256:600000');
        assert.ok(pbkdf2Sync(adminSecret, salt, 600000, 32, 'sha256').toString('hex') === hash);
        for (const path of ['resources/views/system/login.html', 'resources/js/pages/PearLogin.tsx']) {
            assert.doesNotMatch(readFileSync(join(dir, path), 'utf8'), /(?:value|defaultValue)="(?:admin|123456)"/);
        }
        const settingsPath = join(dir, 'storage/pear-local/settings.json');
        assert.equal(statSync(settingsPath).mode & 0o777, 0o600);
        const {
            password: savedPassword,
            redis: savedRedis,
            ...settings
        } = JSON.parse(readFileSync(settingsPath, 'utf8'));
        assert.ok(savedPassword === secret);
        assert.deepEqual(savedRedis, { ...redisConfig, password: redisSecret });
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
        assert.ok(!existsSync(join(dir, 'plugins/dept')));
        assert.ok(!existsSync(join(dir, 'resources/views/system/dept')));
        assert.doesNotMatch(readFileSync(join(dir, 'resources/views/system/user/main.html'), 'utf8'), /dept|部门/);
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
