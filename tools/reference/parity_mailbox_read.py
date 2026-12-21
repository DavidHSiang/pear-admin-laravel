"""Read a single synthetic delivery from the private comparison fixture."""
import json
from email import policy
from email.parser import BytesParser
from pathlib import Path
import sys

directory = Path(sys.argv[1]).resolve()
assert directory.parent.name.startswith("pear-authenticated-")
messages = sorted((directory/"new").glob("*"))
output = []
for path in messages:
    mail = BytesParser(policy=policy.default).parsebytes(path.read_bytes())
    body = mail.get_body(preferencelist=("html",))
    output.append({
        "envelope_to": sorted(mail.get_all("X-Envelope-To", [])),
        "sender": mail["X-Envelope-From"],
        "subject": str(mail["Subject"]),
        "html": body.get_content().strip() if body else None,
    })
print(json.dumps(output))
