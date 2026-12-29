"""Run the Azurite test with container SAS tokens, never the disposable signing key."""

import base64
import datetime
import hmac
import os
import sys
import urllib.parse

key = base64.b64decode(os.environ.pop("AZURE_STORAGE_ACCOUNT_KEY"), validate=True)
account = os.environ["TEST_MOOT_AZURE_STORAGE_ACCOUNT_NAME"]
container = os.environ["TEST_MOOT_AZURE_CONTAINER"]
expiry = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(minutes=15)


def sas(permissions):
    fields = {"sv": "2023-11-03", "sr": "c", "sp": permissions, "se": expiry.strftime("%Y-%m-%dT%H:%M:%SZ")}
    # Blob service SAS (2020-12-06 and later). The TLS proxy talks HTTP to Azurite, so omit spr.
    signed = "\n".join([
        permissions, "", fields["se"], f"/blob/{account}/{container}", "", "", "", fields["sv"], fields["sr"],
        "", "",  # snapshot and encryption scope
        "", "", "", "", "",  # response header overrides
    ])
    fields["sig"] = base64.b64encode(hmac.digest(key, signed.encode(), "sha256"))
    return urllib.parse.urlencode(fields)


os.environ["TEST_MOOT_AZURE_SAS_TOKEN"] = sas("rcwdl")
os.environ["TEST_MOOT_AZURE_READ_ONLY_SAS_TOKEN"] = sas("rl")
os.execv(sys.argv[1], sys.argv[1:])
