import assert from 'node:assert/strict';
import {isDeepStrictEqual} from 'node:util';
import {join} from 'node:path';
import {readFile,writeFile} from 'node:fs/promises';

const reads=['/system/rights/configs','/system/rights/message','/system/rights/menu','/system/user/data',
    '/system/user/data?username=test','/system/user/data?page=2&limit=2','/system/role/data',
    '/system/role/getRolePower/1','/system/role/getRolePower/2','/system/power/selectParent','/system/dept/tree',
    '/system/dict/dictType/data','/system/dict/dictData/data?typeCode=local','/system/log/loginLog',
    '/system/log/operateLog','/system/file/table','/system/mail/data','/system/monitor/kill'];
function scrub(v,k=''){
    if(v===null)return null;
    if(Array.isArray(v))return v.map(item=>scrub(item));
    if(v!==null&&typeof v==='object')return Object.fromEntries(Object.entries(v).map(([k,val])=>[k,scrub(val,k)]));
    if(/password|token|secret/i.test(k))return '[withheld]';
    if(/^(create_time|update_time|create_at|update_at)$/.test(k) && typeof v==='string')return /\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d/.test(v)?'[timestamp]':'[other date format]';
    return v;
}
function differences(a,b,path='',out=[]){
    if(isDeepStrictEqual(a,b)||out.length===15)return out;
    if(a&&b&&typeof a==='object'&&typeof b==='object'){
        if(Array.isArray(a)&&Array.isArray(b)&&a.length!==b.length)out.push([path+'.length',a.length,b.length]);
        for(const k of new Set([...Object.keys(a),...Object.keys(b)])){
            if(out.length>=15)break;
            differences(a[k],b[k],path+'.'+k,out);
        }
    }else out.push([path,a??null,b??null]);
    return out;
}
export async function payloads(browser,flask,rust,privateDir,output){
    const contexts=await Promise.all(['flask','rust'].map(async (flavor,i)=>{
        const origin=[flask,rust][i];
        const sessions=JSON.parse(await readFile(join(privateDir,flavor+'-session-fixture.json'),'utf8'));
        const context=await browser.newContext({baseURL:origin});
        await context.addCookies([{...sessions.admin,url:origin,httpOnly:true}]);
        return context;
    }));
    const results=[];
    try{
        for(const path of reads){
            const data=await Promise.all(contexts.map(async c=>{
                const res=await c.request.get(path);
                assert.equal(res.status(),200,path);
                return scrub(await res.json());
            }));
            const diff=differences(...data);
            results.push({path,match:isDeepStrictEqual(...data),diff});
        }
    }finally{await Promise.all(contexts.map(c=>c.close()));}
    await writeFile(join(output,'payloads.json'),JSON.stringify(results,null,2)+'\n');
    assert(results.every(r=>r.match),'Seeded response differences: inspect payloads.json');
    console.log('Seeded JSON comparisons',results.filter(r=>r.match).length,'/',results.length);
}
