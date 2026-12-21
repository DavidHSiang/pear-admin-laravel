"""Local development capture for the mail plugin."""
import os
import smtplib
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
    proc = launch('smtp', [sys.executable, str(Path(__file__).with_name('pear-mailbox')), str(SMTPPORT),
                           str(private/'mailbox')], env)
    for _ in range(50):
        if proc.poll() is not None:
            sys.exit('SMTP listener exited; see storage/pear-local/plugin-mail-smtp.log')
        try:
            with smtplib.SMTP('127.0.0.1', SMTPPORT, local_hostname="localhost", timeout=1) as client:
                client.noop()
            return
        except OSError:
            time.sleep(.1)
    sys.exit('Local SMTP readiness timed out')
