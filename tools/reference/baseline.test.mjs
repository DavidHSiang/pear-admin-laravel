import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const baseline = fileURLToPath(new URL('./baseline', import.meta.url));

test('reset rejects an unexpected source before reserving ports or opening a database', t => {
    const dir = realpathSync(mkdtempSync(join(tmpdir(), 'pear-reset-test-')));
    t.after(() => rmSync(dir, { recursive: true, force: true }));
    const env = { ...process.env, REF_ARCHIVE_ROOT: join(dir, 'archive') };
    const allocate = spawnSync(baseline, ['new-batch'], { env, encoding: 'utf8' });
    assert.equal(allocate.status, 0, allocate.stderr);
    const batch = allocate.stdout.trim();
    const run = join(dir, 'runs', batch);
    const repo = join(run, 'upstream.git');
    assert.equal(spawnSync('git', ['init', '--bare', repo]).status, 0);
    assert.equal(spawnSync('git', ['-C', repo, 'remote', 'add', 'origin', dir]).status, 0);
    for (const command of ['reset-rust', 'reset-flask']) {
        const result = spawnSync(baseline, [command, batch], { env, encoding: 'utf8' });
        assert.notEqual(result.status, 0);
        assert.match(result.stderr, /Unexpected upstream remote/);
        assert.equal(existsSync(join(run, 'ports.json')), false);
        assert.equal(existsSync(join(run, 'rust')), false);
    }
});
