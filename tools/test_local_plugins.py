"""Exercise the standalone launcher without starting PostgreSQL, a build or a server."""
from graphlib import CycleError
import io
import json
import os
from pathlib import Path
import runpy
import shutil
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch


class LocalPlugins(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.dict(os.environ, {}, clear=True))
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        self.plugins = self.root / 'plugins'
        self.plugins.mkdir()
        launcher = self.root / 'tools/pear-local'
        launcher.parent.mkdir()
        shutil.copyfile(Path(__file__).with_name('pear-local'), launcher)
        self.enterContext(patch.object(sys, 'path', [str(Path(__file__).parent), *sys.path]))
        self.cli = runpy.run_path(str(launcher))
        self.events = self.root / 'events'

    def package(self, name, *, required=(), optional=(), default=True, hook=True):
        folder = self.plugins / name
        folder.mkdir()
        (folder / 'plugin.toml').write_text(
            f'[plugin]\nid = "{name}"\nname = "{name}"\nversion = "1.0.0"\n'
            f'default_enabled = {json.dumps(default)}\n[dependencies]\n'
            f'required = {json.dumps(required)}\noptional = {json.dumps(optional)}\n'
        )
        if hook:
            (folder / 'tools').mkdir()
            (folder / 'tools/local.py').write_text(f'''
def record(event):
    with open({str(self.events)!r}, "a") as events:
        print(event, "{name}", file=events)
record("load")
configured = False
def configure(env):
    global configured
    configured = True
    record("configure")
def start(env, launch, private):
    assert configured
    record("start")
''')

    def loaded(self):
        return [name for name, _ in self.cli['extensions']()]

    def test_defaults_explicit_empty_selection_and_environment_precedence(self):
        self.package('core')
        self.package('extra', default=False)
        self.assertEqual(self.loaded(), ['core'])
        (self.plugins / 'enabled.json').write_text('[]')
        self.assertEqual(self.loaded(), [])
        os.environ['PEAR_PLUGINS'] = ' extra, core, absent, '
        os.environ['PEAR_DISABLED_PLUGINS'] = ' core '
        self.assertEqual(self.loaded(), ['extra'])

    def test_disabled_required_provider_skips_all_dependants_before_import(self):
        self.package('provider')
        self.package('bridge', required=['provider'], hook=False)
        self.package('consumer', required=['bridge'])
        self.package('independent', optional=['consumer', 'absent'])
        (self.plugins / 'enabled.json').write_text('["consumer","bridge","provider","independent"]')
        os.environ['PEAR_DISABLED_PLUGINS'] = 'provider'
        self.assertEqual(self.loaded(), ['independent'])
        self.assertEqual(self.events.read_text().splitlines(), ['load independent'])

    def test_base_path_and_missing_required_plugin(self):
        self.package('enabled', default=False)
        self.package('broken', required=['missing'])
        os.environ['APP_BASE_PATH'] = 'alternate'
        alternate = self.root / 'alternate/plugins'
        alternate.mkdir(parents=True)
        (alternate / 'enabled.json').write_text('["enabled", "broken"]')
        self.assertEqual(self.loaded(), ['enabled'])

    def test_invalid_selection_and_cycles_do_not_execute_local_scripts(self):
        self.package('alpha', optional=['beta'])
        self.package('beta', required=['alpha'])
        state = self.plugins / 'enabled.json'
        state.write_text('{"alpha":true}')
        with self.assertRaises(ValueError):
            self.loaded()
        state.write_text('["alpha","beta"]')
        with self.assertRaises(CycleError):
            self.loaded()
        self.assertFalse(self.events.exists())

    def test_stop_helpers_includes_legacy_owned_process_records_only(self):
        private = self.cli['PRIVATE']
        private.mkdir(parents=True)
        for name in ('application', 'instance', 'old', 'elsewhere', 'plugin-example-local'):
            path = self.root if name != 'elsewhere' else self.root.parent
            record = dict(pid=10, started='example', command=f'python {path}/tools/example')
            (private / f'{name}.json').write_text(json.dumps(record))
        (private / 'settings.json').write_text('{}')
        stop = Mock()
        helpers = self.cli['stop_helpers']
        with patch.dict(helpers.__globals__, stop=stop):
            helpers()
        self.assertCountEqual([c.args[0] for c in stop.call_args_list], ['old', 'plugin-example-local'])

    def test_stop_all_on_unused_project_does_not_initialize_or_load_plugins(self):
        self.package('alpha')
        with patch.object(sys, 'argv', ['pear-local', 'stop', '--all']), patch('builtins.print'):
            self.cli['main']()
        self.assertFalse(self.cli['PRIVATE'].exists())
        self.assertFalse(self.events.exists())

    def test_launch_failure_does_not_leave_untracked_process(self):
        self.cli['PRIVATE'].mkdir(parents=True)
        with patch('subprocess.Popen') as popen, \
                patch.object(self.cli['pear_services'], 'process_field', side_effect=PermissionError):
            with self.assertRaises(PermissionError):
                self.cli['launch']('application', ['example'], {})
            popen.return_value.terminate.assert_called_once()
            popen.return_value.wait.assert_called_once()
        self.assertFalse((self.cli['PRIVATE'] / 'application.json').exists())

    def test_start_reuses_the_same_hooks_in_registration_order(self):
        self.package('alpha', required=['bridge'])
        self.package('bridge', required=['zulu'], hook=False)
        self.package('beta', optional=['zulu'])
        self.package('zulu')
        self.package('delta')
        (self.root / 'Cargo.toml').write_text('[package]\nname = "example"\n')
        probe = Mock()
        probe.open.side_effect = [OSError(), io.BytesIO(b'{"laravel":"test"}')]
        calls = {
            'check_web_port': Mock(),
            'instance': Mock(return_value={'db_secret': 'fake', 'key': 'fake'}),
            'postgres': Mock(),
            'run': Mock(return_value=Mock(stdout='1')),
            'launch': Mock(return_value=Mock(poll=Mock(return_value=None))),
            'build_opener': Mock(return_value=probe),
            'stop': Mock(),
            'print': Mock(),
        }
        main = self.cli['main']
        with patch.dict(main.__globals__, calls), patch.object(sys, 'argv', ['pear-local', 'start']):
            main()
        self.assertEqual(self.events.read_text().splitlines(), [
            f'{action} {name}' for action in ('load', 'configure', 'start')
            for name in ('delta', 'zulu', 'beta', 'alpha')
        ])


if __name__ == '__main__':
    unittest.main()
