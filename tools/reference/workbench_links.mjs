// node tools/reference/workbench_links.mjs --record | --check
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { contextOptions, launchChromium } from './capture.mjs';

const [profile, flask, rust, privateDir, output] = process.argv.slice(2);
const observationMs = 500;
const batch = '20261212T204225Z-97eda740-001';

// Give the unmodified journey runner a private entry point, keeping its source
// checks, disposable databases, identity fixtures and shutdown logic intact.
if (profile !== 'default') {
    assert(['--record', '--check'].includes(profile));
    execFileSync('python3', ['-B', '-c', `
import json, os, sys, tempfile
from pathlib import Path
import parity_authenticated as runner
os.umask(0o077)
mode, batch = sys.argv[1:]
reference = runner.ROOT / 'docs/reference/workbench-links.json'
with tempfile.TemporaryDirectory(dir=runner.LOCAL, prefix='workbench-') as folder:
    runner.TOOLS = Path(folder)
    (runner.TOOLS / 'parity_journeys.mjs').symlink_to(Path('workbench_links.mjs').resolve())
    sys.argv = ['replay', '--batch', batch, '--journeys', '--profiles', 'default', '--output', folder]
    runner.main()
    observed = json.loads((runner.TOOLS / 'default/workbench-links.json').read_text())
    observed['commit'] = runner.fixture.COMMIT
    if mode == '--record':
        runner.fixture.write_json(reference, observed)
    else:
        runner.fixture.check(observed == json.loads(reference.read_text()), 'Workbench observations differ')
print('SHELL-04 workbench-links.json OK')
`, profile, batch], { cwd: new URL('.', import.meta.url), stdio: 'inherit', env: { ...process.env, CARGO_NET_OFFLINE: 'true' } });
} else {
    const browser = await launchChromium();
    try {
        const result = { batch, browser: browser.version(), observationMs, externalRequests: 'blocked' };
        for (const [name, origin] of Object.entries({ flask, rust })) {
            assert(/^http:\/\/(127\.0\.0\.1|localhost):\d+$/.test(origin));
            const context = await browser.newContext({ ...contextOptions(), serviceWorkers: 'block' });
            const accounts = JSON.parse(await readFile(join(privateDir, name + '-session-fixture.json'), 'utf8'));
            await context.addCookies([{ ...accounts.admin, url: origin, httpOnly: true }]);
            await context.route('**/*', r => new URL(r.request().url()).origin === origin ? r.continue() : r.abort());
            result[name] = await inspect(await context.newPage(), origin);
            await context.close();
        }
        assert.deepEqual(result.flask, result.rust);
        await writeFile(join(output, 'workbench-links.json'), JSON.stringify(result));
    } finally { await browser.close(); }
}

async function inspect(page, origin) {
    page.setDefaultTimeout(9000);
    const configs = page.waitForResponse(origin + '/system/rights/configs');
    const messages = page.waitForResponse(origin + '/system/rights/message');
    assert.equal((await page.goto(origin + '/')).status(), 200);
    const { links } = await (await configs).json();
    const { data } = await (await messages).json();
    await page.locator('.loader-wrapper').waitFor({ state: 'hidden' });
    await page.waitForLoadState('networkidle');
    const center = page.locator('.pear-message-center');
    await page.locator('.message .notice').click();
    const tabs = center.locator('.layui-tab-title li');
    const names = await tabs.allTextContents();
    assert.deepEqual(names, ['通知', '消息', '代办']);
    assert.deepEqual(data.map(group => group.children.length), [5, 5, 0]);
    const groups = [];
    const events = [];
    page.on('request', request => {
        if (['xhr', 'fetch', 'document'].includes(request.resourceType())) events.push(request.resourceType());
    });
    page.on('dialog', dialog => { events.push(dialog.type()); return dialog.dismiss(); });
    page.on('popup', () => events.push('popup'));
    page.on('framenavigated', () => events.push('navigation'));
    const overlays = '.layui-layer, [role=alert], [role=dialog]';
    await page.evaluate(selector => {
        window.workbenchOverlay = false;
        new MutationObserver(records => {
            for (const { addedNodes } of records) for (const node of addedNodes) {
                if (node.matches?.(selector) || node.querySelector?.(selector)) window.workbenchOverlay = true;
            }
        }).observe(document.body, { childList: true, subtree: true });
    }, overlays);
    for (const [i, title] of names.entries()) {
        await tabs.nth(i).click();
        assert.equal(await center.locator('.layui-tab-title .layui-this').innerText(), title);
        assert.equal(data[i].title, title);
        assert.equal(await center.locator('.layui-tab-item.layui-show').count(), 1);
        const items = center.locator('.layui-tab-item.layui-show .message-item');
        const samples = await items.locator('div:first-of-type').allInnerTexts();
        assert.deepEqual(samples, data[i].children.map(c => c.title));
        const clicked = [];
        for (const [j, text] of samples.entries()) {
            events.length = 0;
            const before = await center.innerText();
            await items.nth(j).click();
            await page.waitForTimeout(observationMs);
            assert.deepEqual(events, []);
            assert(await center.isVisible());
            assert.equal(await center.innerText(), before);
            assert.equal(await page.evaluate(() => window.workbenchOverlay), false);
            assert.equal(await page.locator(overlays).count(), 0);
            clicked.push(text);
        }
        groups.push({ title, clicked, feedback: clicked.length ? '面板内容保持不变，无弹层、跳转、新窗口或数据请求' : '空列表' });
    }
    await page.locator('.setting').click();
    const panel = page.locator('.layui-layer-content');
    await panel.locator('[name=footer]').waitFor({ state: 'attached' });
    const theme = { configured: links.map(({ title, href }) => ({ title, href })), styles: { menu: [], header: [] } };
    theme.destinations = await panel.locator('a[href]:not([href^="javascript:"])').evaluateAll(nodes => nodes.map(n => n.href));
    assert.equal(links.length, 3);
    for (const { title } of links) assert.equal(await panel.getByText(title).count(), 0);
    for (const selection of await panel.locator('li:has(a[data-skin])').all()) {
        await selection.click();
        assert.match(await selection.getAttribute('class'), /layui-this/);
        const menu = await selection.getAttribute('data-select-bgcolor');
        if (menu) theme.styles.menu.push(menu);
        else theme.styles.header.push(await selection.getAttribute('data-select-header'));
    }
    assert.equal(theme.styles.menu.length, 2);
    assert.equal(theme.styles.header.length, 3);
    const footer = page.locator('.layui-footer');
    const initiallyVisible = await footer.isVisible();
    await panel.locator('[name=footer] + div').click();
    await page.locator('.layui-layer-shade').click({ position: { x: 8, y: 8 } });
    await panel.waitFor({ state: 'hidden' });
    const anchors = footer.locator('a');
    for (const a of await anchors.all()) await a.click({ trial: true });
    const destinations = await anchors.evaluateAll(nodes => nodes.map(a => ({ text: a.innerText, href: a.href, target: a.target })));
    assert.equal(destinations.length, 2);
    return { groups, theme, footer: { initiallyVisible, destinations, action: '仅检查可点击性，未打开页面' } };
}
