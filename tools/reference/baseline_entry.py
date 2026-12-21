"""Flask CLI and web entry point, copied into each pinned source checkout."""

import json
import sys
from pathlib import Path

from applications import create_app
from applications.config import BaseConfig


source = Path(__file__).resolve().parent
# The upstream factory uses the absolute directory as Flask's import name.
# Register its actual module location so dotted directory names also resolve.
sys.modules[str(source)] = sys.modules[__name__]
fixture = source.parent
settings = json.loads((fixture / "settings.json").read_text())
BaseConfig.SQLALCHEMY_DATABASE_URI = f"sqlite:///{fixture / 'pear.sqlite3'}"
BaseConfig.SECRET_KEY = settings["secret"]
BaseConfig.UPLOADED_PHOTOS_DEST = str(source / "static" / "upload")
BaseConfig.SESSION_FILE_DIR = str(fixture / "sessions")
BaseConfig.PLUGIN_ENABLE_FOLDERS = []
BaseConfig.MAIL_SERVER = "127.0.0.1"
BaseConfig.MAIL_PORT = settings["smtp_port"]
BaseConfig.MAIL_USE_TLS = False
BaseConfig.MAIL_USE_SSL = False
BaseConfig.MAIL_USERNAME = None
BaseConfig.MAIL_PASSWORD = None
BaseConfig.MAIL_DEFAULT_SENDER = "reference@localhost.invalid"

app = create_app()
