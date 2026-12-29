"""Exercise real Tk callbacks with a temporary hub. Never access the system clipboard."""
import importlib.util
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tkinter as tk
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("panel",Path(__file__).resolve().parents[1]/"invites.py")
panel = importlib.util.module_from_spec(spec)
spec.loader.exec_module(panel)
binary = str(Path(sys.argv[1]).resolve())
with tempfile.TemporaryDirectory() as tmp:
    db = Path(tmp)/"test.db"
    def call(*args):
        return subprocess.run([binary,*args],text=True,capture_output=True,timeout=10,
                              env=dict(os.environ,NERO_HUB_DB=str(db)))
    call("join","alice").check_returncode()
    root = tk.Tk()
    root.withdraw()
    try:
        ui = panel.Panel(root,binary,db,"alice")
        assert ui.copy.instate(["disabled"])
        ui.make.invoke()
        with patch.object(root,"clipboard_clear"),patch.object(root,"clipboard_append") as copy:
            ui.copy.invoke()
            uri = re.search(r"nerohub://join/v1/[a-f0-9]{32}",copy.call_args.args[0])[0]
        ui.cancel.invoke()
        assert call("connect","gemini","lab",uri).returncode
        ui.make.invoke()
        newer = call("invite-link","alice","collab").stdout.strip()
        ui.cancel.invoke()
        call("connect","gemini","second",newer).check_returncode()
        ui.make.invoke()
        uri = re.search(r"nerohub://join/v1/[a-f0-9]{32}",ui.payload)[0]
        call("connect","gemini","lab",uri).check_returncode()
        assert call("connect","gemini","lab",uri).returncode
        ui.refresh()
        assert "@lab" in ui.listing.get(0)
        ui.expire()
        assert ui.copy.instate(["disabled"]) and not ui.payload
        print("PASS invitation creation, copy callback, cancellation, single use and listing")
    finally:
        root.destroy()
