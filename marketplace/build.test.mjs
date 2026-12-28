import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';

const root = resolve(import.meta.dirname, '..');
const cli = join(root, 'tools/target/debug/pear-admin-laravel');
const site = join(root, 'public/marketplace');

function install(cwd, id, { file, size, sha256 }) {
    const archive = join(site, file);
    const bytes = readFileSync(archive);
    assert.equal(bytes.length, size);
    assert.equal(createHash('sha256').update(bytes).digest('hex'), sha256);
    execFileSync(cli, ['plugin', 'install', id, '--path', archive, '--enable'], { cwd });
}

test('a pre-existing unrelated website is never replaced', (t) => {
    const sandbox = mkdtempSync(join(tmpdir(), 'pear-market-protect-'));
    t.after(() => rmSync(sandbox, { recursive: true, force: true }));
    const script = join(sandbox, 'marketplace/build.mjs');
    const homepage = join(sandbox, 'public/marketplace/index.html');
    mkdirSync(join(sandbox, 'marketplace'));
    mkdirSync(join(sandbox, 'public/marketplace'), { recursive: true });
    copyFileSync(join(import.meta.dirname, 'build.mjs'), script);
    writeFileSync(homepage, 'existing site');
    assert.throws(() => execFileSync(process.execPath, [script], { stdio: 'pipe' }), /已保留原有文件/);
    assert.equal(readFileSync(homepage, 'utf8'), 'existing site');
});

test('the offline catalog and each database download match the source CLI', { timeout: 180000 }, (t) => {
    execFileSync(process.execPath, [join(import.meta.dirname, 'build.mjs')], { stdio: 'inherit' });
    const catalog = JSON.parse(readFileSync(join(site, 'catalog.json'), 'utf8'));
    const html = readFileSync(join(site, 'index.html'), 'utf8');
    const inline = html.match(/<script type="application\/json" id="catalog">([^<]*)<\/script>/);
    assert.ok(inline, 'missing offline catalog');
    assert.deepEqual(JSON.parse(inline[1]), catalog);
    assert.equal(catalog.format, 1);
    assert.equal(catalog.connector.id, 'marketplace');
    assert.equal(catalog.connector.file, `packages/marketplace-${catalog.connector.version}.zip`);
    const files = new Set();
    const work = mkdtempSync(join(tmpdir(), 'pear-market-install-'));
    t.after(() => rmSync(work, { recursive: true, force: true }));
    const available = JSON.parse(execFileSync(cli, ['plugin', 'list', '--json'], { cwd: work, encoding: 'utf8' }));
    assert.deepEqual(
        catalog.plugins.map((p) => [p.id, p.default_enabled]),
        available.map((p) => [p.id, p.default_enabled]),
    );
    assert.ok(catalog.plugins.some((p) => p.id === 'dept'));
    assert.ok(!catalog.plugins.some((p) => p.id === 'photo'));

    const expectedSql = {
        postgres: 'BIGSERIAL PRIMARY KEY',
        sqlite: 'INTEGER PRIMARY KEY AUTOINCREMENT',
        mysql: 'BIGINT AUTO_INCREMENT PRIMARY KEY',
    };
    for (const [driver, sql] of Object.entries(expectedSql)) {
        const project = `site-${driver}`;
        const cwd = join(work, project);
        const args = ['init', project, '--minimal', '--db-driver', driver];
        if (driver === 'mysql') args.push('--db-password-stdin');
        execFileSync(cli, args, { cwd: work, stdio: 'pipe', input: randomBytes(20).toString('hex') + '\n' });
        install(cwd, catalog.connector.id, catalog.connector);
        assert.deepEqual(JSON.parse(readFileSync(join(cwd, 'plugins/enabled.json'), 'utf8')), ['marketplace']);
        const pending = [...catalog.plugins];
        const installed = new Set();
        while (pending.length) {
            const next = pending.findIndex((p) => p.required.every((id) => installed.has(id)));
            assert.notEqual(next, -1, 'unresolved dependency');
            const [{ id, version, downloads }] = pending.splice(next, 1);
            const { file } = downloads[driver];
            assert.equal(file, `packages/${driver}/${id}-${version}-${driver}.zip`);
            install(cwd, id, downloads[driver]);
            installed.add(id);
            files.add(file);
        }
        const migrations = join(cwd, 'plugins/dict/database/migrations');
        const schema = readdirSync(migrations).find((file) => file.endsWith('_create_dict_tables.sql'));
        assert.ok(readFileSync(join(migrations, schema), 'utf8').includes(sql), driver);
    }
    assert.equal(files.size, catalog.plugins.length * 3);
});
