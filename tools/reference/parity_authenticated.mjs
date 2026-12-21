import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { contextOptions, launchChromium } from './capture.mjs';
import { interactions, interact } from './parity_authenticated_default.mjs';
import { pluginCases, pluginControlCases, pluginAction } from './parity_authenticated_plugins.mjs';

const [profile, flask, rust, privateDir, output] = process.argv.slice(2);
const sizes = { desktop: { width: 1440, height: 900 }, narrow: { width: 390, height: 844 } };
const pages = ['user', 'power', 'role', 'dept', 'dict', 'monitor', 'log', 'mail', 'file'];
const baseCases = [
    {name:'guest-login',role:'guest',path:'/'},
    {name:'admin-shell',role:'admin',path:'/',wait:'#side [menu-url]'},
    {name:'welcome',role:'admin',path:'/system/rights/welcome'},
    ...pages.map(name=>({name,role:'admin',path:'/system/'+name+'/'})),
    {name:'user-add-modal',role:'admin',path:'/system/user/',action:'modal'},
    {name:'profile',role:'admin',path:'/system/user/center'},
    {name:'change-password',role:'admin',path:'/system/user/editPassword'},
    {name:'role-shell',role:'test',path:'/',wait:'#side [menu-url]'},
    {name:'role-user-access',role:'test',path:'/system/user/'},
    {name:'no-role-shell',role:'wind',path:'/'},
    {name:'no-role-denied',role:'wind',path:'/system/user/',status:403},
    ...interactions,
];
const controlsOnly=process.env.PEAR_PLUGIN_CONTROLS_ONLY === '1';
const profiles={default: controlsOnly?pluginControlCases:[...baseCases,...pluginControlCases],
    restored:pluginControlCases,...pluginCases};
const safePath=(s,origin)=>{const u=new URL(s,origin);return u.origin===origin?u.pathname:null;};
const sha=data=>createHash('sha256').update(data).digest('hex');
const shortText=s=>s.replace(/\s+/g,' ').trim();
async function inspect(page) {
    return await page.evaluate(()=>{
        const text = e => e.innerText?.replace(/\s+/g,' ').trim() ?? '';
        const visible = e => e.getClientRects().length>0 && getComputedStyle(e).visibility!=='hidden';
        return {
            title:document.title, headings:Array.from(document.querySelectorAll('h1,h2,h3,.layui-card-header'),text).filter(Boolean).slice(0,15),
            buttons:Array.from(document.querySelectorAll('button,.layui-btn'),e=>visible(e)?text(e):'').filter(Boolean).slice(0,50),
            inputs:Array.from(document.querySelectorAll('input,textarea'),e=>({name:e.name,type:e.type})).filter(e=>e.name),
            menu:Array.from(document.querySelectorAll('#side a[menu-url]'),e=>({label:text(e),url:e.getAttribute('menu-url')})),
            tables:Array.from(document.querySelectorAll('.layui-table-view'),e=>({head:[...e.querySelectorAll('.layui-table-header th')].map(text),
                rows:e.querySelectorAll('.layui-table-main tr').length})),
            frames:[...document.querySelectorAll('iframe[src]')].map(el=>{try{return new URL(el.src).pathname;}catch{return '';}}),
            viewport:[innerWidth,innerHeight], contentWidth:document.documentElement.scrollWidth
        };
    });
}
async function observe(browser, flavor, origin, accounts, size, item) {
    const context = await browser.newContext(contextOptions(sizes[size]));
    await context.route('**/*', route=>{
        const url = new URL(route.request().url());
        if(url.origin===origin||['data:','blob:','about:'].includes(url.protocol)) return route.continue();
        return route.abort('blockedbyclient');
    });
    if (item.role!=='guest') await context.addCookies([{...accounts[item.role],url:origin,httpOnly:true}]);
    const page=await context.newPage();
    page.setDefaultTimeout(7000);
    const responses=[], errors=[], action={};
    page.on('response',r=>{
        const p=safePath(r.url(),origin);
        if(p && (!p.startsWith('/static/') && !p.startsWith('/build/') || r.status()>=400))
            responses.push({path:p,status:r.status(),method:r.request().method()});
    });
    page.on('pageerror',e=>errors.push(String(e.message).slice(0,220)));
    try {
        const response = await page.goto(origin+item.path,{waitUntil:'domcontentloaded'});
        if (item.name==='monitor') await page.waitForResponse(r=>new URL(r.url()).pathname==='/system/monitor/polling',{timeout:16000});
        if (item.name==='guest-login') await page.locator('input[name="username"]').waitFor();
        if (item.wait) await page.locator(item.wait).first().waitFor({state:'attached'});
        if(item.action==='modal'){
            await page.locator('button[lay-event="add"]:visible').first().click();
            await page.frameLocator('.layui-layer iframe').first().locator('form').first().waitFor({state:'attached'});
            action.modal=await page.locator('.layui-layer-title').first().innerText();
        } else if(item.action?.startsWith('plugin-')){
            Object.assign(action,await pluginAction(page,item,context));
        } else if(item.action) {Object.assign(action,await interact(page,item,context,output,flavor,size));}
        if(['admin-shell','role-shell'].includes(item.name)){
            await page.waitForFunction(()=>[document,...Array.from(document.querySelectorAll('iframe'),el=>el.contentDocument)]
                .some(doc=>doc?.querySelector('#value1')?.textContent.trim()==='440.34'),null,{timeout:12000});
        }
        await page.evaluate(()=>document.fonts.ready);
        await page.waitForTimeout(450);
        const name=[size,item.name,flavor].join('-')+'.png';
        const capture = await page.screenshot({path:join(output,name),animations:'disabled',timeout:10000});
        const observed={screenshot:name,sha256:sha(capture),status:response?.status(),path:safePath(page.url(),origin),
            frames:page.frames().filter(f=>f.parentFrame()).map(f=>safePath(f.url(),origin)).filter(Boolean),
            dom:await inspect(page),responses,errors,action};
        if(item.name==='no-role-shell') assert(responses.some(r=>r.path==='/system/rights/menu'&&r.status===500));
        if(item.status) assert.equal(response.status(),item.status);
        return observed;
    } catch(e) {
        throw Error([profile,item.name,flavor,size,shortText(e.message).slice(0,700)].join(' / '));
    } finally {await context.close();}
}
const browser=await launchChromium();
try {
    const fixtures=Object.fromEntries(await Promise.all(['flask','rust'].map(async k=>[k,JSON.parse(await readFile(join(privateDir,k+'-session-fixture.json'),'utf8'))])));
    const result={profile, browser:browser.version(),capturedAt:new Date().toISOString(),context:'isolated framework test sessions (Flask session_transaction and Laravel with_session)',cases:[]};
    const requested=process.env.PEAR_PARITY_CASES?.split(',');
    const cases=profiles[profile].filter(c=>!requested||requested.includes(c.name)); assert(cases.length);
    for(const [size] of Object.entries(sizes)) for(const item of cases){
        const [a,b]=await Promise.all([observe(browser,'flask',flask,fixtures.flask,size,item),observe(browser,'rust',rust,fixtures.rust,size,item)]);
        result.cases.push({name:item.name,role:item.role,size,flask:a,rust:b});
        await writeFile(join(output,'observations.json'),JSON.stringify(result,null,2)+'\n');
    }
    console.log(profile,result.cases.length,'paired browser cases');
} finally {await browser.close();}
