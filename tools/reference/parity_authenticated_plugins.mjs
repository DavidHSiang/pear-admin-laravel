import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { randomUUID } from 'node:crypto';

export const pluginControlCases = [
    {name:'plugin-default-root',role:'guest',path:'/',action:'plugin-default-root'},
    {name:'plugin-default-hello',role:'guest',path:'/hello_world/',status:404},
    {name:'plugin-default-gift',role:'guest',path:'/system/gift/',status:404},
    {name:'plugin-default-menu',role:'admin',path:'/',wait:'#side [menu-url]',action:'plugin-default-menu'},
    {name:'plugin-default-source',role:'admin',path:'/system/log/',action:'plugin-proxy-off'},
];

export const pluginCases = {
    helloworld:[{name:'hello',role:'guest',path:'/hello_world/',action:'plugin-hello'},
        {name:'unreplaced-root',role:'guest',path:'/',action:'plugin-default-root'}],
    replacePage:[{name:'replacement',role:'guest',path:'/',action:'plugin-replacement'},
        {name:'unregistered-hello',role:'guest',path:'/hello_world/',status:404}],
    realip:[{name:'proxy-operation-log',role:'admin',path:'/system/log/',action:'plugin-proxy-on'}],
    giftManager:[
        {name:'gift-shell',role:'admin',path:'/',wait:'#side [menu-url]',action:'plugin-gift-menu'},
        {name:'gift-list',role:'admin',path:'/system/gift/',action:'plugin-gift-seed'},
        {name:'gift-add-modal',role:'admin',path:'/system/gift/',action:'modal'},
        {name:'gift-lifecycle',role:'admin',path:'/system/gift/',action:'plugin-gift-lifecycle'},
        {name:'gift-role-denied',role:'test',path:'/system/gift/',status:403},
    ],
};

const SOURCE = '192.0.2.24';
const GIFT = '/system/gift/';
const bound = page => new URL(page.url()).origin;

async function json(context, origin, path) {
    const res = await context.request.get(origin+path);
    assert.equal(res.status(), 200, path);
    return await res.json();
}

async function proxyObservation(page, context, enabled) {
    const origin = bound(page);
    assert(['127.0.0.1', 'localhost'].includes(new URL(origin).hostname));
    const tag = 'PearPluginFixture/' + randomUUID();
    // Only this fixture's browser context talks to the application. The forwarder
    // accepts one synthetic operation and supplies a documentation-only address.
    let forwarded;
    const proxy = createServer(async (req, res) => {
        if (req.method !== 'GET' || req.url !== '/probe') { res.writeHead(404).end(); return; }
        try {
            const upstream = await context.request.get(origin+'/system/dept/', {
                headers:{'x-forwarded-for':SOURCE,'user-agent':tag},
            });
            forwarded=upstream.status();
            res.writeHead(forwarded).end();
        } catch { res.writeHead(502).end(); }
    });
    await new Promise((ok, bad) => proxy.once('error',bad).listen(0,'127.0.0.1',ok));
    try {
        const response = await fetch('http://127.0.0.1:'+proxy.address().port+'/probe');
        assert.equal(response.status,200);
        await response.arrayBuffer();
    } finally {
        await new Promise(ok => proxy.close(ok));
    }
    const logs = await json(context,origin,'/system/log/operateLog?limit=90');
    const row = logs.data.find(row=>row.user_agent===tag);
    assert.equal(row?.url,'/system/dept/');
    assert.equal(row.ip,enabled ? SOURCE : '127.0.0.1');
    await page.reload({waitUntil:'load'});
    await page.getByText('操作日志',{exact:true}).first().click();
    await page.locator('.layui-table-main').filter({hasText:row.ip}).first().waitFor({state:'attached'});
    return {forwarded,status:row.success,method:row.method,path:row.url,observedSource:row.ip};
}

async function menu(page, context, enabled) {
    const response = await json(context,bound(page),'/system/rights/menu');
    const urls = [];
    function visit(nodes) {
        for (const node of nodes) {
            if (node.href) urls.push(node.href);
            if (Array.isArray(node.children)) visit(node.children);
        }
    }
    visit(response);
    assert.equal(urls.includes(GIFT), enabled);
    await page.waitForFunction(() => [document,...Array.from(document.querySelectorAll('iframe'),f=>f.contentDocument)]
        .some(doc=>doc?.querySelector('#value1')?.textContent.trim()==='440.34'));
    return {urls};
}

async function giftRows(context, origin, key) {
    const result = await json(context, origin,GIFT+'data?key='+encodeURIComponent(key));
    return result.data.map(({id,key,content,enable,used})=>({id,key,content,enable,used}));
}

async function saveAndObserve(page, path, action) {
    const [response] = await Promise.all([
        page.waitForResponse(r=>new URL(r.url()).pathname===path && r.request().method()!=='GET'), action(),
    ]);
    assert.equal(response.status(),200);
    const body = await response.json();
    assert.equal(body.success,true,body.msg);
    return body.msg;
}

async function lifecycle(page, context) {
    const origin=bound(page);
    const key='PLUGIN-UI-'+page.viewportSize().width;
    const existing=await giftRows(context,origin,key);
    assert.equal(existing.length,0);
    const steps=[];
    const layer=page.frameLocator('.layui-layer iframe').first();
    await page.locator('button[lay-event=add]:visible').first().click();
    await layer.locator('[name=key]').fill(key);
    await layer.locator('[name=content]').fill('浏览器验收');
    steps.push(await saveAndObserve(page,GIFT+'save',()=>layer.locator('[lay-filter=save]').click()));
    await page.locator('.layui-layer iframe').waitFor({state:'detached'});
    const table=page.locator('.layui-table-main tr').filter({hasText:key}).first();
    await table.waitFor({state:'attached'});
    await page.locator('[lay-filter=query-form] input[name=key]').fill(key);
    const [filtered]=await Promise.all([page.waitForResponse(r=>new URL(r.url()).pathname===GIFT+'data' && new URL(r.url()).searchParams.get('key')===key),
        page.locator('[lay-filter=gift-query]').click()]);
    assert.equal((await filtered.json()).count,1);
    await table.locator('[lay-event=edit]').click();
    await layer.locator('[name=content]').fill('修改后的兑换内容');
    steps.push(await saveAndObserve(page,GIFT+'update',()=>layer.locator('[lay-filter=save]').click()));
    await page.locator('.layui-layer iframe').waitFor({state:'detached'});
    const rows=await giftRows(context,origin,key);
    assert.equal(rows.length,1);
    assert.equal(rows[0].content,'修改后的兑换内容');
    for (const [action, enabled] of [['disable',0],['enable',1]]) {
        steps.push(await saveAndObserve(page,GIFT+action,()=>table.locator('.layui-form-switch').click()));
        assert.equal((await giftRows(context,origin,key))[0].enable, enabled);
    }
    await page.reload({waitUntil:'domcontentloaded'});
    await table.waitFor({state:'visible'});
    const afterRefresh = (await table.innerText()).includes('修改后的兑换内容');
    assert(afterRefresh);
    await table.locator('[lay-event=remove]').click();
    steps.push(await saveAndObserve(page,GIFT+'remove/'+rows[0].id,()=>page.locator('.layui-layer-btn0').click()));
    await page.reload({waitUntil:'domcontentloaded'});
    await page.locator('.layui-table-main tr').first().waitFor({state:'attached'});
    const deleted=await giftRows(context,origin,key);
    assert.equal(deleted.length,0);
    return {steps,afterRefresh,filteredRows:1,afterDelete:deleted.length};
}

export async function pluginAction(page,item,context) {
    switch (item.action) {
        case 'plugin-proxy-on': case 'plugin-proxy-off':
            return proxyObservation(page,context,item.action.endsWith('-on'));
        case 'plugin-gift-menu': case 'plugin-default-menu':
            return menu(page,context,item.action==='plugin-gift-menu');
        case 'plugin-default-root':
            await page.locator('input[name=captcha]').waitFor();
            assert.equal(new URL(page.url()).pathname,'/system/passport/login');
            return {login:true};
        case 'plugin-hello': case 'plugin-replacement': {
            const heading=await page.locator('h1').innerText();
            assert.equal(heading,item.action==='plugin-hello'?'你好世界！这是一个测试页面！':'主页被我替换了哈哈哈！');
            return {heading,links:await page.locator('.layui-nav a').evaluateAll(nodes=>nodes.map(n=>[n.textContent.trim(),n.getAttribute('href')]))};
        }
        case 'plugin-gift-seed': {
            const rows=await giftRows(context,bound(page),'');
            assert.deepEqual(rows.map(r=>r.key).sort(),['DisableCode','myTestCode']);
            assert.equal(rows.find(r=>r.key==='myTestCode')?.enable,1);
            assert.equal(rows.find(r=>r.key==='DisableCode')?.enable,0);
            await page.locator('.layui-table-main tr').first().waitFor();
            const hasAdd=await page.locator('button[lay-event=add]:visible').count();
            assert(hasAdd);
            return {rows,hasAdd:true};
        }
        case 'plugin-gift-lifecycle':
            return lifecycle(page,context);
        default:
            throw new Error('Unknown plugin case '+item.action);
    }
}
