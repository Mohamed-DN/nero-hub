"""Black-box test for two persistent JSON-RPC sessions. No network by default."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from contextlib import ExitStack

with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
    env = dict(os.environ, NERO_HUB_DB=str(Path(tmp)/"test.db"))
    def start(actor, guest=False):
        if sys.argv[1] == "--ssh":
            cmd = ["ssh", "-T", "-F", sys.argv[2], actor, "ignored-command"]
        else:
            if not guest:
                subprocess.run([sys.argv[1],"join",actor],env=env,check=True)
            cmd = [sys.argv[1],"peer",actor]
        p = stack.enter_context(subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                                 env=env, text=True))
        def rpc(method, params):
            print(json.dumps(dict(jsonrpc="2.0", id=1, method=method, params=params)), file=p.stdin, flush=True)
            return json.loads(p.stdout.readline())["result"]
        rpc("initialize",{})
        print('{"jsonrpc":"2.0","method":"notifications/initialized"}',file=p.stdin,flush=True)
        allowed = rpc("tools/list",{})["tools"][0]["inputSchema"]["properties"]["command"]["enum"]
        if guest:
            assert set(allowed)=={"links","notes","share","ack","inbox","receipts","tell","wait","wait-ack"}
        else:
            assert set(allowed)=={"session","sessions","knock","target","ack","inbox","receipts","tell","wake","wait","wait-ack"}
        def call(command,*args,error=False):
            result = rpc("tools/call",dict(name="nero",arguments=dict(command=command,args=args)))
            assert result["isError"] == error, result
            return result["content"][0]["text"]
        return call

    alice, bob = start("alice"), start("bob")
    alice("prefer","alice",error=True)
    alice("pause","task","1","stop",error=True)
    alice("restart","p","stale","task",error=True)
    handle=bob("session","demo","new","busy","long")
    assert handle in alice("sessions","demo")
    mail=alice("knock","demo","review","bob",handle,"suggest-new","switch","checkpoint")
    number=mail.split("#")[1]
    assert bob("target",number)=="demo "+handle+" suggest-new"
    bob("ack",number)
    alice("tell","task","@all","flood","no",error=True)
    request = ("wake","task","@bob","req1","review")
    receipt = alice(*request)
    assert alice(*request)==receipt
    key = receipt.split("#")[1]
    assert alice("inbox","bob")=="EMPTY"
    alice("ack",key,error=True)
    assert "review" in bob("inbox")
    bob("ack",key)
    assert alice("wait-ack",key,"0")=="ACK"
    bob("tell","task","alice","req2","reviewed")
    assert "reviewed" in alice("inbox")
    if sys.argv[1] != "--ssh":
        def cli(*args):
            return subprocess.check_output([sys.argv[1],*args],env=env,text=True).strip()
        link=cli("invite-link","alice","core")
        guest=cli("connect","assistant","research",link).split()[0].split("=")[1]
        chat=start(guest,guest=True)
        chat("share","bob","test","not linked",error=True)
        chat("session","other","new","busy","normal",error=True)
        chat("share","alice","test","synthetic fixture")
        assert "synthetic fixture" in cli("notes","alice")
        cli("unlink","alice",guest)
        chat("notes",error=True)
    print("Peer round trip and access checks passed")
