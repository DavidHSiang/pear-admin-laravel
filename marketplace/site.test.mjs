import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { chromium } from '../tools/reference/node_modules/playwright-core/index.mjs';

const site = new URL('../public/marketplace/', import.meta.url);
const index = process.env.MARKET_TEST_URL || new URL('index.html', site).href;
const data = JSON.parse(readFileSync(new URL('catalog.json', site)));

async function verifyDownload(page, anchor, expected) {
    const [download] = await Promise.all([page.waitForEvent('download'), anchor.click()]);
    assert.equal(await download.failure(), null);
    assert.equal(download.suggestedFilename(), expected.file.split('/').pop());
    assert.equal(
        createHash('sha256')
            .update(readFileSync(await download.path()))
            .digest('hex'),
        expected.sha256,
    );
}

test('catalog and embedded market deliver the same package for the selected database', async (t) => {
    const browser = await chromium.launch();
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 1280, height: 820 } });
    page.setDefaultTimeout(6000);
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    const dict = data.plugins.find((p) => p.id === 'dict');
    await page.goto(index);
    assert.equal(await page.locator('.plugin').count(), data.plugins.length);
    await page.getByRole('button', { name: /扩展工具/ }).click();
    await page.locator('[href="#plugin/realip"]').click();
    await page.locator('#details [href="#plugin/log"]').click();
    await page.getByRole('heading', { name: '日志管理' }).waitFor();
    await page.locator('.back').click();
    const search = page.getByRole('searchbox');
    await search.fill('missing123');
    await page.getByRole('button', { name: '清除筛选' }).click();
    await search.blur();
    await page.keyboard.press('/');
    await page.keyboard.type('DICT');
    assert.equal(await page.locator('.plugin').count(), 1);
    await page.locator('.toolbar select').selectOption('sqlite');
    await verifyDownload(page, page.locator('.plugin .download'), dict.downloads.sqlite);
    await page.locator('.plugin .title').click();
    await page.locator('#details select').selectOption('mysql');
    assert.equal(await page.locator('.digest').textContent(), dict.downloads.mysql.sha256);
    await verifyDownload(page, page.locator('#details .download'), dict.downloads.mysql);
    await page.locator('.connect').click();
    await verifyDownload(page, page.locator('.connection .download'), data.connector);

    await page.goto(index + '?db=sqlite&embed=1');
    assert.equal(await page.locator('.toolbar select').inputValue(), 'sqlite');
    assert.ok(await page.locator('.toolbar select').isDisabled());
    await page.locator('[href="#plugin/dict"]').click();
    await verifyDownload(page, page.locator('#details .download'), dict.downloads.sqlite);
    assert.ok(await page.locator('#details select').isDisabled());
    await page.goto(index + '?db=postgres&embed=1');
    await search.fill('dict');
    await page.reload();
    assert.ok(await page.locator('.toolbar select').isDisabled());
    assert.equal(await page.locator('.toolbar select').inputValue(), 'postgres');
    for (const width of [320, 375, 768, 1024]) {
        await page.setViewportSize({ width, height: 820 });
        for (const fragment of ['', '#plugin/realip', '#connect', '#guide']) {
            await page.goto(index + fragment);
            await page.waitForFunction(
                () => document.querySelector('h1').isConnected && document.querySelector('#plugins').children.length,
            );
            assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), width, fragment);
        }
    }
    assert.deepEqual(errors, []);
});
