import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFile, writeFile, lstat, realpath, mkdtemp, rename, rm } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { inflateSync } from 'node:zlib';
import { chromium } from 'playwright-core';

const SOURCE = '97eda740fee635740f145757a6ced9488f9e6174';
const VERSION = '148.0.7778.96';
const LOGIN = '/system/passport/login';
const CAPTCHA = '/system/passport/getCaptcha';
const DESKTOP = { width: 1440, height: 900 };

export const contextOptions = (viewport = DESKTOP) => ({
    viewport, deviceScaleFactor: 1, locale: 'zh-CN', timezoneId: 'Asia/Shanghai',
    isMobile: false, hasTouch: false, colorScheme: 'light',
});

export async function launchChromium() {
    const browser = await chromium.launch({ headless: false, chromiumSandbox: true });
    if (browser.version() !== VERSION) {
        const observed = browser.version();
        await browser.close();
        throw new Error(`Expected Chromium ${VERSION}, found ${observed}`);
    }
    return browser;
}

function origin(value) {
    const url = new URL(value);
    assert(url.protocol === 'http:' && ['127.0.0.1', 'localhost', '[::1]'].includes(url.hostname),
        'Expected a local HTTP service');
    assert(url.port && url.pathname === '/' && !url.search && !url.hash && !url.username && !url.password,
        'Expected the service root with an explicit port');
    return url.origin;
}

const digest = (bytes) => createHash('sha256').update(bytes).digest('hex');
const json = (value) => JSON.stringify(value, null, 2) + '\n';

// Record only known guest endpoints and built assets. Query values, request bodies,
// cookies and headers never enter the exported network record.
export function recordResponses(page, service, base, records, routeForPath, allowedQueryFields = []) {
    const safePath = (value) => {
        const url = new URL(value, base);
        if (url.origin !== base) return null;
        const path = routeForPath(url.pathname);
        assert(!path || (path.startsWith('/') && !/[?#%\\\s]/.test(path)), 'Expected a sanitized route');
        return path;
    };
    page.on('response', (response) => {
        const path = safePath(response.url());
        if (!path) return;
        const headers = response.headers();
        const entry = { service, method: response.request().method(), path, status: response.status() };
        const query = new URL(response.url()).searchParams;
        const fields = allowedQueryFields.filter(name => query.has(name));
        if (fields.length) entry.query_fields = fields;
        if (headers['content-type']) entry.mime = headers['content-type'].split(';')[0];
        if (headers.location) entry.redirect_to = safePath(headers.location);
        records.push(entry);
    });
}

function recordGuestResponses(page, service, base, records) {
    const routes = service === 'flask' ? ['/', LOGIN, CAPTCHA] : ['/', '/api/version'];
    const prefix = service === 'flask' ? '/static/system/' : '/build/assets/';
    recordResponses(page, service, base, records, path => {
        if (routes.includes(path)) return path;
        if (path.startsWith(prefix) && /^[A-Za-z0-9_./-]+\.(?:css|js|svg|png|webp|ico|gif|jpe?g|woff2?|ttf)$/i.test(path)) return path;
        return null;
    });
}

const loginFontSamples = {
    latin: '.top-log-title span', chinese: '.top-desc', icon: '.layui-icon-username',
};

export async function renderedFonts(page, selectors = loginFontSamples) {
    const session = await page.context().newCDPSession(page);
    try {
        await session.send('DOM.enable');
        await session.send('CSS.enable');
        const { root } = await session.send('DOM.getDocument');
        const samples = {};
        for (const [name, selector] of Object.entries(selectors)) {
            const { nodeId } = await session.send('DOM.querySelector', { nodeId: root.nodeId, selector });
            assert(nodeId, `Missing font sample: ${selector}`);
            const { node } = await session.send('DOM.describeNode', { nodeId, depth: 1 });
            const ids = [nodeId, ...(node.pseudoElements ?? []).map((n) => n.nodeId).filter(Boolean)];
            const fonts = new Map();
            for (const id of ids) {
                const result = await session.send('CSS.getPlatformFontsForNode', { nodeId: id });
                for (const f of result.fonts) {
                    if (f.glyphCount) fonts.set(f.postScriptName || f.familyName, f);
                }
            }
            assert(fonts.size, `Chromium reported no rendered font for ${selector}`);
            samples[name] = { selector, fonts: [...fonts.values()] };
        }
        return samples;
    } finally {
        await session.detach();
    }
}

export async function displayEnvironment(page, viewport = DESKTOP, selectors = loginFontSamples) {
    const settings = await page.evaluate(() => ({
        viewport: { width: innerWidth, height: innerHeight }, dpr: devicePixelRatio,
        zoom: visualViewport.scale, locale: navigator.language,
        timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
        touch_points: navigator.maxTouchPoints, user_agent: navigator.userAgent,
        color_scheme: matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark',
    }));
    assert.deepEqual(settings.viewport, viewport);
    for (const [key, expected] of Object.entries({
        dpr: 1, zoom: 1, locale: 'zh-CN', timezone: 'Asia/Shanghai', touch_points: 0, color_scheme: 'light',
    })) assert.equal(settings[key], expected, `Browser setting: ${key}`);
    assert(!/Mobile|HeadlessChrome/.test(settings.user_agent));
    return { ...settings, fonts: await renderedFonts(page, selectors) };
}

function verifyRequests(entries) {
    const seen = (service, path, check) => entries.some(e =>
        e.service === service && e.method === 'GET' && e.path === path && check(e));
    const ok = e => e.status === 200;
    assert(seen('flask', '/', e => e.status >= 300 && e.status < 400 && e.redirect_to === LOGIN),
        'Missing guest root redirect');
    assert(seen('flask', LOGIN, ok) && seen('flask', CAPTCHA, ok), 'Missing login form or CAPTCHA response');
    assert(seen('rust', '/', ok) && seen('rust', '/api/version', ok), 'Missing Rust Welcome or version response');
}

function verifyPng(bytes) {
    assert(bytes.subarray(0, 8).equals(Buffer.from('89504e470d0a1a0a', 'hex')), 'Expected PNG');
    assert.equal(bytes.toString('ascii', 12, 16), 'IHDR');
    assert.equal(bytes.readUInt32BE(16), DESKTOP.width);
    assert.equal(bytes.readUInt32BE(20), DESKTOP.height);
    assert.equal(bytes[24], 8);
    const channels = { 2: 3, 6: 4 }[bytes[25]];
    assert(channels && bytes[28] === 0, 'Expected an RGB/RGBA viewport image');
    const chunks = [];
    let ended = false;
    for (let pos = 8; pos < bytes.length;) {
        const length = bytes.readUInt32BE(pos);
        const tag = bytes.toString('ascii', pos + 4, pos + 8);
        assert(pos + 12 + length <= bytes.length, 'Incomplete PNG chunk');
        if (tag === 'IDAT') chunks.push(bytes.subarray(pos + 8, pos + 8 + length));
        pos += 12 + length;
        if (tag === 'IEND') { ended = pos === bytes.length; break; }
    }
    assert(ended && chunks.length, 'Incomplete PNG');
    const expected = DESKTOP.height * (1 + DESKTOP.width * channels);
    assert.equal(inflateSync(Buffer.concat(chunks), { maxOutputLength: expected }).length, expected);
}

async function verifySaved(dir, id, flask, rust) {
    const read = async (name) => {
        const file = join(dir, name);
        assert((await lstat(file)).isFile(), 'Expected a regular evidence file');
        return readFile(file);
    };
    const manifest = JSON.parse(await read('manifest.json'));
    assert.equal(manifest.batch_id, id);
    assert.equal(manifest.source_commit, SOURCE);
    assert.equal(manifest.environment.browser.version, VERSION);
    assert.deepEqual(manifest.origins, { flask, rust });
    assert.equal(manifest.cases.length, 1);
    const [entry] = manifest.cases;
    assert.equal(entry.case_id, 'guest-desktop');
    assert.deepEqual(entry.viewport, DESKTOP);
    for (const [key, name] of [['screenshot', 'guest-desktop.png'], ['http', 'requests.json']]) {
        assert.equal(entry[key].path, 'tracer/' + name);
        const bytes = await read(name);
        assert.equal(digest(bytes), entry[key].sha256, `Checksum mismatch: ${name}`);
        if (key === 'http') verifyRequests(JSON.parse(bytes));
        else verifyPng(bytes);
    }
    return entry.screenshot.sha256;
}

async function collect(dir, id, flask, rust, environment) {
    const browser = await launchChromium();
    try {
        const [original, target] = await Promise.all([browser.newContext(contextOptions()), browser.newContext(contextOptions())]);
        const [login, welcome, version] = await Promise.all([original.newPage(), target.newPage(), target.newPage()]);
        const requests = [];
        recordGuestResponses(login, 'flask', flask, requests);
        recordGuestResponses(welcome, 'rust', rust, requests);
        recordGuestResponses(version, 'rust', rust, requests);
        const [, , versionResponse] = await Promise.all([
            login.goto(flask), welcome.goto(rust), version.goto(rust + '/api/version'),
        ]);
        assert.equal(new URL(login.url()).pathname, LOGIN);
        assert.equal(new URL(login.url()).origin, flask);
        assert(versionResponse.ok());
        const { laravel } = await versionResponse.json();
        assert.equal(laravel, '0.3.0');
        await Promise.all([
            ...['username', 'password', 'captcha'].map(n => login.locator(`input[name="${n}"]`).waitFor()),
            login.getByRole('button', { name: /登\s*录/ }).waitFor(),
            welcome.getByRole('heading', { name: "Let's get started" }).waitFor(),
            welcome.getByText('Laravel Rust v' + laravel, { exact: true }).waitFor(),
            login.waitForFunction(() => {
                const captcha = document.querySelector('#captchaImage');
                return captcha?.complete && captcha.naturalWidth > 0;
            }),
        ]);
        await login.evaluate(() => document.fonts.ready.then(() => true));
        const observed = new Date().toISOString();
        const browserEnv = await displayEnvironment(login);
        const png = await login.screenshot({ type: 'png' });
        verifyRequests(requests);
        const network = Buffer.from(json(requests));
        const manifest = {
            batch_id: id, source_commit: SOURCE, partition: 'tracer', origins: { flask, rust },
            environment: { ...environment, browser: { name: 'Chromium', version: browser.version(), revision: '1223', ...browserEnv } },
            cases: [{
                case_id: 'guest-desktop', page: 'login', role: 'guest', viewport: DESKTOP, fixture: 'seed',
                plugin: null, observed_at: observed, observed_route: LOGIN, framework_version: laravel,
                route_id: 'applications/view/system/index.py:8', expected_source: 'templates/system/login.html', write: false,
                steps: ['分别打开 Flask 与 Rust 根地址', '检查登录控件与欢迎页', '读取 Rust 版本接口'],
                status: 'observed', screenshot: { path: 'tracer/guest-desktop.png', sha256: digest(png) },
                http: { path: 'tracer/requests.json', sha256: digest(network) },
            }],
        };
        await Promise.all([
            writeFile(join(dir, 'guest-desktop.png'), png), writeFile(join(dir, 'requests.json'), network),
            writeFile(join(dir, 'manifest.json'), json(manifest)),
        ]);
    } finally {
        await browser.close();
    }
}

async function main([id, batchDir, flaskURL, rustURL, environmentFile]) {
    assert(id && batchDir && flaskURL && rustURL && environmentFile,
        'Usage: capture.mjs BATCH ARCHIVE_BATCH_DIR FLASK_URL RUST_URL PUBLIC_ENVIRONMENT_JSON');
    assert(isAbsolute(batchDir) && basename(batchDir) === id);
    const directory = await lstat(batchDir);
    assert(directory.isDirectory() && directory.uid === process.getuid() && (directory.mode & 0o077) === 0
        && await realpath(batchDir) === resolve(batchDir),
        'Expected the canonical, registered archive batch directory');
    const marker = join(batchDir, '.pear-owner.json');
    assert((await lstat(marker)).isFile());
    assert.deepEqual(JSON.parse(await readFile(marker, 'utf8')), { batch: id, commit: SOURCE, kind: 'evidence' });
    const flask = origin(flaskURL), rust = origin(rustURL);
    assert.notEqual(flask, rust);
    assert.equal(await realpath(environmentFile), join(batchDir, 'environment.json'));
    const publicFields = JSON.parse(await readFile(environmentFile, 'utf8'));
    assert.equal(publicFields.source.commit, SOURCE);
    assert.equal(origin(publicFields.urls.flask), flask);
    assert.equal(origin(publicFields.urls.rust), rust);
    const environment = Object.fromEntries(['source', 'dependencies', 'platform', 'database', 'ports', 'urls']
        .filter(k => Object.hasOwn(publicFields, k)).map(k => [k, publicFields[k]]));
    const destination = join(batchDir, 'tracer');
    const staging = await mkdtemp(join(batchDir, '.tracer-'));
    try {
        await collect(staging, id, flask, rust, environment);
        await verifySaved(staging, id, flask, rust);
        try {
            await rename(staging, destination);
        } catch (error) {
            // A previous run or another writer owns the first observation.
            if (!['EEXIST', 'ENOTEMPTY'].includes(error.code)) throw error;
        }
        assert((await lstat(destination)).isDirectory());
        const hash = await verifySaved(destination, id, flask, rust);
        const verifier = fileURLToPath(new URL('./verify.py', import.meta.url));
        execFileSync('python3', [verifier, 'part', id, 'tracer'], {
            env: { ...process.env, REF_ARCHIVE_ROOT: dirname(batchDir) }, stdio: 'inherit',
        });
        console.log(json({ batch_id: id, flask, rust, chromium: VERSION, verified_png_sha256: hash }).trimEnd());
    } finally {
        await rm(staging, { recursive: true, force: true });
    }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
    process.umask(0o077);
    await main(process.argv.slice(2));
}
