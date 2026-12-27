// Keep the published v2.0.4 snapshot immutable. Bundle only reviewed line changes
// for offline and crates.io builds. Run from the repository root after host edits.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { strict as assert } from 'node:assert';

const snapshot = readFileSync('tools/cargo/templates.rs', 'utf8').match(/const SNAPSHOT: &str = "(\w+)"/)[1];
const manifest = new Map(
    readFileSync('tools/scaffold/templates.sha256', 'utf8')
        .trim()
        .split('\n')
        .map((line) => line.split('  ').reverse()),
);
const files = [
    '.gitignore',
    'Cargo.lock',
    'Cargo.toml',
    'database/migrations/2026_12_28_000001_theme_permissions.rs',
    'database/seeders/mod.rs',
    'database/seeders/themes.rs',
    'src/console/pear_admin.rs',
    'public/static/system/admin/css/theme.css',
    'public/static/system/admin/css/theme-manager.css',
    'public/static/system/admin/js/theme-manager.js',
    'public/static/system/admin/js/theme-runtime.js',
    'public/static/system/component/pear/module/admin.js',
    'resources/js/pages/PearLogin.tsx',
    'resources/pear/seed.json',
    'resources/views/system/analysis/main.html',
    'resources/views/system/common/footer.html',
    'resources/views/system/common/header.html',
    'resources/views/system/index.html',
    'resources/views/system/theme/main.html',
    'resources/views/system/user/center.html',
    'src/http/handlers/mod.rs',
    'src/http/handlers/pear.rs',
    'src/http/handlers/pear_auth.rs',
    'src/http/handlers/pear_policy.rs',
    'src/http/handlers/themes.rs',
    'src/lib.rs',
    'src/plugins/data.rs',
    'src/routes/web.rs',
    'tests/themes.rs',
];
const digest = (text) => createHash('sha256').update(text).digest('hex');
const git = (...args) => execFileSync('git', args, { encoding: 'utf8' });
const overlay = {};
for (const file of files) {
    const source = readFileSync(file, 'utf8');
    const changes = [];
    if (manifest.has(file)) {
        const base = git('show', snapshot + ':' + file);
        assert.equal(digest(base), manifest.get(file), file);
        if (source === base) continue;
        const diff = git('diff', '--no-ext-diff', '--no-color', '-U0', snapshot, '--', file);
        const lines = source.match(/[^\n]*\n|[^\n]+$/g);
        for (const m of diff.matchAll(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm)) {
            const start = Number(m[1]) - (m[2] === '0' ? 0 : 1);
            const after = Number(m[3]) - 1;
            changes.push([start, Number(m[2] ?? 1), lines.slice(after, after + Number(m[4] ?? 1)).join('')]);
        }
        const old = base.match(/[^\n]*\n|[^\n]+$/g);
        for (const [start, count, insert] of changes.toReversed()) old.splice(start, count, insert);
        assert.equal(old.join(''), source, file);
    } else {
        changes.push([0, 0, source]);
    }
    overlay[file] = { sha256: digest(source), changes };
}
const path = 'tools/cargo/templates/theme.delta';
const text = JSON.stringify(overlay, null, 2) + '\n';
if (process.argv.includes('--check'))
    assert.ok(readFileSync(path, 'utf8') === text, 'Run node tools/scaffold/theme-templates.mjs');
else writeFileSync(path, text);
