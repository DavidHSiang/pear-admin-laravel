"""Local development capture for the mail plugin."""
import os
import smtplib
import socket
import sys
import time
from pathlib import Path

SMTPPORT = int(os.environ.get('PEAR_SMTP_PORT', '11026'))


def configure(env):
    if not os.environ.get('MAIL_HOST'):
        env.update(MAIL_HOST='127.0.0.1', MAIL_PORT=str(SMTPPORT),
                   MAIL_ENCRYPTION='none', MAIL_FROM_ADDRESS='pear@localhost.invalid')


def start(env, launch, private):
    if os.environ.get('MAIL_HOST'):
        return
    port = SMTPPORT
    with socket.socket() as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        try:
            if port == int(env['SERVER_PORT']):
                raise OSError('Application port')
            probe.bind(('127.0.0.1', port))
        except OSError:
            if 'PEAR_SMTP_PORT' in os.environ:
                raise ValueError(f'本机邮箱端口 {port} 不可用，请检查 PEAR_SMTP_PORT。') from None
            probe.bind(('127.0.0.1', 0))
            port = probe.getsockname()[1]
    if port != SMTPPORT:
        env['MAIL_PORT'] = str(port)
        print(f'本机测试邮箱使用端口 {port}。')
    proc = launch('smtp', [sys.executable, str(Path(__file__).with_name('pear-mailbox')), str(port),
                           str(private/'mailbox')], env)
    for _ in range(50):
        if proc.poll() is not None:
            sys.exit('SMTP listener exited; see storage/pear-local/plugin-mail-smtp.log')
        try:
            with smtplib.SMTP('127.0.0.1', port, local_hostname="localhost", timeout=1) as client:
                client.noop()
            return
        except OSError:
            time.sleep(.1)
    sys.exit('Local SMTP readiness timed out')
