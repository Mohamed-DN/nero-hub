//! Single-host coordination for cooperating, trusted processes.
use rusqlite::{params, Connection as Db, OptionalExtension, TransactionBehavior};
use std::{
    env, fs,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
mod goals;
mod links;
mod protocol;
mod sessions;
mod tasks;

fn check(ok: bool, reason: &str) -> Result<()> {
    if !ok {
        return Err(reason.to_owned().into());
    }
    Ok(())
}
fn id(s: &str) -> Result<String> {
    check(
        !s.is_empty()
            && s.len() <= 60
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)),
        "Invalid ID",
    )?;
    Ok(s.to_ascii_lowercase())
}
fn memo(s: &str) -> Result<&str> {
    check(
        !s.trim().is_empty() && s.chars().count() <= 240 && !s.chars().any(char::is_control),
        "Use 1-240 printable characters",
    )?;
    Ok(s)
}
fn resolve(db: &Db, user: &str) -> Result<String> {
    let name = id(user.trim_start_matches('@'))?;
    Ok(db.query_row("SELECT actor FROM aliases WHERE alias=?1 UNION SELECT actor FROM roster WHERE actor=?1",[name],|r|r.get(0)).optional()?.ok_or("Unknown recipient. Register with join first")?)
}
fn event(
    db: &Db,
    actor: &str,
    kind: &str,
    ticket: &str,
    text: &str,
    to: Option<&str>,
) -> Result<i64> {
    db.execute("INSERT INTO events(ts,actor,kind,ticket,note) VALUES(strftime('%Y-%m-%dT%H:%M:%SZ','now'),?,?,?,?)",params![actor,kind,ticket,text])?;
    let n = db.last_insert_rowid();
    if let Some(dest) = to {
        links::check_delivery(db, actor, dest)?;
        db.execute(
            "INSERT INTO mail(id,recipient) VALUES(?,?)",
            params![n, dest],
        )?;
    }
    Ok(n)
}
fn quota(db: &Db, actor: &str, now: i64) -> Result<String> {
    Ok(db.query_row("SELECT CASE WHEN m.sampled+900<=?2 OR m.reset<=?2 OR (m.failed AND m.level NOT IN ('limited','exhausted')) THEN 'unknown' ELSE coalesce(m.level,'unknown') END FROM roster r LEFT JOIN meters m ON m.bucket=r.bucket WHERE r.actor=?1",params![actor,now],|r|r.get(0))?)
}
fn ready(db: &Db, a: &str, now: i64) -> Result<bool> {
    let available:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM availability v JOIN roster r USING(actor) WHERE v.actor=? AND v.state='ready' AND v.until_ts>? AND r.last_seen>?)",params![a,now,now-300],|r|r.get(0))?;
    Ok(available && matches!(quota(db, a, now)?.as_str(), "ready" | "unknown"))
}
fn elect(db: &Db, now: i64) -> Result<(String, i64)> {
    let (old, mut term, end, pref): (String, i64, i64, Option<String>) = db.query_row(
        "SELECT coalesce(owner,''),term,until_ts,preferred FROM council WHERE id=1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    if end > now && !old.is_empty() && ready(db, &old, now)? {
        return Ok((old, term));
    }
    let mut next = String::new();
    let mut st =
        db.prepare("SELECT actor FROM roster ORDER BY (actor=?1) DESC,last_seen DESC,actor")?;
    for a in st.query_map([pref], |r| r.get::<_, String>(0))? {
        let a = a?;
        if ready(db, &a, now)? {
            next = a;
            break;
        }
    }
    if !next.is_empty() || !old.is_empty() {
        term += 1;
        db.execute(
            "UPDATE council SET owner=?,term=?,until_ts=? WHERE id=1",
            params![next, term, now + 120],
        )?;
    }
    Ok((next, term))
}
fn inbox(db: &Db, actor: &str) -> Result<String> {
    let mut stmt=db.prepare("SELECT e.id,e.actor,e.kind,e.ticket,substr(e.note,1,240) FROM mail m JOIN events e ON e.id=m.id WHERE recipient=? AND seen=0 ORDER BY CASE kind WHEN 'pause' THEN 0 WHEN 'wake' THEN 1 ELSE 2 END,e.id LIMIT 5")?;
    let messages = stmt
        .query_map([actor], |r| {
            Ok(format!(
                "{} {} {} {} {}",
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(if messages.is_empty() {
        "EMPTY".into()
    } else {
        messages.join("\n")
    })
}
fn run(db: &Db, args: &[String], now: i64) -> Result<String> {
    let v = args.iter().map(String::as_str).collect::<Vec<_>>();
    let [cmd, user, rest @ ..] = v.as_slice() else {
        return Err("Usage: nero-hub COMMAND ACTOR [args]. See README.md".into());
    };
    let cmd = *cmd;
    let a = id(user)?;
    if cmd == "connect" {
        return links::connect(db, &a, rest, now);
    }
    if cmd == "join" {
        check(rest.len() <= 2 && a != "all", "join ACTOR [BUCKET [ALIAS]]")?;
        let bucket = id(rest.first().unwrap_or(&a.as_str()))?;
        let alias = id(rest.get(1).unwrap_or(&a.as_str()))?;
        for key in [&a, &alias] {
            check(key!="all" && !db.query_row("SELECT EXISTS(SELECT 1 FROM aliases WHERE alias=?1 AND actor<>?2 UNION SELECT 1 FROM roster WHERE actor=?1 AND actor<>?2)",params![key,a],|r|r.get::<_,bool>(0))?,"Name already in use")?;
        }
        db.execute("INSERT INTO roster VALUES(?,?,?) ON CONFLICT(actor) DO UPDATE SET last_seen=excluded.last_seen",params![a,bucket,now])?;
        db.execute(
            "INSERT OR IGNORE INTO aliases VALUES(?,?)",
            params![alias, a],
        )?;
        db.execute(
            "INSERT OR IGNORE INTO availability VALUES(?,'unknown',0)",
            [&a],
        )?;
        return Ok(format!("joined {a}"));
    }
    if cmd == "prefer" {
        let pref = if a == "auto" {
            None
        } else {
            Some(resolve(db, &a)?)
        };
        db.execute("UPDATE council SET preferred=?,until_ts=0", [pref])?;
        event(db, "operator", "prefer", "HUB", &a, None)?;
        return Ok(format!("preferred={a}"));
    }
    let actor = resolve(db, &a)?;
    let a = actor.as_str();
    links::check_command(db, a, cmd)?;
    if matches!(
        cmd,
        "invite" | "invite-link" | "links" | "unlink" | "share" | "notes" | "revoke-invite"
    ) {
        return links::dispatch(db, a, cmd, rest, now);
    }
    if matches!(cmd, "goal" | "goals" | "verify-goal" | "cancel-goal") {
        return goals::dispatch(db, a, cmd, rest, now);
    }
    if matches!(
        cmd,
        "session" | "sessions" | "knock" | "target" | "park" | "restart" | "unpark"
    ) {
        return sessions::dispatch(db, a, cmd, rest, now);
    }
    if cmd == "receipts" {
        let mut stmt=db.prepare("SELECT id,recipient,kind,ticket,seen FROM events JOIN mail USING(id) WHERE actor=? ORDER BY id DESC LIMIT 10")?;
        let rows = stmt
            .query_map([a], |r| {
                Ok(format!(
                    "#{} {} {} {} {}",
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    if r.get::<_, bool>(4)? {
                        "ACK"
                    } else {
                        "QUEUED"
                    }
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        return Ok(if rows.is_empty() {
            "EMPTY".into()
        } else {
            rows.join("\n")
        });
    }
    if cmd == "inbox" {
        return inbox(db, a);
    }
    if cmd == "ack" {
        let [n] = rest else {
            return Err("ack ACTOR ID".into());
        };
        check(
            db.execute(
                "UPDATE mail SET seen=1 WHERE id=? AND recipient=?",
                params![n.parse::<i64>()?, a],
            )? == 1,
            "Unknown delivery",
        )?;
        return Ok("ACK".into());
    }
    if cmd == "quota" {
        let [level, duration] = rest else {
            return Err("quota ACTOR STATE MINUTES".into());
        };
        let minutes = duration.parse::<i64>()?;
        check(
            matches!(*level, "ready" | "unknown" | "low" | "exhausted")
                && (1..=120).contains(&minutes),
            "Invalid availability",
        )?;
        db.execute(
            "INSERT OR REPLACE INTO availability VALUES(?,?,?)",
            params![a, level, now + minutes * 60],
        )?;
        event(db, a, "quota", level, duration, None)?;
    }
    if matches!(cmd, "brief" | "quota" | "leader") {
        db.execute(
            "UPDATE roster SET last_seen=? WHERE actor=?",
            params![now, a],
        )?;
        let (owner, term) = elect(db, now)?;
        if owner == a {
            db.execute("UPDATE council SET until_ts=?", [now + 120])?;
        }
        let unread: i64 = db.query_row(
            "SELECT count(*) FROM mail WHERE recipient=? AND seen=0",
            [a],
            |r| r.get(0),
        )?;
        let mut stmt=db.prepare("SELECT ticket,epoch FROM locks JOIN epochs USING(ticket) WHERE actor=? ORDER BY ticket")?;
        let jobs = stmt
            .query_map([a], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut s = format!(
            "leader={owner}@{term} meter={} inbox={unread}",
            quota(db, a, now)?
        );
        for (t, e) in jobs {
            s.push_str(&format!(" {t}@{e}:{}", tasks::flag(db, a, &t, e, now)?));
        }
        return Ok(s);
    }
    let [ticket, tail @ ..] = rest else {
        return Err("Missing ticket".into());
    };
    let t = id(ticket)?.to_ascii_uppercase();
    if matches!(cmd, "route" | "tell" | "wake" | "assign") {
        let (tail, term) = if cmd == "assign" {
            let [term, remaining @ ..] = tail else {
                return Err("Missing leader term".into());
            };
            (remaining, Some(term.parse::<i64>()?))
        } else {
            (tail, None)
        };
        let [who, request_id, body] = tail else {
            return Err("Expected @recipient request-id message".into());
        };
        let token = id(request_id)?;
        memo(body)?;
        let signature = serde_json::to_string(&(cmd, who, body, term))?;
        if let Some((prior, result)) = db
            .query_row(
                "SELECT request,result FROM routed WHERE sender=? AND ticket=? AND key=?",
                params![a, t, token],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
        {
            check(
                prior == signature,
                "Request ID already used with different content",
            )?;
            return Ok(result);
        }
        if let Some(term) = term {
            check(elect(db, now)? == (a.to_string(), term), "Stale leader")?;
        }
        let targets = if *who == "@all" && cmd == "route" {
            links::init(db)?;
            db.prepare("SELECT actor FROM roster WHERE actor<>? AND actor NOT IN (SELECT guest FROM session_links) ORDER BY actor")?
                .query_map([a], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            vec![resolve(db, who)?]
        };
        check(!targets.is_empty(), "No recipients")?;
        let mut receipts = vec![];
        for dest in targets {
            check(dest != a, "Self delivery refused")?;
            if cmd == "wake" {
                check(!db.query_row("SELECT EXISTS(SELECT 1 FROM events JOIN mail USING(id) WHERE recipient=? AND ticket=? AND kind='wake' AND seen=0)",params![dest,t],|r|r.get::<_,bool>(0))?,"Wake pending")?;
            }
            let n = event(db, a, cmd, &t, body, Some(&dest))?;
            receipts.push(format!("{dest}#{n}"));
        }
        let result = receipts.join(" ");
        db.execute(
            "INSERT INTO routed VALUES(?,?,?,?,?)",
            params![a, t, token, signature, result],
        )?;
        return Ok(result);
    }
    tasks::change(db, a, cmd, &t, tail, now)
}
fn clock() -> Result<i64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64)
}
fn execute(db: &mut Db, args: &[String]) -> Result<String> {
    if matches!(args.first().map(String::as_str), Some("inbox" | "receipts")) {
        return run(db, args, clock()?);
    }
    if args.first().map(String::as_str) == Some("wait-ack") {
        check(args.len() == 4, "wait-ack ACTOR ID SECONDS")?;
        let stop = Instant::now() + Duration::from_secs(args[3].parse::<u64>()?.min(300));
        let a = resolve(db, &args[1])?;
        links::check_command(db, &a, "wait-ack")?;
        loop {
            let seen: bool = db.query_row(
                "SELECT seen FROM mail JOIN events USING(id) WHERE actor=? AND id=?",
                params![a, args[2].parse::<i64>()?],
                |r| r.get(0),
            )?;
            if seen {
                return Ok("ACK".into());
            }
            if Instant::now() >= stop {
                return Ok("QUEUED".into());
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    if args.first().map(String::as_str) == Some("wait") {
        check(args.len() == 3, "wait ACTOR SECONDS")?;
        let stop = Instant::now() + Duration::from_secs(args[2].parse::<u64>()?.min(300));
        let a = resolve(db, &args[1])?;
        loop {
            links::check_command(db, &a, "wait")?;
            let s = inbox(db, &a)?;
            if s != "EMPTY" || Instant::now() >= stop {
                return Ok(s);
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let output = run(&tx, args, clock()?)?;
    tx.commit()?;
    Ok(output)
}
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" {
        println!("Nero Hub {} | invite invite-link connect links share notes unlink revoke-invite join quota brief inbox wait ack receipts wait-ack route tell wake leader prefer assign claim gate pause paused resume checkpoint renew offer accept release cancel session sessions knock target mcp peer",env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let file = if let Some(path) = env::var_os("NERO_HUB_DB") {
        PathBuf::from(path)
    } else {
        let home = env::var_os("USERPROFILE")
            .or_else(|| env::var_os("HOME"))
            .ok_or("Missing home directory")?;
        PathBuf::from(home).join(".nero-hub/hub.db")
    };
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut db = Db::open(file)?;
    db.busy_timeout(Duration::from_secs(5))?;
    match db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? {
        0 => db.execute_batch(include_str!("schema.sql"))?,
        1 => (),
        _ => return Err("Unsupported schema version".into()),
    }
    if matches!(args[0].as_str(), "mcp" | "peer") {
        return protocol::serve(
            &mut db,
            args.get(1).ok_or("mcp|peer ACTOR")?,
            args[0] == "peer",
        );
    }
    println!("{}", execute(&mut db, &args)?);
    Ok(())
}
#[cfg(test)]
mod tests;
