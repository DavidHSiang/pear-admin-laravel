import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { access, lstat, mkdir, mkdtemp, readFile, realpath, rename } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { pluginCases, pluginControlCases } from './parity_authenticated_plugins.mjs';

const [command,batch,selected] = process.argv.slice(2);
assert(['hello','assisted','check-plugins','replay'].includes(command) && /^[a-zA-Z0-9_-]{1,100}$/.test(batch??''),
    'Usage: node tools/reference/plugins.mjs <hello|assisted|check-plugins|replay> <batch> [configuration]');
const tools = fileURLToPath(new URL('.',import.meta.url));
const archive = resolve(process.env.REF_ARCHIVE_ROOT ?? join(tools,'.local/archive'));
const base = join(archive,batch);
assert.equal(await realpath(base),base);
const owner = JSON.parse(await readFile(join(base,'.pear-owner.json')));
assert.equal(owner.batch,batch);
assert.equal(owner.commit,'97eda740fee635740f145757a6ced9488f9e6174');
const directory=join(base,'plugins');
await mkdir(directory,{recursive:true});
assert.equal(await realpath(directory),directory);
const configs=['default','helloworld','replacePage','realip','giftManager','restored'];
const casesFor = config => pluginCases[config] ?? pluginControlCases;
const registry=JSON.parse(await readFile(join(base,'inventory/registration.json')));
assert.equal(registry.batch_id,batch);
async function check(config,folder=join(directory,config)) {
    const data=JSON.parse(await readFile(join(folder,'observations.json')));
    assert.equal(data.profile,config);
    assert.equal(data.browser,'148.0.7778.96');
    const registrations=registry.profiles[config];
    assert.deepEqual(registrations.effective_plugins,['default','restored'].includes(config)?[]:[config]);
    assert.equal(registrations.app_cli.gift?.includes('init')??false,config==='giftManager');
    for(const size of ['desktop','narrow']) for(const item of casesFor(config)) {
        const row=data.cases.find(r=>r.size===size && r.name===item.name && r.role===item.role);
        assert(row,config+' missing '+size+' '+item.name);
        for(const flavor of ['flask','rust']) {
            const o=row[flavor];
            assert.equal(o.screenshot,[size,item.name,flavor].join('-')+'.png');
            const image=await readFile(join(folder,o.screenshot));
            assert.equal(createHash('sha256').update(image).digest('hex'),o.sha256);
            assert.deepEqual([image.readUInt32BE(16),image.readUInt32BE(20)], size==='desktop'?[1440,900]:[390,844]);
            assert.equal(o.status,item.status??200,config+' '+item.name+' '+flavor);
            if (item.action==='plugin-gift-lifecycle') assert.deepEqual(o.action,
                {steps:['添加成功','编辑成功','禁用成功','启用成功','删除成功'],afterRefresh:true,filteredRows:1,afterDelete:0});
            if (item.action?.startsWith('plugin-proxy-')) assert.equal(o.action.observedSource,config==='realip'?'192.0.2.24':'127.0.0.1');
        }
        assert(row.pixel_difference && row.pixel_difference.total>0,'Missing screenshot comparison');
    }
    return data;
}

async function exists(path) {try { await access(path); return true; } catch(err){if(err.code==='ENOENT')return false; throw err;}}
async function capture(config,target) {
    if (await exists(join(target,config))) {
        assert((await lstat(join(target,config))).isDirectory());
        await check(config,join(target,config));
        return;
    }
    const pending=await mkdtemp(join(target,'.capture-'));
    const run=spawnSync(process.env.REF_PYTHON??'python3',[join(tools,'parity_authenticated.py'),'--batch',batch,
        '--output',pending,'--profiles',config],{stdio:'inherit',env:{...process.env,PEAR_PLUGIN_CONTROLS_ONLY:'1'}});
    if (run.error) throw run.error;
    assert.equal(run.status,0,'Incomplete private run '+pending);
    await check(config,join(pending,config));
    await rename(join(pending,config),join(target,config));
}

if(command==='replay') {
    assert(configs.includes(selected),'Choose a registered configuration');
    const repeat=await mkdtemp(join(directory,'replay-'));
    await capture(selected,repeat);
    console.log('Replay:',repeat);
} else {
    const selectedConfigs=command==='hello'?['default','helloworld']:configs;
    for (const config of selectedConfigs) {
        if(command!=='check-plugins') await capture(config,directory);
        await check(config);
        console.log(config, 'verified');
    }
    if(selectedConfigs.includes('restored')){
        const migrationPath=join(directory,'gift-migration.json');
        if(command==='assisted' && !await exists(migrationPath)) {
            const run=spawnSync(process.env.REF_PYTHON??'python3',[join(tools,'parity_plugins_migration.py'),batch],{stdio:'inherit'});
            assert.equal(run.status,0,'Flask gift migration failed');
        }
        const migration=JSON.parse(await readFile(migrationPath));
        assert.equal(migration.commit,owner.commit);
        assert.equal(migration.batch,batch);
        assert.deepEqual(migration.commands.map(r=>[r.argv.join(' '),r.exit]),
            ['db init','db migrate','db upgrade','admin init','gift init'].map(cmd=>[cmd,0]));
        assert.equal(migration.gift_rows.length,2);
        assert.equal(migration.menu_permissions.length,4);
        const a=await check('default'), b=await check('restored');
        for(const obj of a.cases) {
            const other=b.cases.find(r=>r.name===obj.name&&r.size===obj.size);
            for(const s of ['rust','flask']) assert.deepEqual(obj[s].action,other[s].action);
        }
        assert(Object.values(registry.recovery).every(Boolean));
    }
}
