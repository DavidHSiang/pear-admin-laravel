import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { launchChromium, contextOptions } from './capture.mjs';

const reportDir = fileURLToPath(new URL('../../docs/reference/guest/', import.meta.url));
await mkdir(reportDir, {recursive:true});
const browser = await launchChromium();
const results = {};
const boxes = ['.login-page', '.layui-row', '.login-bg-img', '.top-log-title', '.top-desc',
    '[name=username]', '[name=password]', '[name=captcha]', '#captchaImage', '.login-btn', '.other-login'];
try {
    for (const [size, viewport] of Object.entries({desktop:{width:1440,height:900}, narrow:{width:390,height:844}})) {
        results[size] = {};
        for (const [service, port] of Object.entries({flask:15050, rust:Number(process.env.PEAR_PORT ?? 18082)})) {
            const context = await browser.newContext(contextOptions(viewport));
            try {
                const page = await context.newPage();
                const failed = [];
                page.on('pageerror', e => failed.push(e.message));
                page.on('response', r => { if (r.status() >= 400) failed.push(r.status() + ' ' + new URL(r.url()).pathname); });
                await page.goto('http://localhost:'+port+'/', {waitUntil:'load'});
                await page.waitForFunction(() => document.querySelector('#captchaImage')?.naturalWidth > 0);
                await page.waitForSelector('.layui-form-checkbox');
                await page.evaluate(() => document.fonts.ready);
                const layout = await page.evaluate(selectors => Object.fromEntries(selectors.map(s => {
                    const box = document.querySelector(s).getBoundingClientRect();
                    return [s, [box.x,box.y,box.width,box.height]];
                })), boxes);
                await page.screenshot({path:reportDir+'/'+size+'-'+service+'.png',animations:'disabled'});
                const password = page.locator('[name=password]');
                await page.locator('.layui-input-affix').click();
                assert.equal(await password.getAttribute('type'), 'text');
                await page.locator('.layui-input-affix').click();
                const imageRequest = page.waitForResponse(r => new URL(r.url()).pathname.endsWith('/getCaptcha') && r.status() === 200);
                await page.locator('#captchaImage').click();
                await imageRequest;
                await page.locator('[name=captcha]').fill('invalid');
                const result = page.waitForResponse(r => new URL(r.url()).pathname.endsWith('/login') && r.request().method() === 'POST');
                await page.locator('.login-btn button').click();
                const response = await result;
                const message = (await response.json()).msg;
                assert.equal(message,'验证码错误');
                assert.deepEqual(failed,[]);
                results[size][service] = {layout, title:await page.title(),loginStatus:response.status(),message};
            } finally { await context.close(); }
        }
    }
    const timers = await Promise.all(Object.entries({flask:15050,rust:Number(process.env.PEAR_PORT ?? 18082)}).map(async ([service,port]) => {
        const context=await browser.newContext(contextOptions());
        try {
            const page=await context.newPage();
            const endpoint=r=>new URL(r.url()).pathname.endsWith('/getCaptcha') && r.status()===200;
            const first=page.waitForResponse(endpoint);
            await page.goto('http://localhost:'+port+'/');
            await first;
            const start=Date.now();
            const timed=page.waitForResponse(endpoint,{timeout:40000});
            const focus=await page.evaluate(()=>document.activeElement.tagName);
            await page.keyboard.press('Tab');
            const firstTab=await page.evaluate(()=>document.activeElement.getAttribute('name'));
            await timed;
            const elapsed=Date.now()-start;
            assert(elapsed > 27000 && elapsed < 38000);
            return [service,{elapsedMs:elapsed,focus,firstTab}];
        } finally {await context.close();}
    }));
    assert.equal(timers[0][1].firstTab,timers[1][1].firstTab);
    await writeFile(reportDir+'/comparison.json',JSON.stringify({chromium:browser.version(),results,timers:Object.fromEntries(timers)},null,2)+'\n');
    for (const result of Object.values(results)) {
        assert.deepEqual(result.rust.layout,result.flask.layout);
        assert.equal(result.rust.title,result.flask.title);
    }
    console.log('Desktop and narrow layouts match, password toggle, CAPTCHA refresh and invalid login verified.');
} finally { await browser.close(); }
