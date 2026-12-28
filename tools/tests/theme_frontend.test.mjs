// Run with node --test tools/tests/theme_frontend.test.mjs after installing tools/reference's Playwright.
// Offline CSS/JS integration. The home template uses fixture links. Plugin fixtures keep real template
// shells, selected fragments and production styles while replacing dynamic records and app scripts.
// The docs reader also runs its original JavaScript to exercise saved preferences on both sides.
// The cinema React mount uses a small static render of its navigation. No requests leave Playwright.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { test } from 'node:test';
import { chromium } from '../reference/node_modules/playwright-core/index.mjs';

const root = resolve(import.meta.dirname, '../..');
const read = (path) => readFileSync(path, 'utf8');
const origin = 'http://127.0.0.1:43187';
const assets = '/static/system/frontend/theme';
const enabled = {
    enabled: true,
    id: 'orchard',
    scope: 'visitor',
    settings: { mode: 'system' },
    theme: {
        light: { primary: '#065A44', onPrimary: '#FFFFFF' },
        dark: {
            primary: '#84E7CF',
            onPrimary: '#15223A',
            background: '#101820',
            surface: '#203040',
            text: '#FAFBFC',
            muted: '#CBD5E1',
        },
        layout: {
            navigation: 'center',
            homepage: 'split',
            listing: 'magazine',
            detail: 'aside',
            width: 1024,
            radius: 13,
        },
    },
};
const shell = (name) => join(root, 'resources/views', name + '.html');
const fixtures = [
    { name: 'home', template: shell('frontend/home') },
    { name: 'account', template: shell('account/index'), panel: 'section.identity' },
    { name: 'photo', view: 'gallery', list: '.wall' },
    { name: 'photo', view: 'gallery_detail', detail: '.shell.detail' },
    { name: 'content', view: 'blog', list: '.feed' },
    { name: 'content', view: 'blog', detail: '.reading' },
    { name: 'docs', view: 'reader' },
    { name: 'membership', view: 'shop', panel: '.plan' },
    { name: 'membership', view: 'account', panel: 'main article' },
    { name: 'oauth2', view: 'account', panel: 'section' },
    { name: 'cinema', view: 'discovery' },
];

function fragment(template, start, end) {
    const from = template.indexOf(start);
    const to = template.indexOf(end, from + start.length);
    assert.ok(from >= 0 && to > from, 'Update fixture for ' + start);
    return template.slice(from, to + end.length);
}

function content(fixture, source, folder) {
    switch (fixture.name) {
        case 'home':
            return fragment(source, '<header', '</footer>')
                .replaceAll('{{ name }}', '梨园')
                .replace(
                    /\{% for link in links %\}.*?\{% endfor %\}/,
                    '<a href="/blog">文章</a><a href="/photos">图库</a><a href="/cinema/">影厅</a><a href="/membership/plans">会员中心</a>',
                );
        case 'photo': {
            if (fixture.detail)
                return (
                    fragment(source, '<main class="shell detail"', '<h1>{{ item.title }}</h1>') + '</section></main>'
                );
            const card = fragment(source, '<a class="work"', '</a>');
            return '<main class="shell"><div class="wall">' + card.repeat(4) + '</div></main>';
        }
        case 'content': {
            if (fixture.detail)
                return '<main>' + fragment(source, '<article class="reading">', '</article>') + '</main>';
            const story = fragment(source, '<article class="story', '</article>').replace(
                /\{% if lead %\} lead\{% endif %\}/,
                '',
            );
            return (
                '<main><div class="columns"><section class="feed">' +
                story.repeat(4) +
                '</section><aside class="indexes">分类</aside></div></main>'
            );
        }
        case 'account':
            return (
                fragment(source, '<header>', '</header>') +
                '<main>' +
                fragment(source, '<section class="identity">', '</section>') +
                '</main>'
            );
        case 'docs':
            return (
                fragment(source, '<header class="reader-bar">', '</header>')
                    .replace(/<span class="logo[\s\S]*?alt="">/, '')
                    .replace(/{{ glyph\('\w+'\) }}/g, '<svg class="icon"></svg>') +
                '<div class="reader-grid"><nav class="chapters" id="chapters">文档</nav><main id="article">' +
                fragment(source, '<article class="docs-prose">', '</article>').replace(
                    '{{ html|safe }}',
                    '<h2>安装</h2><p>开发文档</p>',
                ) +
                '</main></div>' +
                fragment(source, '<dialog id="finder"', '</dialog>')
            );
        case 'membership': {
            if (fixture.view === 'account')
                return fragment(source, '<header>', '</header>') + '<main><article><h1>会员资料</h1></article></main>';
            const plans = read(join(folder, 'plans.html'));
            const card = fragment(plans, '<article class="plan">', '</article>').replace(
                /\{% if plan.benefits %\}[\s\S]*?(?=\{% if verified %\})/,
                '',
            );
            return (
                fragment(source, '<header', '</header>') +
                '<main class="store"><div class="plans">' +
                card +
                '</div></main>'
            );
        }
        case 'oauth2':
            return (
                fragment(source, '<header>', '</header>') +
                '<main>' +
                fragment(source, '<section><h2>先设置本站密码', '</section>') +
                '</main>'
            );
        case 'cinema':
            return '<div id="cinema"><header class="mast"><div class="navwrap"><a class="brand" href="/cinema/">远幕影厅</a></div></header></div>';
    }
}

function documentFor(fixture, template) {
    const source = read(template);
    const body = content(fixture, source, dirname(template));
    const markup = fragment(source, '<!doctype html>', '<body');
    const head = fixture.name === 'docs' ? markup : markup.replace(/<script[^>]*><\/script>/g, '');
    const page =
        head.replace(
            '</head>',
            '<script src="/frontend/theme/current.js"></script><link rel="stylesheet" href="' +
                assets +
                '.css"><script src="' +
                assets +
                '.js"></script></head>',
        ) +
        source.match(/<body([^>]*)>/)[1] +
        '>' +
        body +
        '</body></html>';
    return page
        .replace(/\{%[\s\S]*?%\}/g, '')
        .replace(
            /{{ (?:picture\.thumbnail|item\.image|(?:item|article)\.cover) }}/g,
            '/static/system/admin/images/logo-vue.png',
        )
        .replace(/{{ (?:picture|item)\.(?:width|height) }}/g, '240')
        .replace(/{{.*?}}/g, '梨园');
}

const styles = (page, selector, prop) =>
    page
        .locator(selector)
        .first()
        .evaluate((el, key) => getComputedStyle(el)[key], prop);
const columns = async (page, selector) => (await styles(page, selector, 'gridTemplateColumns')).split(' ').length;
const noOverflow = async (page) =>
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), page.viewportSize().width);

test('public themes apply to plugin documents independently of admin mode', async (t) => {
    const browser = await chromium.launch({ chromiumSandbox: true });
    t.after(() => browser.close());
    for (const fixture of fixtures) {
        const { name, view, panel, list, detail } = fixture;
        const project = resolve(root, '../pear-' + (name === 'photo' ? 'gallery' : name));
        const template = fixture.template ?? join(project, 'resources/views/plugins', name, view + '.html');
        const skip = name !== 'home' && !existsSync(template) ? 'Missing optional frontend template ' + name : false;
        await t.test([name, view, list, detail].filter(Boolean).join(' '), { skip }, async (sub) => {
            const page = await browser.newPage({ colorScheme: 'light', viewport: { width: 1440, height: 850 } });
            sub.after(() => page.close());
            page.setDefaultTimeout(3500);
            const errors = [];
            page.on('pageerror', (e) => errors.push(e.message));
            const html = documentFor(fixture, template);
            let snapshot = { enabled: false };
            let scripts = 0;
            const refresh = async (value) => {
                snapshot = value;
                const before = scripts;
                await page.evaluate(() => window.PearFrontend.refresh());
                assert.equal(scripts, before + 1, 'each refresh loads the same-origin snapshot script');
            };
            await page.route('**/*', (route) => {
                const url = new URL(route.request().url());
                assert.equal(url.origin, origin);
                const path = url.pathname;
                if (path === '/')
                    return route.fulfill({
                        contentType: 'text/html; charset=utf-8',
                        body: html,
                        headers: {
                            'Content-Security-Policy':
                                "default-src 'none'; img-src 'self'; style-src 'self'; script-src 'self'; base-uri 'none'; form-action 'self'",
                        },
                    });
                if (path === '/frontend/theme/current.js') {
                    assert.equal(route.request().resourceType(), 'script');
                    scripts++;
                    return route.fulfill({
                        contentType: 'application/javascript',
                        body: 'window.PearFrontendSnapshot=' + JSON.stringify(snapshot) + ';',
                    });
                }
                if (path.startsWith('/static/') && /\.(css|js|png)$/.test(path)) {
                    const file = join(path.startsWith('/static/system/') ? root : project, 'public', path);
                    if (existsSync(file)) return route.fulfill({ path: file });
                }
                errors.push(path);
                return route.abort();
            });
            const nativeReaderMode = () => page.locator('html').getAttribute('data-theme');
            const readerToggle = page.locator('.reader-bar .theme');
            if (name === 'docs') await page.addInitScript(() => localStorage.setItem('pear.docs.theme', 'dark'));
            await page.goto(origin);
            if (name === 'docs') assert.equal(await nativeReaderMode(), 'dark');
            assert.ok(
                await page.evaluate(() =>
                    [...document.styleSheets].some((sheet) => sheet.href.endsWith('/frontend/theme.css')),
                ),
            );
            const dataset = () => page.locator('html').getAttribute('data-pear-mode');
            const original = await styles(page, 'body', 'backgroundColor');
            assert.equal(await dataset(), null);
            await page.evaluate(() => localStorage.setItem('pear:ui:visitor:orchard:appearance', 'dark'));
            await refresh(enabled);
            assert.equal(await dataset(), 'light');
            if (name === 'cinema') {
                assert.equal(await styles(page, '.mast', 'backgroundColor'), 'rgb(255, 255, 255)');
                assert.equal(await styles(page, '.brand', 'color'), 'rgb(33, 48, 66)');
            }
            if (name === 'home') {
                assert.equal(await columns(page, '[data-pear-slot=homepage]'), 2);
                await page.getByRole('button', { name: '切换到深色' }).click();
                await page.reload();
            } else if (name === 'docs') {
                assert.equal(await nativeReaderMode(), 'light');
                await readerToggle.click();
                assert.equal(await nativeReaderMode(), 'dark');
                await readerToggle.click();
                assert.equal(await nativeReaderMode(), 'light');
                assert.equal(await page.evaluate(() => localStorage.getItem('pear.docs.theme')), 'dark');
                await readerToggle.click();
            } else {
                await page.evaluate(() => window.PearFrontend.mode('dark'));
            }
            assert.equal(await dataset(), 'dark');
            assert.equal(await styles(page, 'body', 'backgroundColor'), 'rgb(16, 24, 32)');
            if (name === 'cinema') assert.equal(await styles(page, '.mast', 'backgroundColor'), 'rgb(32, 48, 64)');
            if (panel) assert.equal(await styles(page, panel, 'backgroundColor'), 'rgb(32, 48, 64)');
            if (name === 'docs') assert.equal(await styles(page, '.docs-prose', 'color'), 'rgb(250, 251, 252)');
            if (view === 'shop') {
                for (const selector of ['.plan-action button', '.cta']) {
                    assert.equal(await styles(page, selector, 'backgroundColor'), 'rgb(132, 231, 207)');
                    assert.equal(await styles(page, selector, 'color'), 'rgb(21, 34, 58)');
                }
            }
            if (list) {
                assert.equal(await columns(page, list), 2);
                assert.equal(await styles(page, list + ' > :first-child', 'gridColumnEnd'), '-1');
                await refresh({ ...enabled, settings: { listing: 'list' } });
                assert.equal(await columns(page, list), 1);
            }
            if (detail) {
                if (name === 'photo') assert.equal(await columns(page, detail), 2);
                await refresh({ ...enabled, settings: { detail: 'article' } });
                const width = await page.locator(detail).evaluate((el) => el.offsetWidth);
                assert.ok(width <= 780);
                await refresh({ ...enabled, settings: { detail: 'wide' } });
                const wide = await page.locator(detail).evaluate((el) => el.offsetWidth);
                assert.equal(wide, enabled.theme.layout.width);
            }
            for (const width of [360, 320]) {
                await page.setViewportSize({ width, height: 740 });
                await noOverflow(page);
            }
            await refresh({ ...enabled, settings: { allowPersonal: false, mode: 'light' } });
            await page.evaluate(() => window.PearFrontend.mode('dark'));
            assert.equal(await dataset(), 'light');
            await noOverflow(page);
            if (name === 'docs')
                assert.equal(
                    await readerToggle.isVisible(),
                    false,
                    'The original reader control must be hidden when personal preferences are disabled',
                );
            await refresh({ ...enabled, scope: 'another-visitor' });
            assert.equal(await dataset(), 'light');
            await page.emulateMedia({ colorScheme: 'dark' });
            await page.waitForSelector('html[data-pear-mode=dark]');
            await page.emulateMedia({ colorScheme: 'light' });
            if (name === 'home') {
                await refresh({
                    ...enabled,
                    settings: { allowPersonal: false, homepage: 'compact', footer: 'hidden' },
                });
                assert.equal(await page.locator('[data-pear-mode-toggle]').isVisible(), false);
                assert.equal(await page.locator('footer').isVisible(), false);
                assert.equal(await page.locator('.pear-orchard').isVisible(), false);
                snapshot = { enabled: false };
                const reload = page.waitForEvent('framenavigated');
                await page.evaluate(() =>
                    window.dispatchEvent(new StorageEvent('storage', { key: 'pear:theme:revision' })),
                );
                await reload;
                await page.waitForLoadState('load');
                assert.equal(await dataset(), null);
            } else {
                await refresh({ enabled: false });
                assert.equal(await dataset(), null);
                assert.equal(await styles(page, 'body', 'backgroundColor'), original);
                assert.equal(
                    await page.evaluate(() => document.documentElement.style.getPropertyValue('--pear-primary')),
                    '',
                );
            }
            if (name === 'docs') {
                assert.equal(await nativeReaderMode(), 'dark');
                await readerToggle.click();
                assert.equal(await nativeReaderMode(), 'light');
                assert.equal(await page.evaluate(() => localStorage.getItem('pear.docs.theme')), 'light');
                await refresh({ enabled: false });
                assert.equal(await nativeReaderMode(), 'light');
                await refresh(enabled);
                await refresh({ enabled: false });
                assert.equal(await nativeReaderMode(), 'light');
            }
            assert.equal(await page.evaluate(() => localStorage.getItem('pear:ui:visitor:orchard:appearance')), 'dark');
            assert.deepEqual(errors, []);
        });
    }
});
