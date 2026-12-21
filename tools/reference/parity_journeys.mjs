import assert from 'node:assert/strict';
import {organization} from './parity_organization.mjs';
import {payloads} from './parity_payloads.mjs';
import {readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {launchChromium,contextOptions} from './capture.mjs';

const [,flask,rust,privateDir,output]=process.argv.slice(2);
const browser=await launchChromium();
const cases=[];
const visits=(page,path,method='GET')=>page.waitForResponse(r=>new URL(r.url()).pathname===path&&r.request().method()===method);
const until=(page,fn)=>page.waitForFunction(fn,null,{timeout:8000});

async function tabLimit(page, origin) {
    await page.goto(origin + '/');
    const tabs = page.locator('#content .layui-tab-title li[lay-id]');
    await tabs.first().waitFor({state: 'attached'});
    assert.equal(await tabs.count(), 1);
    // The nine default menus cannot fill the bar. Use the same tab component with distinct test IDs.
    await page.evaluate(() => {
        const bar = window.PearAdmin.instances.tabPage;
        for (let n = 2; n <= 31; n++) {
            bar.changePage({id: 'limit-' + n, title: '验收 ' + n, url: 'about:blank', type: '_iframe', close: true});
        }
    });
    const message = '最多打开30个标签页';
    await page.getByText(message, {exact: true}).waitFor();
    assert.equal(await tabs.count(), 30);
    assert.equal(await tabs.last().getAttribute('lay-id'), 'limit-30');
    return {attempted: 31, open: 30, message};
}

async function workbench(page,origin) {
    await page.goto(origin+'/');
    await page.locator('#side [menu-url]').first().waitFor({state:'attached'});
    await page.locator('.menuSearch').click();
    const search=page.locator('.menu-search-input-wrapper input');
    await search.fill('用户管理');
    await page.locator('[smenu-url="/system/user/"]').first().click();
    const tab=page.locator('#content iframe[src="/system/user/"]');
    await tab.waitFor();
    await page.frameLocator('#content iframe[src="/system/user/"]').locator('.layui-table-body').first().waitFor();
    const refresh=visits(page,'/system/user/');
    await page.locator('.layui-header .refresh').click();
    await refresh;
    const before=await page.locator('.pear-mini').count();
    await page.locator('.layui-header .collapse').click();
    await until(page,()=>document.querySelector('.pear-mini')!==null);
    await page.locator('.layui-header .collapse').click();
    assert.equal(await page.locator('.pear-mini').count(), before);
    await page.locator('.fullScreen').click();
    await until(page,()=>Boolean(document.fullscreenElement));
    await page.locator('.fullScreen').click();
    await page.locator('.message .notice').click();
    const messages=page.locator('.pear-message-center .layui-tab-title li');
    const groups=await messages.allTextContents();
    assert.equal(groups.length,3);
    await messages.last().click();
    await page.locator('.layui-logo .title').last().click({force:true});
    await page.locator('.setting').click();
    const color=page.locator('.select-color-item:not(.layui-icon-ok)').first();
    await color.click();
    await until(page,()=>getComputedStyle(document.documentElement).getPropertyValue('--global-primary-color').trim() === localStorage.getItem('theme-color-color'));
    await page.locator('input[name="dark"] + div').click();
    await until(page,()=>document.body.classList.contains('pear-admin-dark') &&
       document.querySelector('#content iframe[src="/system/user/"]').contentDocument.body.classList.contains('pear-admin-dark'));
    await page.locator('.layui-layer-shade').last().click({position:{x:8,y:8}});
    await page.reload();
    await tab.waitFor({state:'attached'});
    await page.locator('#content .layui-tab-title li').filter({hasText:'用户管理'}).locator('.layui-tab-close').click();
    await tab.waitFor({state:'detached'});
    return {groups,searchTab:true,refresh:true,collapse:true,fullScreen:true,dark:true,restoredTab:true,closedTab:true};
}

async function personal(page,origin) {
    async function openProfile() {
        await page.goto(origin+'/');
        await page.locator('#side [menu-url]').first().waitFor({state:'attached'});
        const account=page.locator('.layui-layout-right .user > a');
        await page.locator('.message .notice').waitFor();
        const link=page.locator('[user-menu-url="/system/user/center"]');
        if (!await page.locator('[name=realName]').isVisible()) {
            await account.hover();
            await page.waitForTimeout(300);
            if (!await link.isVisible()) await account.click();
            await page.waitForTimeout(250);
            await link.click();
            page.menuClicks ??= [];
            page.menuClicks.push('pointer');
        }
        await page.locator('[name=realName]').waitFor();
    }
    await openProfile();
    await page.locator('[name=realName]').fill('演示管理员');
    await page.locator('[name=details]').fill('对照验证');
    const save=visits(page,'/system/user/updateInfo','PUT');
    await page.locator('[lay-filter=user-update]').click();
    assert.equal((await (await save).json()).success,true);
    await openProfile();
    assert.equal(await page.locator('[name=realName]').inputValue(),'演示管理员');
    const avatar=page.locator('#avatar');
    const before=await avatar.getAttribute('src');
    await avatar.click();
    const frame=page.frameLocator('.layui-layer iframe');
    await frame.locator('.cropper-container').waitFor();
    await frame.locator('[cropper-event=rotate]').first().click();
    await frame.locator('#uploadPicture').setInputFiles(fileURLToPath(new URL('../../public/static/system/admin/images/avatar.jpg',import.meta.url)));
    await frame.locator('.cropper-container .cropper-canvas img[src^="data:"]').waitFor();
    const uploaded=visits(page,'/system/file/upload','POST');
    const next=visits(page,'/admin/user/updateAvatar','PUT').catch(()=>null);
    await page.locator('.layui-layer-btn0').click();
    const u=await uploaded;
    const body=await u.json();
    assert.equal(body.success,true);
    const follow=await next;
    assert.equal(follow?.status(),404);
    const stored=await page.context().request.get(new URL(body.data.src,origin).href);
    assert.equal(stored.status(),200);
    await openProfile();
    assert.equal(await avatar.getAttribute('src'),before);
    return {menuClicks:page.menuClicks,profileSaved:true,avatarCropped:true,uploadStatus:u.status(),updateStatus:follow.status(),photoReadable:true,avatarUnchanged:true};
}
try {
    await payloads(browser,flask,rust,privateDir,output);
    for(const [name,flow] of Object.entries({workbench,personal,tabLimit})) {
        const entry={name};
        for(const [flavor,origin] of Object.entries({flask,rust})){
            const sessions=JSON.parse(await readFile(join(privateDir,flavor+'-session-fixture.json'),'utf8'));
            const context=await browser.newContext(contextOptions());
            await context.addCookies([{...sessions.admin,url:origin,httpOnly:true}]);
            await context.route('**/*',r=>new URL(r.request().url()).origin===origin ? r.continue() : r.abort());
            const page=await context.newPage();
            page.setDefaultTimeout(9000);
            const steps=[];
            page.on('response',r=>{const p=new URL(r.url()).pathname;if(p.startsWith('/system/')||p.startsWith('/admin/'))steps.push(p+' '+r.status());});
            try { entry[flavor]=await flow(page,origin); }
            catch(e) {entry[flavor]={failure:String(e.message).split('\n').slice(0,8).join(' '),steps:steps.slice(-10)};}
            finally {await page.locator('.loader-wrapper').waitFor({state:'hidden'}); await page.evaluate(()=>document.fonts.ready); await page.screenshot({path:join(output,name+'-'+flavor+'.png')});await context.close();}
        }
        cases.push(entry);
        console.log(name,JSON.stringify(entry));
    }
    await organization(browser,flask,rust,privateDir,output);
    await writeFile(join(output,'journeys.json'),JSON.stringify({browser:browser.version(),cases},null,2)+'\n');
    for(const c of cases){assert(!c.flask.failure&&!c.rust.failure,c.name);assert.deepEqual(c.flask,c.rust);}
} finally {await browser.close();}
