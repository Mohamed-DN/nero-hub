"""On-demand invitation panel for one trusted local hub. Python 3 + Tk."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import time
import tkinter as tk
from tkinter import ttk


class Panel:
    def __init__(self, root, binary, database, actor, adapter=None):
        self.binary = str(binary)
        self.database = str(database)
        self.actor = actor
        self.adapter = adapter
        self.root = root
        self.deadline = 0
        self.timer = None
        self.room = ""
        self.link = ""
        self.payload = ""
        root.title("Nero Hub  /  Inviti")
        root.minsize(580, 420)
        root.configure(bg="#112332")
        style = ttk.Style(root)
        style.theme_use("clam")
        style.configure("TButton", font=("TkDefaultFont", 10), padding=9)
        style.configure("Go.TButton", background="#72e1c0", foreground="#112332")
        panel = tk.Frame(root, bg="#112332", padx=24, pady=20)
        panel.pack(fill="both", expand=True)
        def label(text, size=11, color="#e8f1f5"):
            item = tk.Label(panel, text=text, font=("TkDefaultFont",size), bg="#112332",
                            fg=color, justify="left", anchor="w", wraplength=560)
            item.pack(fill="x", pady=4)
            return item
        label("NERO HUB     /     " + actor, 10, "#72e1c0")
        label("Collega una chat", 21)
        label("Nome del progetto di origine")
        self.project = ttk.Entry(panel, width=42)
        self.project.insert(0,"collab")
        self.project.pack(anchor="w", pady=4)
        label("Un invito per progetto, valido 15 minuti. Crearne un altro per lo stesso "
              "progetto sostituisce quello precedente.", 10, "#bccbd5")
        bar = tk.Frame(panel, bg="#112332")
        bar.pack(fill="x", pady=8)
        self.make = ttk.Button(bar, text="Crea invito", style="Go.TButton",command=self.generate)
        self.copy = ttk.Button(bar, text="Copia per la chat",command=self.copy_text,state="disabled")
        self.cancel = ttk.Button(bar, text="Revoca",command=self.revoke,state="disabled")
        for button in (self.make,self.copy,self.cancel):
            button.pack(side="left", padx=(0,8))
        self.info = label("Condividi l'invito solo con una chat fidata sullo stesso Hub.", 10, "#72e1c0")
        ttk.Button(panel,text="Aggiorna collegamenti",command=self.refresh).pack(anchor="w",pady=6)
        self.listing = tk.Listbox(panel, height=5, width=65, bg="#192f40", fg="white",
                                  relief="flat", font=("TkDefaultFont",10))
        self.listing.pack(fill="both",expand=True)
        self.refresh()

    def call(self, cmd, *args):
        try:
            return subprocess.check_output(
                [self.binary,cmd,self.actor,*args], text=True, encoding="utf-8",
                stderr=subprocess.PIPE,timeout=8,env=dict(os.environ,NERO_HUB_DB=self.database),
                creationflags=getattr(subprocess,"CREATE_NO_WINDOW",0)
            ).strip()
        except (OSError,subprocess.SubprocessError,UnicodeError):
            self.info.config(text="Operazione non confermata. Verifica Hub e nome agente.")
            return None

    def clear(self):
        if self.timer:
            self.root.after_cancel(self.timer)
            self.timer = None
        self.payload = ""
        self.link = ""
        self.copy.configure(state="disabled")
        self.cancel.configure(state="disabled")

    def generate(self):
        project = self.project.get().strip()
        if not re.fullmatch(r"[a-zA-Z0-9_-]{1,60}",project):
            self.info.config(text="Usa solo lettere inglesi, numeri, trattini o underscore.")
            return
        link = self.call("invite-link",project)
        if not link:
            return
        self.clear()
        if not re.fullmatch(r"nerohub://join/v1/[0-9a-f]{32}",link):
            self.info.config(text="Aggiorna il programma Nero Hub.")
            return
        self.room = project
        self.link = link
        self.deadline = time.monotonic()+900
        cmd = "nero-hub"
        if self.adapter:
            cmd = "& '" + str(self.adapter).replace("'","''") + "'"
        self.payload = (
            "Collega questa chat a Nero Hub. Sullo stesso Hub esegui una sola volta "
            "il comando seguente, sostituendo PROVIDER e PROGETTO con alias brevi. "
            "Conserva actor, peer e handle restituiti. Condividi solo note tecniche "
            "verificate, massimo 240 caratteri, senza segreti o cronologia.\n"
            f"{cmd} connect PROVIDER PROGETTO '{link}'\n"
            f'Per inviare una nota sostituisci i segnaposto in {cmd} share ACTOR PEER TEMA "TESTO".'
        )
        self.copy.configure(state="normal")
        self.cancel.configure(state="normal")
        self.timer = self.root.after(900000,self.expire)
        self.info.config(text="Invito pronto. Copia il testo e incollalo nella chat scelta.")

    def copy_text(self):
        if not self.payload or time.monotonic() >= self.deadline:
            self.expire()
            return
        self.root.clipboard_clear()
        self.root.clipboard_append(self.payload)
        self.info.config(text="Copiato. Incollalo nella chat, poi aggiorna i collegamenti.")

    def expire(self):
        self.clear()
        self.info.config(text="Invito scaduto. I collegamenti già attivi rimangono validi.")

    def revoke(self):
        if self.call("revoke-invite",self.room,self.link) == "REVOKED":
            self.clear()
            self.info.config(text="Invito annullato. I collegamenti già attivi rimangono validi.")

    def refresh(self):
        result = self.call("links")
        if result is None:
            return
        self.listing.delete(0,tk.END)
        if result == "EMPTY":
            self.listing.insert(tk.END,"Nessun collegamento attivo")
        else:
            for line in result.splitlines():
                parts = line.split()
                if len(parts) == 7:
                    self.listing.insert(tk.END, f"{parts[2]}    {parts[4]}    {parts[6]}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--actor",required=True)
    parser.add_argument("--binary",default="nero-hub")
    parser.add_argument("--database",default=os.getenv("NERO_HUB_DB",str(Path.home()/".nero-hub/hub.db")))
    parser.add_argument("--adapter",type=Path)
    args = parser.parse_args()
    window = tk.Tk()
    Panel(window,args.binary,args.database,args.actor,args.adapter)
    window.mainloop()
