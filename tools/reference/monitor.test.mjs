import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { chromium } from 'playwright-core';
import { contextOptions } from './capture.mjs';

const view = name => readFile(new URL('../../resources/views/system/' + name + '.html', import.meta.url), 'utf8');
const gb = 1024 ** 3;
const disk = { device: '/dev/disk3s1s1', fstype: 'apfs', total: 460.43 * gb, free: 17.57 * gb, used: 442.86 * gb, percent: 96.2 };
const longName = '/dev/mapper/data-volume-' + '0123456789abcdef'.repeat(4);

test('disk names, percentages and detail buttons fit the monitor card across widths and polls', async t => {
    const browser = await chromium.launch({ chromiumSandbox: true });
    t.after(() => browser.close());
    const page = await browser.newPage({ ...contextOptions(), deviceScaleFactor: 2 });
    await page.addInitScript(() => localStorage.setItem('theme-color-color', '#5fb878'));
    page.setDefaultTimeout(10000);
    const html = (await view('monitor'))
        .replace("{% include 'system.common.header' %}", await view('common/header'))
        .replace("{% include 'system.common.footer' %}", await view('common/footer'))
        .replace(/{%.*?%}|{{.*?}}/g, '');
    let polls = 0;
    await page.route('**/*', route => {
        const { pathname } = new URL(route.request().url());
        if (pathname === '/system/monitor/') return route.fulfill({ contentType: 'text/html', body: html });
        if (pathname === '/system/monitor/polling') {
            const percent = ++polls === 1 ? 96.2 : 96.3;
            return route.fulfill({ json: { data: {
                basic_info: {}, cpu_percent_per_core: [], disk_partitions_list: [
                    { ...disk, percent }, { ...disk, device: '/dev/disk3s6' },
                    { ...disk, device: longName, fstype: 'ext4', percent: 100, used: disk.total, free: 0 },
                ],
            } } });
        }
        if (pathname.startsWith('/static/') || pathname === '/pear-csrf.js') {
            return route.fulfill({ path: new URL('../../public' + pathname, import.meta.url).pathname });
        }
        return route.abort();
    });
    await page.goto('http://localhost/system/monitor/');
    const card = page.locator('#disk-info-card');
    const partitions = card.locator('.disk-partition');
    await partitions.nth(2).waitFor();
    assert.deepEqual(await partitions.locator('strong').allTextContents(), [disk.device, '/dev/disk3s6', longName]);
    assert.deepEqual(await partitions.first().locator('dd').allTextContents(), ['apfs', '460.43GB', '17.57GB', '442.86GB']);
    for (const width of [1066, 1440, 1120, 992, 390, 320]) {
        await page.setViewportSize({ width, height: 900 });
        await page.locator('body').evaluate((body, dark) => body.classList.toggle('pear-admin-dark', dark), width === 390);
        if (width === 390) {
            await page.waitForFunction(() => {
                const button = document.querySelector('.disk-partition button');
                return getComputedStyle(button).color === getComputedStyle(button.parentElement).color;
            });
        }
        const fits = await partitions.evaluateAll(rows => rows.every(row => {
            const rect = selector => row.querySelector(selector).getBoundingClientRect();
            const ring = rect('.progress-ring');
            const value = rect('.progress-text');
            return row.scrollWidth <= row.clientWidth && rect('strong').right < rect('button').left
                && rect('button').bottom < ring.top && value.width < ring.width * .82
                && (ring.right < rect('dl').left || ring.bottom < rect('dl').top)
                && [...row.querySelectorAll('dd')].every(dd => dd.clientHeight <= parseFloat(getComputedStyle(dd).lineHeight)
                    && dd.scrollWidth <= dd.clientWidth);
        }));
        assert.ok(fits, 'Overlapping disk content at ' + width + 'px');
    }
    await card.getByText('96.3%', { exact: true }).waitFor();
    await partitions.nth(2).getByRole('button', { name: '查看详情' }).click();
    await page.locator('.layui-layer-content').getByText('分区类型: ext4').waitFor();
});
