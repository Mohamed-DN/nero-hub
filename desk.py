"""Small operator panel. No background polling and no shell interpolation."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tkinter as tk
from tkinter import ttk
from concurrent.futures import ThreadPoolExecutor
from uuid import uuid4

BASE = Path(sys.executable if getattr(sys,"frozen",False) else __file__).resolve().parent
FLAGS = getattr(subprocess, "CREATE_NO_WINDOW", 0)

def request(profile, calls):
    host = profile.get("ssh")
    env = os.environ.copy()
    if host:
        if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,62}", host):
            raise ValueError("Profilo SSH non valido")
        cmd = ["ssh","-T","-oBatchMode=yes","-oStrictHostKeyChecking=yes","-oConnectTimeout=5",
               "-oClearAllForwardings=yes","-oForwardAgent=no",host]
    else:
        binary = BASE / ("nero-hub.exe" if os.name=="nt" else "nero-hub")
        env["NERO_HUB_DB"] = str(Path(profile["database"]).expanduser().resolve())
        cmd = [str(binary),"peer",profile["actor"]]
    frames = [dict(jsonrpc="2.0",method="initialize",id=0,params={"protocolVersion":"2025-11-25",
              "capabilities":{},"clientInfo":{"name":"desk","version":"0.3.0"}}),
              dict(jsonrpc="2.0",method="notifications/initialized")]
    for i,(command,*args) in enumerate(calls,1):
        frames.append(dict(jsonrpc="2.0",method="tools/call",id=i,
            params=dict(name="nero",arguments=dict(command=command,args=args))))
    data = "".join(json.dumps(f)+"\n" for f in frames)
    p = subprocess.run(cmd,input=data,capture_output=True,encoding="utf-8",timeout=12,
                       creationflags=FLAGS,env=env,check=True)
    replies = [json.loads(line) for line in p.stdout.splitlines()]
    if [r["id"] for r in replies] != list(range(len(calls)+1)):
        raise ValueError("Risposta incompleta")
    results = [r["result"] for r in replies[1:]]
    if any(r["isError"] for r in results):
        raise ValueError("Richiesta rifiutata. Verifica contatto e ricevute.")
    return [r["content"][0]["text"] for r in results]

def main():
    root=tk.Tk()
    root.title("Nero Hub   /   Desk")
    root.geometry("740x590")
    root.minsize(630,550)
    root.configure(bg="#102536")
    tk.Label(root,text="Nero Hub    /    Messaggi",font=("Segoe UI",18,"bold"),
             fg="white",bg="#102536",anchor="w",padx=24,pady=16).pack(fill="x")
    panel=ttk.Frame(root,padding=22)
    panel.pack(fill="both",expand=True)
    panel.columnconfigure(1,weight=1)
    panel.rowconfigure(5,weight=1)
    try:
        profile=json.loads((BASE/"team.local.json").read_text(encoding="utf-8-sig"))
        contacts=profile["contacts"]
        if not isinstance(contacts,list) or not contacts or not all(isinstance(c,str) for c in contacts):
            raise ValueError()
    except (OSError,ValueError,TypeError,KeyError):
        ttk.Label(panel,text="Serve il profilo del team. Chiedi il file team.local.json a chi gestisce Nero Hub.").pack()
        root.mainloop()
        return
    status=tk.StringVar(value="Connessione in corso…")
    ttk.Label(panel,textvariable=status).grid(row=0,columnspan=3,sticky="w",pady=(0,12))
    ttk.Label(panel,text="Destinatario  ").grid(row=1,column=0,sticky="w")
    dest=ttk.Combobox(panel,values=contacts,state="readonly")
    dest.current(0)
    dest.grid(row=1,column=1,sticky="ew")
    wake=tk.BooleanVar()
    ttk.Checkbutton(panel,text="Richiedi attenzione",variable=wake).grid(row=1,column=2,padx=10)
    draft=tk.StringVar()
    entry=ttk.Entry(panel,textvariable=draft,font=("Segoe UI",11))
    entry.grid(row=2,column=0,columnspan=2,sticky="ew",pady=12)
    send=ttk.Button(panel,text="Invia")
    send.grid(row=2,column=2,sticky="ew",padx=(10,0))
    count=ttk.Label(panel,text="0 / 240 caratteri")
    count.grid(row=3,columnspan=3,sticky="w")
    draft.trace_add("write",lambda *_:count.configure(text=f"{len(draft.get())} / 240 caratteri"))
    ttk.Label(panel,text="In arrivo   ·   seleziona per confermare",font=("Segoe UI",11,"bold")).grid(row=4,columnspan=2,sticky="w",pady=8)
    refresh=ttk.Button(panel,text="Aggiorna")
    refresh.grid(row=4,column=2,sticky="ew",padx=(10,0))
    box=tk.Listbox(panel,height=5,font=("Segoe UI",11),exportselection=False)
    box.grid(row=5,columnspan=3,sticky="nsew")
    preview=tk.Text(panel,wrap="word",height=4,state="disabled",font=("Segoe UI",10))
    preview.grid(row=6,columnspan=3,sticky="ew")
    ack=ttk.Button(panel,text="Conferma ricezione")
    ack.grid(row=7,column=2,pady=7,sticky="ew")
    receipts=ttk.Label(panel,text="",justify="left")
    receipts.grid(row=8,columnspan=3,sticky="w")
    pool=ThreadPoolExecutor(max_workers=1)
    pending={}
    def selected():
        return box.get(box.curselection()[0]) if box.curselection() else ""
    def show(*_):
        preview.configure(state="normal")
        preview.delete("1.0","end")
        preview.insert("end",selected())
        preview.configure(state="disabled")
    box.bind("<<ListboxSelect>>",show)
    def run(action=None):
        for b in (send,refresh,ack,entry):
            b.configure(state="disabled")
        status.set("Aggiornamento…")
        future=pool.submit(request,profile,([action] if action else [])+[("inbox",),("receipts",)])
        def finish():
            if not future.done():
                root.after(60,finish)
                return
            try:
                *result,mail,sent=future.result()
                box.delete(0,"end")
                if mail!="EMPTY":
                    for row in mail.splitlines():
                        box.insert("end",row)
                show()
                receipts.configure(text="Ultimi invii\n"+("Nessun invio" if sent=="EMPTY" else
                    "\n".join(sent.replace("QUEUED","In coda").replace("ACK","Ricevuto").splitlines()[:3])))
                if action and action[0]!="ack":
                    draft.set("")
                    pending.clear()
                status.set("Connesso   ·   "+str(box.size())+" messaggi mostrati   ·   "+("VPN / SSH" if profile.get("ssh") else "Locale"))
            except ValueError as exc:
                status.set(str(exc)[:80])
            except Exception:
                status.set("Connessione non riuscita. Controlla la rete e aggiorna le ricevute prima di riprovare.")
            finally:
                for b in (send,refresh,ack,entry):
                    b.configure(state="normal")
        finish()
    def submit():
        body=draft.get().strip()
        if not 1<=len(body)<=240:
            status.set("Scrivi da 1 a 240 caratteri.")
            return
        key=("wake" if wake.get() else "tell","desk",dest.get(),body)
        run((*key[:3],pending.setdefault(key,uuid4().hex),body))
    send.configure(command=submit)
    refresh.configure(command=run)
    ack.configure(command=lambda:run(("ack",selected().split()[0])) if selected() else status.set("Seleziona un messaggio."))
    run()
    root.mainloop()

if __name__=="__main__":
    main()
