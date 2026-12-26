// Explicit cross-repository acceptance. Run with the v1.0 market checkout and the original 2.2.0 CLI.
import assert from 'node:assert/strict';
import { execFile, execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { copyFileSync, existsSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';

const root = resolve(import.meta.dirname, '..');
const tools = join(root, 'tools');
const project = resolve(process.env.PEAR_MARKET_PROJECT || join(root, '..', 'pear-admin-marketplace'));
const helper = (name) => import(pathToFileURL(join(project, 'tests/compat', name + '.mjs')));
const { candidate } = await helper('candidate');
const { certificate } = await helper('tls');
const { catalogPath, run, sha256 } = await helper('market');
const { sql, withPortal } = await helper('portal');
const { authorWorkspace, publish, staff, submitVersion } = await helper('publishing');
const { wizard } = await helper('wizard');
const execute = promisify(execFile);
const selection = ['--plugins', 'dict'];

function buildCandidate(cwd, endpoint) {
    const binary = join(tools, 'target/debug/pear-admin-laravel');
    const args = [
        'build',
        '--locked',
        '--manifest-path',
        join(tools, 'Cargo.toml'),
        '--target-dir',
        join(tools, 'target'),
    ];
    const env = { ...process.env };
    delete env.PEAR_THIN_BUILD;
    delete env.PEAR_DEFAULT_MARKETPLACE_URL;
    const executable = join(cwd, 'pear-candidate');
    try {
        execFileSync('cargo', [...args, '--features', 'marketplace-test-ca'], {
            cwd: root,
            env: { ...env, PEAR_DEFAULT_MARKETPLACE_URL: endpoint },
            stdio: 'inherit',
        });
        copyFileSync(binary, executable);
    } finally {
        // Leave the checkout binary without the temporary address or the test CA feature.
        execFileSync('cargo', args, { cwd: root, env, stdio: 'inherit' });
    }
    return executable;
}

async function useBuiltin(market, executable, env) {
    const page = await market.browser.newPage();
    page.setDefaultTimeout(10000);
    const child = spawn(executable, ['init', '--no-open'], {
        cwd: market.cwd,
        env,
        timeout: 120000,
        stdio: ['ignore', 'pipe', 'ignore'],
    });
    const exited = once(child, 'exit');
    const lines = createInterface({ input: child.stdout });
    try {
        let url;
        for await (const line of lines) {
            if (/^http:\/\/127\.0\.0\.1:\d+\/[-\w]+\/$/.test(line)) {
                url = line;
                break;
            }
        }
        assert.ok(url, '默认服务不可用时应提供本机选择');
        await page.goto(url);
        await page.locator('#marketFailure').waitFor();
        assert.ok(await page.locator('#name').isHidden());
        if (process.env.PEAR_EVIDENCE)
            await page.screenshot({ path: join(process.env.PEAR_EVIDENCE, 'default-unavailable.png') });
        await page.locator('#useBuiltin').click();
        await page.locator('#name').fill('local-choice');
        await page.locator('#driver').selectOption('sqlite');
        await page.locator('#submit').click();
        await page.locator('#adminUsername').fill('local-owner');
        await page.locator('#adminPassword').fill('local-only-pa55');
        await page.locator('#adminConfirmPassword').fill('local-only-pa55');
        await page.locator('#submit').click();
        await page.locator('#plugin-dict').check();
        await page.locator('#submit').click();
        await page.getByText('项目已创建').waitFor({ timeout: 90000 });
        assert.equal((await exited)[0], 0);
        assert.deepEqual(enabled(market, 'local-choice'), ['dict']);
    } finally {
        if (child.exitCode === null && child.signalCode === null && child.kill()) await exited;
        await page.close();
    }
}

function enabled(market, name) {
    return JSON.parse(readFileSync(join(market.cwd, name, 'plugins/enabled.json')));
}

function rollback(market, id, hash) {
    const action = (...args) =>
        run(market.binary, ['marketplace:rollback', id, ...args], { cwd: market.cwd, env: market.service }).toString();
    const preview = action('--dry-run').match(/generation=(\d+) catalog_sha256=([a-f0-9]{64})/);
    assert.ok(preview);
    assert.equal(preview[2], hash);
    action(
        '--activate',
        '--generation',
        preview[1],
        '--catalog-sha256',
        hash,
        '--actor',
        'acceptance',
        '--reason',
        '验证客户端读取最新目录',
    );
}

test('default HTTPS, priority, offline modes, new publication, retry and rollback', { timeout: 900000 }, async (t) => {
    await withPortal((market) =>
        candidate(market, async ({ server, origin, paths, caPath }) => {
            const endpoint = origin + '/marketplace/index.html';
            const custom = market.origin + '/marketplace/index.html';
            const executable = buildCandidate(market.cwd, endpoint);
            const binaryHash = sha256(readFileSync(executable));
            const env = {
                ...market.env,
                CARGO_HOME: market.cwd,
                RUSTUP_HOME: process.env.RUSTUP_HOME ?? join(homedir(), '.rustup'),
                CARGO_NET_OFFLINE: 'true',
                PEAR_MARKETPLACE_TEST_CA_FILE: caPath,
            };
            const create = async (name, flags, extra = {}, success = true) => {
                const args = ['init', name, '--db-driver', 'sqlite', ...flags];
                const result = await execute(executable, args, {
                    cwd: market.cwd,
                    env: { ...env, ...extra },
                    timeout: 120000,
                }).then(
                    () => ({ ok: true }),
                    (err) => ({ ok: false, reason: err.stderr }),
                );
                assert.equal(result.ok, success, name + ' 创建结果不符 ' + (result.reason || ''));
                assert.equal(existsSync(join(market.cwd, name)), success, name + ' 目录不符');
                return result.reason;
            };

            const wrong = await certificate(market.cwd);
            for (const ca of [undefined, wrong.caPath]) {
                await create(ca ? 'wrong-ca' : 'unknown-ca', selection, { PEAR_MARKETPLACE_TEST_CA_FILE: ca }, false);
            }
            assert.deepEqual(paths, []);
            await create('first-default', selection);
            assert.deepEqual(
                paths,
                market.expected.requests.map((r) => r.path),
            );
            assert.deepEqual(enabled(market, 'first-default'), ['dict']);
            t.diagnostic('无信任与错误 CA 均拒绝。正确 CA 直连 HTTPS，仅取目录与所选 ZIP。');

            paths.length = 0;
            const dead = 'http://127.0.0.1:1/marketplace/index.html';
            const before = market.requests.length;
            await create('via-env', selection, { PEAR_MARKETPLACE_URL: custom });
            await create('via-flag', [...selection, '--marketplace-url', custom], { PEAR_MARKETPLACE_URL: dead });
            assert.deepEqual(market.requests.slice(before), [...market.expected.requests, ...market.expected.requests]);
            await create('env-fails', selection, { PEAR_MARKETPLACE_URL: dead }, false);
            await create(
                'flag-fails',
                [...selection, '--marketplace-url', dead],
                { PEAR_MARKETPLACE_URL: custom },
                false,
            );
            assert.equal(market.requests.length, before + 2 * market.expected.requests.length);
            const noRequests = market.requests.length;
            for (const [name, args] of [
                ['core-only', ['--minimal']],
                ['everything', ['--all']],
                ['skip-remote', [...selection, '--no-marketplace']],
            ]) {
                await create(name, args);
            }
            assert.deepEqual(paths, []);
            assert.equal(market.requests.length, noRequests);
            assert.deepEqual(enabled(market, 'skip-remote'), ['dict']);
            t.diagnostic('显式参数、环境覆盖与故障分支通过。三种离线创建没有市场请求。');

            const initial = sql(market, 'select snapshot_id from current_snapshot');
            const original = await fetch(market.origin + catalogPath);
            const hash = sha256(Buffer.from(await original.arrayBuffer()));
            const author = await authorWorkspace(market);
            const zip = await submitVersion(market, author, '0.1.0');
            const path = await publish(market, await staff(market, 'reviewer'), zip);
            const client = await wizard(market, market.browser, {
                name: 'new-release',
                plugin: zip.key,
                executable,
                flags: [],
                clientEnv: env,
            });
            try {
                assert.deepEqual(paths, [catalogPath]);
                if (process.env.PEAR_EVIDENCE)
                    await client.page.screenshot({ path: join(process.env.PEAR_EVIDENCE, 'default-wizard.png') });
                server.rewrite = true;
                await client.submit(true);
                assert.match(await client.page.locator('#error').innerText(), /重试/);
                server.rewrite = false;
                await client.submit();
                assert.deepEqual(paths, [catalogPath, path, path]);
                assert.deepEqual(enabled(market, 'new-release'), [zip.key]);
                for (const file of ['plugin.toml', 'src/mod.rs']) {
                    assert.deepEqual(
                        readFileSync(join(market.cwd, 'new-release', 'plugins', zip.key, file)),
                        run('unzip', ['-p', zip.path, zip.key + '/' + file]),
                    );
                }
            } finally {
                server.rewrite = false;
                await client.close();
            }
            rollback(market, initial, hash);
            paths.length = 0;
            const missing = await create('gone-again', ['--plugins', zip.key], {}, false);
            assert.ok(missing.includes('未找到插件 ' + zip.key), missing);
            assert.deepEqual(paths, [catalogPath]);
            assert.equal(sha256(readFileSync(executable)), binaryHash);
            t.diagnostic('同一候选 CLI 发现刚发布的 ' + zip.key + '，下载故障后保留选择并重试，回退后重新读取目录。');

            paths.length = 0;
            server.removeAllListeners('request');
            server.on('request', (req, res) => {
                paths.push(req.url);
                res.writeHead(503).end();
            });
            const reason = await create('no-silent-fallback', selection, {}, false);
            assert.match(reason, /--no-marketplace/);
            await useBuiltin(market, executable, env);
            assert.deepEqual(paths, [catalogPath, catalogPath]);
            t.diagnostic('默认源不可用时，批处理失败。只有用户主动选择内置插件才创建项目。');
        }),
    );
});
