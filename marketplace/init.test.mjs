import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { test } from 'node:test';
import { promisify } from 'node:util';
import { chromium } from '../tools/reference/node_modules/playwright-core/index.mjs';

const cli = join(import.meta.dirname, '../tools/target/debug/pear-admin-laravel');
const site = join(import.meta.dirname, '../public/marketplace');

test('init downloads only the selected SQLite plugin and retries a failed checksum', { timeout: 60000 }, async (t) => {
    const catalog = readFileSync(join(site, 'catalog.json'));
    const { file } = JSON.parse(catalog).plugins.find((p) => p.id === 'dict').downloads.sqlite;
    const archive = readFileSync(join(site, file));
    const corrupt = Buffer.from(archive);
    corrupt[0] ^= 1;
    const index = '/marketplace/catalog.json';
    const zip = '/marketplace/' + file;
    const requests = [];
    let first = true;
    const server = createServer((req, res) => {
        requests.push({ method: req.method, url: req.url, headers: req.headers });
        if (req.url === index) return res.end(catalog);
        if (req.url !== zip) return res.writeHead(404).end();
        res.end(first ? corrupt : archive);
        first = false;
    });
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    t.after(() => server.close());
    const endpoint = `http://127.0.0.1:${server.address().port}/marketplace/index.html`;
    const parent = mkdtempSync(join(tmpdir(), 'pear-market-init-'));
    const project = join(parent, 'market-admin');
    const child = spawn(cli, ['init', '--no-open', '--marketplace-url', endpoint], {
        cwd: parent,
        stdio: ['ignore', 'pipe', 'inherit'],
    });
    const exited = once(child, 'exit');
    t.after(async () => {
        if (child.exitCode === null) child.kill();
        await exited;
        rmSync(parent, { recursive: true, force: true });
    });
    let url;
    for await (const line of createInterface({ input: child.stdout })) {
        if (line.startsWith('http://127.0.0.1:')) {
            url = line;
            break;
        }
    }
    assert.ok(url, 'wizard did not start');
    const browser = await chromium.launch();
    t.after(() => browser.close());
    const page = await browser.newPage();
    page.setDefaultTimeout(10000);
    await page.goto(url);
    const next = page.getByRole('button', { name: '下一步' });
    await page.locator('#name').fill('market-admin');
    await page.locator('#driver').selectOption('sqlite');
    await next.click();
    await page.locator('#adminUsername').fill('wizard-owner');
    await page.locator('#adminPassword').fill('wizard-password');
    await page.locator('#adminConfirmPassword').fill('wizard-password');
    await next.click();
    await page.locator('#marketCategory').selectOption('extension');
    assert.ok(await page.locator('#plugin-realip').isVisible());
    assert.ok(await page.locator('#plugin-log').isVisible());
    assert.ok(await page.locator('#plugin-dict').isHidden());
    await page.locator('#marketSearch').fill('missing');
    await page.getByRole('button', { name: '清除筛选' }).click();
    await page.locator('#marketSearch').fill('dict');
    await page.locator('#marketSearch').press('Enter');
    assert.ok(await page.locator('#plugin-mail').isHidden());
    const dict = page.locator('#plugin-dict');
    await dict.check();
    assert.match(await page.locator('#downloadSize').innerText(), /下载 1 个插件/);
    await page.getByRole('button', { name: '上一步' }).click();
    await next.click();
    assert.ok(await dict.isChecked());
    assert.deepEqual(
        requests.map((r) => r.url),
        [index],
    );

    const create = page.getByRole('button', { name: '创建项目' });
    await create.click();
    await page.locator('#error').waitFor();
    assert.match(await page.locator('#error').innerText(), /校验/);
    assert.ok(!existsSync(project));
    assert.ok(await dict.isChecked());
    await create.click();
    await page.getByText('项目已创建').waitFor();
    assert.deepEqual(await exited, [0, null]);
    assert.deepEqual(
        requests.map((r) => r.url),
        [index, zip, zip],
    );
    for (const { method, headers } of requests) {
        assert.equal(method, 'GET');
        assert.equal(Number(headers['content-length'] || 0), 0);
        assert.equal(headers['transfer-encoding'], undefined);
        assert.doesNotMatch(JSON.stringify(headers), /wizard-owner|wizard-password|authorization|cookie/i);
    }
    const plugins = join(project, 'plugins');
    const dirs = readdirSync(plugins, { withFileTypes: true }).filter((p) => p.isDirectory());
    assert.deepEqual(
        dirs.map((p) => p.name),
        ['dict'],
    );
    assert.deepEqual(JSON.parse(readFileSync(join(plugins, 'enabled.json'))), ['dict']);
    const migrations = join(plugins, 'dict/database/migrations');
    const sql = readdirSync(migrations).find((name) => name.endsWith('_create_dict_tables.sql'));
    assert.match(readFileSync(join(migrations, sql), 'utf8'), /INTEGER PRIMARY KEY AUTOINCREMENT/);
});

test('init can install a market-only plugin and rejects a mismatched manifest', { timeout: 60000 }, async (t) => {
    const cwd = mkdtempSync(join(tmpdir(), 'pear-market-external-'));
    t.after(() => rmSync(cwd, { recursive: true, force: true }));
    const run = promisify(execFile);
    await run(cli, ['plugin', 'init', 'article'], { cwd });
    await run(cli, ['plugin', 'build'], { cwd: join(cwd, 'article') });
    const bytes = readFileSync(join(cwd, 'article/dist/article-0.1.0.zip'));
    const pack = {
        file: 'packages/sqlite/article.zip',
        size: bytes.length,
        sha256: createHash('sha256').update(bytes).digest('hex'),
    };
    const article = {
        id: 'article',
        name: 'article',
        version: '0.2.0',
        default_enabled: true,
        downloads: { sqlite: pack },
    };
    const requests = [];
    const server = createServer((req, res) => {
        requests.push(req.url);
        if (req.url === '/catalog.json') return res.end(JSON.stringify({ format: 1, plugins: [article] }));
        if (req.url === '/' + pack.file) return res.end(bytes);
        res.writeHead(404).end();
    });
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    t.after(() => server.close());
    const env = { ...process.env, PEAR_MARKETPLACE_URL: 'http://127.0.0.1:' + server.address().port };
    const init = ['init', 'demo', '--db-driver', 'sqlite', '--plugins', 'article,log'];
    await assert.rejects(run(cli, init, { cwd, env }), /清单与市场目录不一致/);
    assert.deepEqual(readdirSync(cwd), ['article']);
    article.version = '0.1.0';
    await run(cli, init, { cwd, env });
    const names = JSON.parse(readFileSync(join(cwd, 'demo/plugins/enabled.json')));
    assert.deepEqual(names, ['article', 'log']);
    assert.ok(existsSync(join(cwd, 'demo/resources/views/plugins/article/index.html')));
    await run(cli, ['init', 'basic', '--minimal', '--db-driver', 'sqlite'], { cwd, env });
    await run(cli, ['init', 'local', '--plugins', 'dict', '--no-marketplace'], { cwd, env });
    assert.deepEqual(requests, ['/catalog.json', '/' + pack.file, '/catalog.json', '/' + pack.file]);

    const install = ['plugin', 'install', 'article', '--market', '--enable'];
    const basic = join(cwd, 'basic');
    const project = { cwd: basic, env };
    requests.length = 0;
    await assert.rejects(run(cli, install, { cwd: join(cwd, 'demo'), env }), /已存在/);
    assert.deepEqual(requests, []);
    await assert.rejects(run(cli, install, { cwd: join(cwd, 'local'), env }), /暂不支持 postgres/);
    await assert.rejects(run(cli, ['plugin', 'install', 'dict', '--market'], project), /未找到/);
    assert.deepEqual(requests, ['/catalog.json', '/catalog.json']);
    const digest = pack.sha256;
    pack.sha256 = '0'.repeat(64);
    await assert.rejects(run(cli, install, project), /SHA-256/);
    assert.ok(!existsSync(join(basic, 'plugins/article')));
    assert.deepEqual(JSON.parse(readFileSync(join(basic, 'plugins/enabled.json'))), []);
    pack.sha256 = digest;
    await run(cli, install, project);
    assert.deepEqual(JSON.parse(readFileSync(join(basic, 'plugins/enabled.json'))), ['article']);
    assert.ok(existsSync(join(basic, 'resources/views/plugins/article/index.html')));
});
