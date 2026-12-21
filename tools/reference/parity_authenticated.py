#!/usr/bin/env python3
"""Compare the pinned Flask and native Rust UI on new, private loopback fixtures."""
import argparse
import base64
import contextlib
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import build_opener, ProxyHandler
from types import SimpleNamespace

import flask_fixture as fixture
import registration

TOOLS = Path(__file__).resolve().parent
ROOT = TOOLS.parent.parent
LOCAL = TOOLS / '.local'
PROFILES = ['default', 'helloworld', 'replacePage', 'realip', 'giftManager', 'restored']


def port():
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        return sock.getsockname()[1]


def command(argv, log, **kw):
    with log.open('ab') as stream:
        result = subprocess.run(argv, stdout=stream, stderr=stream, **kw)
    if result.returncode:
        # Error reports never include argv, environment values or cookies.
        diagnostics = log.read_text(errors='replace').splitlines()[-8:]
        diagnostics = [line for line in diagnostics if not any(x in line.lower() for x in ['cookie','postgres://','postgresql://','password','secret','base64:'])]
        raise RuntimeError(f'{Path(argv[0]).name} failed ({result.returncode}): ' + '\n'.join(diagnostics))


@contextlib.contextmanager
def serving(args, cwd, env, log):
    with log.open('ab') as f:
        p = subprocess.Popen(args, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                             stdout=f, stderr=f, start_new_session=True)
        try:
            yield p
        finally:
            if p.poll() is None:
                os.killpg(p.pid, signal.SIGTERM)
                try:
                    p.wait(6)
                except subprocess.TimeoutExpired:
                    os.killpg(p.pid, signal.SIGKILL)
                    p.wait()


def ready(proc, url):
    http = build_opener(ProxyHandler({}))
    for _ in range(80):
        if proc.poll() is not None:
            raise RuntimeError('Browser fixture service exited before readiness')
        try:
            with http.open(url, timeout=.5) as res:
                if res.status == 200:
                    return
        except OSError:
            time.sleep(.15)
    raise RuntimeError('Browser fixture readiness timed out')


def flask_test_sessions(dest):
    sys.path.insert(0, os.getcwd())
    from baseline_entry import app
    from applications.extensions import db
    from applications.models import User
    with app.app_context():
        db.create_all()
    names = {}
    for name in ['admin','test','wind']:
        with app.app_context():
            user = User.query.filter_by(username=name).one()
            uid = str(user.id)
            codes = [p.code for r in user.role if r.enable for p in r.power if p.enable]
        client = app.test_client()
        with client.session_transaction() as s:
            s['_user_id'] = uid
            s['_fresh'] = True
            s['permissions'] = codes
        outcome = client.get('/system/rights/configs')
        if outcome.status_code != 200 or outcome.get_json()['tab']['max'] != 30:
            raise RuntimeError('Flask test session fixture did not authenticate')
        key = app.config.get('SESSION_COOKIE_NAME','session')
        cookie = client.get_cookie(key)
        names[name] = dict(name=key,value=cookie.value)
    with open(dest, 'x') as f:
        json.dump(names, f)


def single(profile, args, inputs, target):
    pg, py, source, pristine = inputs
    origin = target / profile
    origin.mkdir(exist_ok=False)
    with tempfile.TemporaryDirectory(prefix='pear-authenticated-') as folder:
        work = Path(folder).resolve()
        log = work/'setup.log'
        flask_port,rust_port,pg_port = port(),port(),port()
        private = secrets.token_urlsafe(32)
        pgdata=work/'pg'
        command([pg/'initdb','-D',pgdata,'-U','visual','--pwfile=/dev/stdin','--auth=scram-sha-256',
                 '--locale=C','--encoding=UTF8'],log,input=(private+'\n').encode())
        command([pg/'pg_ctl','-D',pgdata,'-l',work/'pg.log','-o',
                 f"-h 127.0.0.1 -p {pg_port} -c unix_socket_directories=''","-w","start"],log)
        try:
            base = {**os.environ, 'PGPASSWORD':private}
            command([pg/'createdb','-h','127.0.0.1','-p',str(pg_port),'-U','visual','pear_browser_parity'],log,env=base)
            plugin = '' if profile in ('default','restored') else profile
            uflask = f'http://127.0.0.1:{flask_port}'
            urust = f'http://localhost:{rust_port}'
            env = {**os.environ, 'APP_KEY':'base64:'+base64.b64encode(secrets.token_bytes(32)).decode(),
                   'APP_ENV':'testing','APP_DEBUG':'false','APP_URL':urust,'SERVER_PORT':str(rust_port),
                   'SERVER_HOST':'127.0.0.1','SESSION_DRIVER':'database','SESSION_ENCRYPT':'true',
                   'SESSION_COOKIE':'pear_visual_fixture','PEAR_PARITY_RUN':str(work),'PEAR_PLUGINS':plugin,
                   'DATABASE_URL':f'postgres://visual:{private}@127.0.0.1:{pg_port}/pear_browser_parity',
                   'DB_CONNECTION':'postgres','INERTIA_SSR':'false','CACHE_STORE':'memory'}
            if args.operations or args.journeys:
                site=work/'native-site'
                site.mkdir()
                for resource in ('public','resources','database'):
                    (site/resource).symlink_to(ROOT/resource,target_is_directory=True)
                (site/'storage').mkdir()
                env['APP_BASE_PATH']=str(site)
            tar = work/'source.tar'
            with tar.open('xb') as f:
                subprocess.run(['git','--no-replace-objects','-C',source,'archive',fixture.COMMIT],stdout=f,check=True)
            fi = registration._fixture(work,'original',tar,[plugin] if plugin else [],pristine)
            if args.mail:
                flask_smtp,rust_smtp=port(),port()
                settings=json.loads((fi/'settings.json').read_text())
                settings['smtp_port']=flask_smtp
                fixture.write_json(fi/'settings.json',settings)
                env.update(MAIL_HOST='127.0.0.1',MAIL_PORT=str(rust_smtp),MAIL_ENCRYPTION='none',
                           MAIL_USERNAME='',MAIL_PASSWORD='',MAIL_FROM_ADDRESS='reference@localhost.invalid')
                fixture.write_json(work/'mail-sinks.json',dict(flask=flask_smtp,rust=rust_smtp,python=str(py)))
            flask_env={**os.environ,'FLASK_SKIP_DOTENV':'1'}
            fcli=[py,'-m','flask','--app','baseline_entry:app']
            command([py,__file__,'--flask-fixture',work/'flask-session-fixture.json'],log,cwd=fi/'source',env=flask_env)
            exe = ROOT/'target/debug/pear-admin-laravel'
            command([exe,'migrate','--force'],log,cwd=ROOT,env=env)
            if profile=='giftManager':
                command([*fcli,'gift','init'],log,cwd=fi/'source',env=flask_env)
                command([exe,'gift','init'],log,cwd=ROOT,env=env)
            command(['cargo','test','--locked','--test','pear_auth','prepare_authenticated_browser_fixture','--',
                     '--ignored','--exact','--test-threads=1'],log,cwd=ROOT,env=env)
            with serving([*fcli,'run','--host','127.0.0.1','--port',str(flask_port),'--no-reload'],fi/'source',flask_env,work/'flask.log') as fp, \
                 serving([exe,'serve'],ROOT,env,work/'rust.log') as rp:
                ready(fp,uflask+'/system/passport/login')
                ready(rp,urust+'/api/version')
                script = ('parity_journeys.mjs' if args.journeys else
                          'parity_authenticated_operations.mjs' if args.operations else
                          'parity_mail.mjs' if args.mail else 'parity_authenticated.mjs')
                subprocess.run(['node',TOOLS/script,profile,uflask,urust,work,origin],check=True,cwd=ROOT)
            if not (args.journeys or args.operations or args.mail):
                subprocess.run([py,__file__,'--measure',str(origin)],check=True)
        finally:
            command([pg/'pg_ctl','-D',pgdata,'-m','fast','-w','stop'],log)


def measure(folder):
    from PIL import Image, ImageChops
    manifest = json.loads((folder/'observations.json').read_text())
    for case in manifest['cases']:
        images=[]
        for flavor in ['flask','rust']:
            shot = case[flavor]['screenshot']
            images.append(Image.open(folder/shot).convert('RGB'))
        diff=ImageChops.difference(*images)
        mask=ImageChops.lighter(diff.getchannel(0),ImageChops.lighter(diff.getchannel(1),diff.getchannel(2)))
        hist=mask.histogram(); total=sum(hist)
        case['pixel_difference']={'total':total,'changed':total-hist[0],'changed_over_16':sum(hist[17:])}
    fixture.write_json(folder/'observations.json',manifest)


def main():
    if sys.argv[1:2] == ['--flask-fixture']:
        return flask_test_sessions(sys.argv[2])
    if sys.argv[1:2] == ['--measure']:
        return measure(Path(sys.argv[2]))
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--batch',required=True)
    scenarios=parser.add_mutually_exclusive_group()
    scenarios.add_argument('--journeys',action='store_true')
    scenarios.add_argument('--operations',action='store_true')
    scenarios.add_argument('--mail',action='store_true')
    parser.add_argument('--output',required=True,type=Path)
    parser.add_argument('--profiles',nargs='+',choices=PROFILES,default=PROFILES)
    options=parser.parse_args()
    output=options.output.resolve()
    if LOCAL not in output.parents:
        parser.error('Place output below tools/reference/.local')
    output.mkdir(parents=True,exist_ok=True)
    archive=Path(os.environ.get('REF_ARCHIVE_ROOT',LOCAL/'archive')).resolve()
    batch=archive.parent/'runs'/options.batch
    if batch.resolve().parent != archive.parent/'runs':
        parser.error('Invalid reference batch')
    observed=json.loads((archive/options.batch/'inventory/registration.json').read_text())
    fi=fixture.generation(SimpleNamespace(run_dir=batch,batch=options.batch))
    py=fi/'venv/bin/python'
    source=batch/'upstream.git'
    fixture.verify_source(source)
    pristine=batch/observed['fixture_run']/'pristine.sqlite3'
    pg=Path(os.environ['REF_PG_BIN']) if 'REF_PG_BIN' in os.environ else next((ROOT/'target/reference-tools').glob('postgresql-18*/bin'))
    subprocess.run(['cargo','build','--locked'],check=True,cwd=ROOT)
    for profile in options.profiles:
        print('Capturing',profile,flush=True)
        single(profile,options,(pg,py,source,pristine), output)


if __name__ == '__main__':
    os.umask(0o077)
    main()
