import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { spawn, execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { readFile, writeFile } from 'node:fs/promises';
import { connect } from 'node:net';
import { basename, join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { isDeepStrictEqual } from 'node:util';
import { fileURLToPath } from 'node:url';
import { contextOptions,launchChromium } from './capture.mjs';

const [profile,flask,rust,privateDir,output]=process.argv.slice(2);
assert.equal(profile,'default');
assert(basename(privateDir).startsWith('pear-authenticated-'));
const tools=fileURLToPath(new URL('.',import.meta.url));
const origins={flask,rust};
for(const base of Object.values(origins)) {
    const u=new URL(base);
    assert(['localhost','127.0.0.1'].includes(u.hostname) && u.protocol==='http:' && u.port && !['18080','18081','18082'].includes(u.port));
}
const settings=JSON.parse(await readFile(join(privateDir,'mail-sinks.json')));
assert.notEqual(settings.flask,settings.rust);
// Build before the readiness timeout and signal the native process directly on teardown.
const bin=join(privateDir,'bin');
execFileSync(join(tools,'../../pear-admin-laravel'),['install','--bin-dir',bin],{cwd:privateDir});
const cli=join(bin,'pear-admin-laravel');
const sizes={desktop:{width:1440,height:900},narrow:{width:390,height:844}};
const recipients=['first@localhost.invalid','second@localhost.invalid'];
const content='本地 SMTP 验收邮件';
const report={profiles:['default'],purpose:'Disposable framework test accounts and two independent loopback SMTP sinks',cases:[]};

async function mailbox(kind,size) {
    const port=settings[kind];
    const folder=join(privateDir,'mail-'+kind+'-'+size);
    const child=spawn(cli,['__mailbox',String(port),folder],{cwd:privateDir,stdio:'ignore'});
    await once(child,'spawn');
    let stopped=false;
    async function stop() {
        if (stopped) return;
        stopped=true;
        if(child.exitCode===null && child.signalCode===null) {
            const exit=once(child,'exit');
            child.kill('SIGTERM');
            await exit;
        }
    }
    try {
        for(let i=0;i<50;i++){
            if(child.exitCode!==null || child.signalCode!==null) throw new Error(kind+' fixture mail server exited');
            const ready=await new Promise(ok=>{
                const sock=connect({host:'127.0.0.1',port});
                sock.once('connect',()=>{sock.end();ok(true);});
                sock.once('error',()=>ok(false));
            });
            if(ready) return {stop,messages:()=>JSON.parse(execFileSync(settings.python,
                [join(tools,'parity_mailbox_read.py'),folder],{encoding:'utf8'}))};
            await pause(100);
        }
        throw new Error(kind+' mailbox did not become ready');
    }catch(e){await stop();throw e;}
}

async function capture(page,name) {
    const bytes=await page.screenshot({path:join(output,name),animations:'disabled'});
    return {file:name,sha256:createHash('sha256').update(bytes).digest('hex')};
}
async function writeMail(page,subject,onFeedback) {
    await page.locator('button[lay-event=add]:visible').first().click();
    const dialog=page.frameLocator('.layui-layer iframe').first();
    await dialog.locator('[name=receiver]').fill(recipients.join(';'));
    await dialog.locator('[name=subject]').fill(subject);
    await dialog.locator('[name=content]').fill(content);
    const [result]=await Promise.all([page.waitForResponse(r=>r.request().method()==='POST'&&new URL(r.url()).pathname==='/system/mail/save',{timeout:90000}),
        dialog.locator('[lay-filter=mail-save]').click()]);
    let feedback=null;
    if(result.headers()['content-type']?.includes('json')) {
        feedback=await result.json();
        if(feedback?.msg) await dialog.getByText(feedback.msg,{exact:true}).first().waitFor();
    }
    if(onFeedback) await onFeedback();
    return {status:result.status(),feedback};
}
async function filter(page,subject) {
    const form=page.locator('[lay-filter=mail-query-form]');
    await form.locator('[name=subject]').fill(subject);
    const [res]=await Promise.all([page.waitForResponse(r=>{
        const u=new URL(r.url());return u.pathname==='/system/mail/data'&&u.searchParams.get('subject')===subject;
    }),form.locator('[lay-filter=mail-query]').click()]);
    assert.equal(res.status(),200);
    return await res.json();
}

async function checkMailLayout(page, size) {
    const form = page.locator('[lay-filter=mail-query-form]');
    const widths = size === 'desktop' ? [1440, 1074, 960, 720] : [640, 390, 320];
    const remove = page.locator('.layui-table-main [lay-event=remove]').first();
    for (const width of widths) {
        await page.setViewportSize({ width, height: sizes[size].height });
        const layout = await form.evaluate(el => {
            const controls = [...el.querySelectorAll('input, button')].map(c => c.getBoundingClientRect());
            const bounds = el.getBoundingClientRect();
            const [query, reset] = controls.slice(-2);
            return {
                count: controls.length,
                fits: controls.every(c => c.left >= bounds.left && c.right <= bounds.right && c.width > 0),
                rows: new Set(controls.map(c => c.top)).size,
                buttonsTogether: query.top === reset.top && query.right < reset.left,
            };
        });
        assert.ok(layout.count === 5 && layout.fits && layout.buttonsTogether, 'Mail filters at ' + width + 'px');
        if (width >= 720) assert.equal(layout.rows, 1, 'Mail filters at ' + width + 'px');
        assert.ok(await remove.evaluate(btn => {
            const cell = btn.closest('.layui-table-cell').getBoundingClientRect();
            const r = btn.getBoundingClientRect();
            return r.height >= 28 && r.left >= cell.left && r.right <= cell.right
                && r.top >= cell.top && r.bottom <= cell.bottom
                && Math.abs((r.top - cell.top) - (cell.bottom - r.bottom)) <= 1;
        }), 'Mail row action at ' + width + 'px');
        if (width === 1074) {
            const row = await remove.boundingBox();
            await page.screenshot({path: join(output, 'mail-query-1074.png'), animations: 'disabled',
                clip: {x: 0, y: 0, width, height: Math.ceil(row.y + row.height + 12)}});
        }
    }
    await page.setViewportSize(sizes[size]);
    await form.locator('[type=reset]').click();
    assert.equal(await form.locator('[name=subject]').inputValue(), '');
}

async function visit(browser,kind,size) {
    const sink=await mailbox(kind,size);
    const context=await browser.newContext(contextOptions(sizes[size]));
    const origin=origins[kind];
    const accounts=JSON.parse(await readFile(join(privateDir,kind+'-session-fixture.json')));
    const shots={};
    try {
        await context.route('**/*',r=>new URL(r.request().url()).origin===origin?r.continue():r.abort());
        await context.addCookies([{...accounts.admin,url:origin,httpOnly:true}]);
        const page=await context.newPage();page.setDefaultTimeout(10000);
        const subject='收件箱验收 '+size;
        await page.goto(origin+'/system/mail/');
        const sent=await writeMail(page,subject).catch(error=>{throw new Error(kind+' '+size+' sending failed',{cause:error});});
        assert.deepEqual(sent,{status:200,feedback:{success:true,msg:'增加成功'}});
        await page.locator('.layui-layer iframe').waitFor({state:'detached'});
        const listed=await filter(page,subject);
        assert.equal(listed.count,1);
        const row=listed.data[0];
        assert.equal(row.subject,subject);assert.equal(row.receiver,recipients.join(';'));assert.equal(row.content,content);
        await page.locator('.layui-table-main tr').filter({hasText:subject}).first().waitFor();
        shots.sent=await capture(page,size+'-'+kind+'-sent.png');
        if (kind === 'rust') await checkMailLayout(page, size);
        const inbox=sink.messages();
        assert.equal(inbox.length,1);
        assert.deepEqual(inbox[0].envelope_to,recipients);
        assert.equal(inbox[0].subject,subject);
        assert.equal(inbox[0].html,content);
        await page.locator('.layui-table-main tr').filter({hasText:subject}).first().locator('[lay-event=remove]').click();
        const [del]=await Promise.all([page.waitForResponse(r=>r.request().method()==='DELETE'&&new URL(r.url()).pathname==='/system/mail/remove/'+row.id),page.locator('.layui-layer-btn0').click()]);
        const removed=await del.json();assert.deepEqual(removed,{success:true,msg:'删除成功'});
        await page.reload();
        assert.equal((await filter(page,subject)).count,0);
        await sink.stop();
        const closedSubject='关闭 SMTP 验收 '+size;
        const failure=await writeMail(page,closedSubject,async()=>{
            shots.refusedMessage=await capture(page,size+'-'+kind+'-refusal-feedback.png');
        });
        await pause(1500);
        const staysOpen=await page.locator('.layui-layer iframe').isVisible();
        shots.refused=await capture(page,size+'-'+kind+'-refused.png');
        await page.goto(origin+'/system/mail/');
        const afterFailure=await filter(page,closedSubject);
        assert.equal(afterFailure.count,0);
        assert.equal(sink.messages().length,1);
        const logs=await (await context.request.get(origin+'/system/log/operateLog?limit=90')).json();
        const failureLog=logs.data.some(row=>row.url==='/system/mail/save' && !row.success);
        return {sent,received:inbox[0],listed:listed.count,removed,afterRemoval:0,failure,
            failureDialogOpen:staysOpen,afterFailure:afterFailure.count,failureLog,screenshots:shots};
    }finally {await sink.stop();await context.close();}
}

const browser=await launchChromium();
try{
    report.browser=browser.version();
    for(const [size,viewport] of Object.entries(sizes)){
        const [original,target]=await Promise.all([visit(browser,'flask',size),visit(browser,'rust',size)]);
        const same=['sent','received','listed','removed','afterRemoval','failure','failureDialogOpen','afterFailure','failureLog']
            .every(key=>isDeepStrictEqual(original[key],target[key]));
        report.cases.push({size,viewport,flask:original,rust:target,match:same});
        await writeFile(join(output,'mail.json'),JSON.stringify(report,null,2)+'\n');
        console.log('SMTP comparison:',size,'matched:',same);
    }
    assert(report.cases.every(x=>x.match),'SMTP differences recorded in mail.json');
}finally {await browser.close();}
