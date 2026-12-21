import assert from 'node:assert/strict';
import { join } from 'node:path';

export const interactions = [
    {name:'shell-user-tab',role:'admin',path:'/',wait:'#side [menu-url]',action:'open-tab'},
    {name:'user-filter',role:'admin',path:'/system/user/',action:'filter-user'},
    {name:'role-create-refresh-delete',role:'admin',path:'/system/role/',action:'write-role'},
    {name:'monitor-two-polls',role:'admin',path:'/system/monitor/',action:'monitor'},
];
const waitFor =(page,path) => page.waitForResponse(r=>new URL(r.url()).pathname===path,{timeout:16000});
const tableRows = page => page.locator('.layui-table-main tr');
export async function interact(page,item,context,output,flavor,size){
    if(item.action==='open-tab'){
        const user=page.locator('#side a[menu-url="/system/user/"]').first();
        const parent=user.locator('xpath=ancestor::li[1]/a[1]');
        if(size==='narrow') await page.locator('.pear-collapsed-pe.collapse').click();
        if(!await user.isVisible()) await parent.click();
        await user.click();
        const frame=page.frameLocator('iframe[src*="/system/user/"]').first();
        await frame.locator('.layui-table-main tr').first().waitFor({state:'attached'});
        await frame.locator('input[name=username]').fill('admin');
        await Promise.all([waitFor(page,'/system/user/data'),frame.locator('[lay-filter=user-query]').click()]);
        await page.reload({waitUntil:'domcontentloaded'});
        await frame.locator('.layui-table-main tr').first().waitFor({state:'attached'});
        return {afterReload:[...new Set(page.frames().map(f=>new URL(f.url()).pathname))]};
    }
    if(item.action==='filter-user'){
        const rows=tableRows(page);
        await rows.first().waitFor();
        const before=await rows.count();
        await page.locator('input[name=username]').fill('admin');
        const [response]=await Promise.all([waitFor(page,'/system/user/data'),page.locator('[lay-filter=user-query]').click()]);
        const json=await response.json(); assert.equal(json.count,1); assert.equal(json.data[0].username,'admin');
        await page.waitForFunction(()=>document.querySelectorAll('.layui-table-main tr').length===1);
        return {before,after:await rows.count(),account:json.data[0].username};
    }
    if(item.action==='write-role'){
        const tag='parity-'+page.viewportSize().width;
        const read=async()=> (await (await context.request.get(new URL('/system/role/data?roleCode='+tag,page.url()).href)).json()).data;
        assert.equal((await read()).length,0);
        await page.locator('button[lay-event=add]:visible').first().click();
        const layer=page.frameLocator('.layui-layer iframe').first();
        await layer.locator('[name=roleName]').fill('浏览器验收角色');
        await layer.locator('[name=roleCode]').fill(tag);
        const [created]=await Promise.all([waitFor(page,'/system/role/save'),layer.locator('[lay-filter=role-save]').click()]);
        const saved=await created.json(); assert.equal(saved.success,true,saved.msg);
        await page.locator('.layui-layer iframe').waitFor({state:'detached'});
        await page.reload({waitUntil:'domcontentloaded'});
        const row=tableRows(page).filter({hasText:tag}).first();
        await row.waitFor({state:'attached'});
        const contents=await read(); assert.equal(contents.length,1);
        const savedShot=[size,item.name,'refresh',flavor].join('-')+'.png';
        await page.screenshot({path:join(output,savedShot),animations:'disabled'});
        await row.locator('[lay-event=remove]').click();
        await page.locator('.layui-layer-btn0').last().waitFor();
        const [removed]=await Promise.all([waitFor(page,'/system/role/remove/'+contents[0].id),page.locator('.layui-layer-btn0').last().click()]);
        const result=await removed.json(); assert.equal(result.success,true);
        await page.reload({waitUntil:'domcontentloaded'});
        await tableRows(page).first().waitFor({state:'attached'});
        assert.equal((await read()).length,0);
        return {create:saved.msg,refreshScreenshot:savedShot,visibleAfterRefresh:true,remove:result.msg,remaining:0};
    }
    if(item.action==='monitor'){
        const path='/system/monitor/polling';
        const first=await waitFor(page,path);
        const second=await waitFor(page,path);
        const stats=await second.json();
        assert.equal(first.status(),200); assert.equal(second.status(),200);
        const [response]=await Promise.all([waitFor(page,'/system/monitor/kill'),page.getByText('关闭程序',{exact:true}).click()]);
        const notice=await response.json();
        return {polls:2,status:second.status(),fields:Object.keys(stats.data||stats).sort(),notice:notice.msg};
    }
    return {};
}
