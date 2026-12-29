//! Explicit cross-project exchange for trusted local sessions.
use super::*;

pub fn init(db: &Db) -> Result<()> {
    db.execute_batch("
    CREATE TABLE IF NOT EXISTS link_invites(code TEXT PRIMARY KEY, host TEXT, project TEXT, expires INTEGER, UNIQUE(host,project));
    CREATE TABLE IF NOT EXISTS session_links(guest TEXT PRIMARY KEY, host TEXT, origin TEXT, project TEXT, active INTEGER);
    CREATE INDEX IF NOT EXISTS by_host ON session_links(host,active);
    CREATE TABLE IF NOT EXISTS shared_notes(id INTEGER PRIMARY KEY, guest TEXT, author TEXT, topic TEXT, body TEXT, created INTEGER, UNIQUE(guest,author,topic,body));
    ")?;
    Ok(())
}

pub fn connect(db: &Db, provider: &str, args: &[&str], now: i64) -> Result<String> {
    let [project, code] = args else {
        return Err("connect PROVIDER PROJECT CODE".into());
    };
    let project = id(project)?;
    let code = code.strip_prefix("nerohub://join/v1/").unwrap_or(code);
    check(
        code.len() == 32 && code.bytes().all(|c| c.is_ascii_hexdigit()),
        "Invalid invite link",
    )?;
    check(provider.len() <= 24, "Short provider ID required")?;
    init(db)?;
    let (host, origin): (String, String) = db
        .query_row(
            "DELETE FROM link_invites WHERE code=? AND expires>? RETURNING host,project",
            params![code, now],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or("Unknown, expired or used invite")?;
    let suffix: String = db.query_row("SELECT lower(hex(randomblob(6)))", [], |r| r.get(0))?;
    let guest = format!("linked-{provider}-{suffix}");
    let bucket:String=db.query_row("SELECT bucket FROM roster WHERE actor=?1 OR actor=(SELECT actor FROM aliases WHERE alias=?1)",[provider],|r|r.get(0)).optional()?.unwrap_or_else(||provider.to_string());
    run(db, &["join".into(), guest.clone(), bucket], now)?;
    let handle = sessions::dispatch(
        db,
        &guest,
        "session",
        &[&project, "new", "busy", "unknown"],
        now,
    )?;
    db.execute(
        "INSERT INTO session_links VALUES(?,?,?,?,1)",
        params![guest, host, origin, project],
    )?;
    event(
        db,
        &guest,
        "connected",
        "LINK",
        &format!("{project} -> {origin}"),
        Some(&host),
    )?;
    Ok(format!(
        "actor={guest} project={project} handle={handle} peer={host} origin={origin}"
    ))
}

pub fn guest_host(db: &Db, a: &str) -> Result<Option<(String, bool)>> {
    if !a.starts_with("linked-") {
        return Ok(None);
    }
    init(db)?;
    Ok(db
        .query_row(
            "SELECT host,active FROM session_links WHERE guest=?",
            [a],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

pub fn check_delivery(db: &Db, actor: &str, dest: &str) -> Result<()> {
    for (a, b) in [(actor, dest), (dest, actor)] {
        if let Some((host, active)) = guest_host(db, a)? {
            check(active && host == b, "Outside linked session")?;
        }
    }
    Ok(())
}

pub fn check_command(db: &Db, a: &str, cmd: &str) -> Result<()> {
    if let Some((_, active)) = guest_host(db, a)? {
        check(
            active
                && matches!(
                    cmd,
                    "links"
                        | "notes"
                        | "share"
                        | "unlink"
                        | "session"
                        | "inbox"
                        | "ack"
                        | "receipts"
                        | "tell"
                        | "wake"
                        | "target"
                        | "wait"
                        | "wait-ack"
                ),
            "Outside linked session",
        )?;
    }
    Ok(())
}

fn pair(db: &Db, a: &str, b: &str) -> Result<String> {
    Ok(db.query_row("SELECT guest FROM session_links WHERE active=1 AND ((host=?1 AND guest=?2) OR (host=?2 AND guest=?1))",params![a,b],|r|r.get(0)).optional()?.ok_or("No active link")?)
}

fn lines(rows: Vec<String>) -> String {
    if rows.is_empty() {
        "EMPTY".into()
    } else {
        rows.join("\n")
    }
}

pub fn dispatch(db: &Db, a: &str, cmd: &str, args: &[&str], now: i64) -> Result<String> {
    init(db)?;
    match (cmd,args) {
        ("invite"|"invite-link",[project])=>{
            let p=id(project)?;
            db.execute("DELETE FROM link_invites WHERE expires<=? OR (host=? AND project=?)",params![now,a,p])?;
            let code:String=db.query_row("INSERT INTO link_invites VALUES(lower(hex(randomblob(16))),?,?,?) RETURNING code",params![a,p,now+900],|r|r.get(0))?;
            Ok(if cmd=="invite-link"{format!("nerohub://join/v1/{code}")}else{code})
        }
        ("revoke-invite",[project])=>{
            db.execute("DELETE FROM link_invites WHERE host=? AND project=?",params![a,id(project)?])?;
            Ok("REVOKED".into())
        }
        ("revoke-invite",[project,link])=>{
            let code=link.strip_prefix("nerohub://join/v1/").ok_or("Invalid link")?;
            db.execute("DELETE FROM link_invites WHERE host=? AND project=? AND code=?",params![a,id(project)?,code])?;
            Ok("REVOKED".into())
        }
        ("links",[])=>{
            if !db.query_row("SELECT EXISTS(SELECT 1 FROM session_links WHERE active=1 AND (host=?1 OR guest=?1))",[a],|r|r.get::<_,bool>(0))? {return Ok("EMPTY".into());}
            let mut s=db.prepare("SELECT host,origin,guest,l.project,p.handle,p.state,p.load,p.updated FROM session_links l JOIN presence p ON p.actor=l.guest AND p.project=l.project WHERE active=1 AND (host=?1 OR guest=?1) ORDER BY l.rowid DESC")?;
            let rows=s.query_map([a],|r|{
                let age=now-r.get::<_,i64>(7)?;
                let state=if (0..1800).contains(&age){r.get::<_,String>(5)?}else{"stale".into()};
                Ok(format!("{}@{} <-> {}@{} {} {state} {} {age}s",r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(6)?))
            })?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(lines(rows))
        }
        ("share",[to,topic,body])=>{
            let peer=resolve(db,to)?;
            let guest=pair(db,a,&peer)?;
            let topic=id(topic)?;
            memo(body)?;
            let lower=body.to_ascii_lowercase();
            check(!["-----begin","password=","bearer ","github_pat_","ghp_","sk-","api_key=","token=","://"].iter().any(|v|lower.contains(v)),"Remove credentials and URLs before sharing")?;
            if let Some(n)=db.query_row("SELECT id FROM shared_notes WHERE guest=? AND author=? AND topic=? AND body=?",params![guest,a,topic,body],|r|r.get::<_,i64>(0)).optional()?{
                return Ok(format!("{peer}#{n}"));
            }
            let n=event(db,a,"note","LINK",&format!("notes {topic}"),Some(&peer))?;
            db.execute("UPDATE events SET note=? WHERE id=?",params![format!("{topic} | notes #{n}"),n])?;
            db.execute("INSERT INTO shared_notes VALUES(?,?,?,?,?,?)",params![n,guest,a,topic,body,now])?;
            Ok(format!("{peer}#{n}"))
        }
        ("notes",[]|[_])=>{
            let query=args.first().copied().unwrap_or("");
            if !query.is_empty(){memo(query)?;}
            let mut s=db.prepare("SELECT n.id,n.author,CASE WHEN n.author=l.host THEN l.origin ELSE l.project END,n.topic,n.body,n.created FROM shared_notes n JOIN session_links l USING(guest) WHERE l.active=1 AND (l.guest=?1 OR l.host=?1) AND (instr(lower(n.topic),lower(?2)) OR instr(lower(n.body),lower(?2)) OR CAST(n.id AS TEXT)=?2) ORDER BY n.id DESC LIMIT 5")?;
            let mut exact;
            let rows=if let Some(n)=query.strip_prefix('#'){
                exact=db.prepare("SELECT n.id,n.author,CASE WHEN n.author=l.host THEN l.origin ELSE l.project END,n.topic,n.body,n.created FROM shared_notes n JOIN session_links l USING(guest) WHERE l.active=1 AND (l.guest=?1 OR l.host=?1) AND n.id=?2")?;
                exact.query(params![a,n.parse::<i64>()?])?
            }else{s.query(params![a,query])?};
            let rows=rows.mapped(|r|Ok(format!("#{} {}@{} [{}] {} ({}s)",r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,String>(4)?,now-r.get::<_,i64>(5)?))).collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(lines(rows))
        }
        ("unlink",[to])=>{
            let guest=pair(db,a,&resolve(db,to)?)?;
            db.execute("UPDATE session_links SET active=0 WHERE guest=?",[&guest])?;
            db.execute("DELETE FROM shared_notes WHERE guest=?",[&guest])?;
            db.execute("UPDATE presence SET state='off',updated=? WHERE actor=?",params![now,guest])?;
            Ok("UNLINKED".into())
        }
        _=>Err("invite ACTOR PROJECT | revoke-invite ACTOR PROJECT | links ACTOR | share ACTOR PEER TOPIC TEXT | notes ACTOR [QUERY] | unlink ACTOR PEER".into())
    }
}
