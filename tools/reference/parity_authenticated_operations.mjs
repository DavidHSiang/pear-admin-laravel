import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { contextOptions, launchChromium } from './capture.mjs';

const [profile,flask,rust,privateDir,output] = process.argv.slice(2);
assert.equal(profile,'default');
const hash = data=>createHash('sha256').update(data).digest('hex');
const sizes={desktop:{width:1440,height:900},narrow:{width:390,height:844}};
const layer = p=>p.frameLocator('.layui-layer iframe').first();
const table = (p,id)=>p.locator('div.layui-table-view[lay-table-id="'+id+'"],div.layui-table-view[lay-id="'+id+'"],#'+id+' + .layui-table-view').first();
const tableRow = (t,txt) => t.locator('.layui-table-main tr').filter({hasText:txt}).first();
const button = (t,event)=>t.locator('[lay-event="'+event+'"]:visible').first();
const open = p=>p.locator('.layui-layer iframe').first().waitFor({state:'attached'});
const close = p=>p.locator('.layui-layer iframe').waitFor({state:'detached'});
const reload=p=>p.reload({waitUntil:'domcontentloaded'});
async function info(ctx,url) {
    const res=await ctx.request.get(url);
    assert.equal(res.status(),200,url); return await res.json();
}
async function mutate(p,path,click){
    const [res]=await Promise.all([p.waitForResponse(r=>new URL(r.url()).pathname===path&&r.request().method()!=='GET'),click()]);
    const json=await res.json();assert.equal(res.status(),200,path);assert.equal(json.success,true,[path,json.msg].join(' '));
    const hdr=await res.request().allHeaders();
    return {path,method:res.request().method(),status:res.status(),message:json.msg,
        csrfHeader:Object.keys(hdr).find(k=>/^x-(xsrf-token|csrf-token|csrftoken)$/i.test(k))??null};
}
async function dialog(p,button){
    await button.click(); await open(p);
    return layer(p);
}
async function compare(browser,service,origin,account,size){
    const ctx=await browser.newContext(contextOptions(sizes[size]));
    await ctx.addCookies([{...account,url:origin,httpOnly:true}]);
    await ctx.route('**/*', r=>{const u=new URL(r.request().url());return u.origin===origin||['data:','blob:','about:'].includes(u.protocol)?r.continue():r.abort('blockedbyclient');});
    const p=await ctx.newPage();
    p.setDefaultTimeout(9000);
    const report={screenshots:{},photo:{writes:[]},dictionary:{writes:[]}};
    async function screenshot(name) {
        await p.evaluate(()=>document.fonts.ready);
        const file=[name,size,service].join('-')+'.png';
        const image=await p.screenshot({path:join(output,file),animations:'disabled'});
        report.screenshots[name]={file,sha256:hash(image)};
    }
    try {
        await p.goto(origin+'/system/file/');
        const photoTable=table(p,'dataTable');
        const marker='pear-visual-'+size;
        const payload=Buffer.from(await p.evaluate(()=>{
            const c=document.createElement('canvas'); c.width=96;c.height=64;
            const x=c.getContext('2d');x.fillStyle='#397d65';x.fillRect(0,0,96,64);
            x.fillStyle='#f2d099';x.fillRect(36,16,24,32);return c.toDataURL('image/png').split(',')[1];
        }),'base64');
        const photos=async()=> (await info(ctx,origin+'/system/file/table?limit=90')).data;
        assert(!(await photos()).some(row=>row.name.startsWith(marker)));
        const fst=await dialog(p,button(photoTable,'add'));
        await fst.locator('input[type=file]').setInputFiles({name:marker+'.png',mimeType:'image/png',buffer:payload});
        report.photo.writes.push(await mutate(p,'/system/file/upload',()=>fst.locator('#logo-upload-button').click()));
        await close(p);
        const entry=(await photos()).find(row=>row.name.startsWith(marker)); assert(entry);
        assert.equal(Number(entry.size),payload.length); assert.equal(entry.mime,'image/png');
        await reload(p); const row=tableRow(photoTable,entry.name); await row.waitFor({state:'attached'});
        const fileURL=new URL(entry.href,origin).href;
        const content=await ctx.request.get(fileURL);assert.equal(content.status(),200);assert.equal(hash(await content.body()),hash(payload));
        report.photo.afterUpload={bytes:payload.length,mime:entry.mime,sha256:hash(payload),readStatus:content.status()};
        await screenshot('photo-after-refresh');
        await button(row,'photo').click();
        const preview=p.locator('.layui-layer-content img:visible').last(); await preview.waitFor();
        assert.equal(await preview.evaluate(el=>el.naturalWidth),96);
        await screenshot('photo-preview');
        await p.locator('.layui-layer-shade:visible').last().click({position:{x:2,y:2}});
        await button(row,'remove').click(); await p.locator('.layui-layer-btn1:visible').last().click();
        assert((await photos()).some(x=>x.id===entry.id));report.photo.cancelRetainsFile=true;
        await button(row,'remove').click();
        report.photo.writes.push(await mutate(p,'/system/file/delete',()=>p.locator('.layui-layer-btn0:visible').last().click()));
        await reload(p);await photoTable.waitFor({state:'attached'});
        assert(!(await photos()).some(x=>x.id===entry.id));
        const removed=await ctx.request.get(fileURL);assert.equal(removed.status(),404);
        report.photo.afterDelete={rows:0,readStatus:removed.status()};
        await screenshot('photo-after-delete');
        await p.goto(origin+'/system/dict/');
        const types=table(p,'dict-type-table'), values=table(p,'dict-data-table');
        const tag='qa_'+size;
        const typesData=async()=> (await info(ctx,origin+'/system/dict/dictType/data?limit=90')).data.filter(x=>x.typeCode===tag);
        const valuesData=async()=> (await info(ctx,origin+'/system/dict/dictData/data?typeCode='+tag)).data;
        assert.equal((await typesData()).length,0);assert.equal((await valuesData()).length,0);
        const dict=report.dictionary, tp='/system/dict/dictType/', vp='/system/dict/dictData/';
        let f=await dialog(p,button(types,'add'));
        await f.locator('[name=typeName]').fill('验收分类');await f.locator('[name=typeCode]').fill(tag);await f.locator('[name=description]').fill(tag);
        dict.writes.push(await mutate(p,tp+'save',()=>f.locator('[lay-filter=dict-type-save]').click()));
        await close(p); const tr=tableRow(types,tag);await tr.waitFor({state:'attached'});
        f=await dialog(p,button(tr,'edit'));await f.locator('[name=typeName]').fill('编辑后分类');
        dict.writes.push(await mutate(p,tp+'update',()=>f.locator('[lay-filter=dict-type-update]').click()));
        await close(p);
        const typeRow=(await typesData())[0];assert.equal(typeRow.typeName,'编辑后分类');
        const enableType=tr.locator('.layui-form-switch').first();
        dict.writes.push(await mutate(p,tp+'enable',()=>enableType.click()));
        assert.equal(Number((await typesData())[0].enable),1);
        await button(tr,'details').click();
        f=await dialog(p,button(values,'add'));await f.locator('[name=dataLabel]').fill('验收标签');await f.locator('[name=dataValue]').fill('alpha');
        dict.writes.push(await mutate(p,vp+'save',()=>f.locator('[lay-filter=dict-data-save]').click()));
        await close(p);let vr=tableRow(values,'验收标签');await vr.waitFor({state:'attached'});
        f=await dialog(p,button(vr,'edit'));await f.locator('[name=dataLabel]').fill('编辑标签');await f.locator('[name=dataValue]').fill('beta');
        dict.writes.push(await mutate(p,vp+'update',()=>f.locator('[lay-filter=dict-data-save]').click()));
        await close(p);vr=tableRow(values,'编辑标签');await vr.waitFor({state:'attached'});
        dict.writes.push(await mutate(p,vp+'enable',()=>vr.locator('.layui-form-switch').first().click()));
        await reload(p);await tr.waitFor({state:'attached'});await button(tr,'details').click();await vr.waitFor({state:'attached'});
        const value=(await valuesData())[0];
        assert.equal(value.dataValue,'beta');assert.equal(Number(value.enable),1);
        dict.afterRefresh={typeCount:(await typesData()).length,valueCount:(await valuesData()).length,typeName:typeRow.typeName,
            value:value.dataValue,label:value.dataLabel,enabled:true};
        await screenshot('dictionary-after-refresh');
        await button(tr,'remove').click();dict.categoryDeletePrompt=(await p.locator('.layui-layer-dialog .layui-layer-content:visible').last().innerText()).trim();await p.locator('.layui-layer-btn1:visible').last().click();
        assert.equal((await valuesData()).length,1);dict.cancelRetainsChild=true;
        await button(tr,'remove').click();
        dict.writes.push(await mutate(p,tp+'remove/'+typeRow.id,()=>p.locator('.layui-layer-btn0:visible').last().click()));
        await reload(p);await types.waitFor({state:'attached'});assert.equal((await typesData()).length,0);assert.equal((await valuesData()).length,1);
        dict.afterCategoryDelete={types:0,values:1};await screenshot('dictionary-after-delete');
        f=await dialog(p,button(types,'add'));await f.locator('[name=typeName]').fill('恢复分类');await f.locator('[name=typeCode]').fill(tag);await f.locator('[name=description]').fill(tag);
        dict.writes.push(await mutate(p,tp+'save',()=>f.locator('[lay-filter=dict-type-save]').click()));
        await close(p);await tr.waitFor({state:'attached'});await button(tr,'details').click();await vr.waitFor({state:'attached'});
        await button(vr,'remove').click();await p.locator('.layui-layer-btn1:visible').last().click();assert.equal((await valuesData()).length,1);
        await button(vr,'remove').click();
        dict.writes.push(await mutate(p,vp+'remove/'+value.dataId,()=>p.locator('.layui-layer-btn0:visible').last().click()));
        await reload(p);await tr.waitFor({state:'attached'});await button(tr,'details').click();await values.waitFor({state:'attached'});
        assert.equal((await valuesData()).length,0);dict.afterValueDelete={types:1,values:0};await screenshot('dictionary-after-value-delete');
        return report;
    }catch(e){
        console.error(service,size,new URL(p.url()).pathname,'tables',await p.locator('.layui-table-view').evaluateAll(es=>es.map(x=>[x.getAttribute('lay-id'),x.getAttribute('lay-table-id')]))); throw e;
    }finally {await ctx.close();}
}

const browser=await launchChromium();
try{
    const out={at:new Date().toISOString(),browser:browser.version(),profile,viewports:sizes,comparisons:[]};
    const cookies={};
    for(const name of ['flask','rust']) cookies[name]=JSON.parse(await readFile(join(privateDir,name+'-session-fixture.json'),'utf8')).admin;
    for(const size of Object.keys(sizes)){
        const [a,b]=await Promise.all([compare(browser,'flask',flask,cookies.flask,size),compare(browser,'rust',rust,cookies.rust,size)]);
        for(const category of ['photo','dictionary']){
            const clean = v=>JSON.parse(JSON.stringify(v,(key,value)=>key==='csrfHeader'?undefined:value));
            assert.deepEqual(clean(a[category]),clean(b[category]),category+' outcomes differ');
        }
        out.comparisons.push({size,flask:a,rust:b});
        await writeFile(join(output,'operations.json'),JSON.stringify(out,null,2)+'\n');
        console.log('image + dictionary browser workflows',size);
    }
}finally{await browser.close();}
