import assert from 'node:assert/strict';
import {readFile,writeFile} from 'node:fs/promises';
import {join} from 'node:path';

async function replay(context,origin){
    const page=await context.newPage();
    await page.goto(origin+'/');
    const token=await page.locator('meta[name="csrf-token"]').first().getAttribute('content',{timeout:1000}).catch(()=>null);
    const calls=[];
    async function req(method,route,data,form=false){
        const headers=token?{'X-CSRF-TOKEN':token}:{};
        const options={method,headers};
        if(data)options[form?'form':'data']=data;
        const res=await context.request.fetch(origin+route,options);
        assert.equal(res.status(),200,method+' '+route);
        const body=await res.json();
        calls.push({method,route:route.replace(/\/\d+(?=$|\?)/g,'/{id}').split('?')[0],status:res.status(),message:body.msg??null});
        if('success' in body)assert.equal(body.success,true,route+' '+body.msg);
        return body;
    }
    const dept={parentId:'1',deptName:'对照部门',status:'1',sort:'2',leader:'人员',phone:'',address:'本地',email:''};
    const power={parentId:'1',powerType:'2',powerName:'对照权限',powerCode:'local:sample',powerUrl:'',openType:'_iframe',sort:'2',icon:'layui-icon layui-icon-auz'};
    const role={roleCode:'local-parity',roleName:'对照角色',sort:'3',enable:'1',details:'本地夹具'};
    await req('POST','/system/dept/save',dept);
    const did=(await req('GET','/system/dept/tree')).data.find(i=>i.dept_name===dept.deptName).id;
    await req('POST','/system/power/save',power);
    const pid=(await req('GET','/system/power/selectParent')).data.find(i=>i.powerName===power.powerName).powerId;
    await req('POST','/system/role/save',role);
    const rid=(await req('GET','/system/role/data')).data.find(i=>i.name===role.roleName).id;
    const user={username:'journey-test',realName:'对照成员',password:'fixture-pass',roleIds:String(rid),deptId:String(did)};
    await req('POST','/system/user/save',user);
    const uid=(await req('GET','/system/user/data?username=journey-test')).data[0].id;
    await req('PUT','/system/role/saveRolePower',{roleId:String(rid),powerIds:String(pid)},true);
    const checked=(await req('GET','/system/role/getRolePower/'+rid)).data.find(i=>String(i.powerId)===String(pid));
    assert.equal(checked.checkArr,'1');
    const specs=[
        ['user','userId',uid,{...user,realName:'成员编辑'}],
        ['role','roleId',rid,{...role,roleName:'角色编辑'}],
        ['power','powerId',pid,{...power,powerName:'权限编辑'}],
        ['dept','deptId',did,{...dept,deptName:'部门编辑'}]
    ];
    for(const [name,idName,id,record] of specs){
        const key={[idName]:String(id)};
        await req('PUT','/system/'+name+'/update',{...record,...key});
        for(const op of ['disable','enable'])await req('PUT','/system/'+name+'/'+op,key);
    }
    assert.equal((await req('GET','/system/user/data?username=journey-test')).data[0].realname,'成员编辑');
    assert((await req('GET','/system/dept/tree')).data.some(d=>d.dept_name==='部门编辑'));
    assert((await req('GET','/system/role/data')).data.some(r=>r.name==='角色编辑'));
    assert((await req('GET','/system/power/selectParent')).data.some(p=>p.powerName==='权限编辑'));
    for(const [name,,id] of specs)await req('DELETE','/system/'+name+'/remove/'+id);
    assert.equal((await req('GET','/system/user/data?username=journey-test')).count,0);
    return calls;
}
export async function organization(browser,flask,rust,privateDir,output) {
    const results={};
    for(const [flavor,origin] of Object.entries({flask,rust})){
        const s=JSON.parse(await readFile(join(privateDir,flavor+'-session-fixture.json'),'utf8'));
        const c=await browser.newContext();
        try{
            await c.addCookies([{...s.admin,url:origin,httpOnly:true}]);
            results[flavor]=await replay(c,origin);
        }finally{await c.close();}
    }
    await writeFile(join(output,'organization.json'),JSON.stringify(results,null,2)+'\n');
    assert.deepEqual(results.rust,results.flask);
    console.log('Organization HTTP workflow',results.rust.length,'paired responses');
}
