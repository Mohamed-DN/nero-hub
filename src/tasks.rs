use super::*;

pub fn flag(db: &Db, a: &str, t: &str, e: i64, now: i64) -> Result<String> {
    let s:Option<String>=db.query_row("SELECT CASE WHEN actor<>?1 OR epoch<>?2 THEN 'STALE'
        WHEN expiry<=?3 THEN 'EXPIRED' WHEN recipient IS NOT NULL THEN 'OFFER'
        WHEN confirmed=1 THEN 'PAUSED' WHEN confirmed=0 THEN 'PAUSE'
        WHEN EXISTS(SELECT 1 FROM availability WHERE actor=?1 AND state='exhausted' AND until_ts>?3) THEN 'LIMIT'
        ELSE 'RUN' END FROM locks JOIN epochs USING(ticket) LEFT JOIN holds USING(ticket)
        LEFT JOIN checkpoints USING(ticket) WHERE ticket=?4",params![a,e,now,t],|r|r.get(0)).optional()?;
    let status = s.unwrap_or_else(|| "STALE".into());
    if status == "RUN" && matches!(quota(db, a, now)?.as_str(), "exhausted" | "limited") {
        return Ok("LIMIT".into());
    }
    Ok(status)
}

fn bump(db: &Db, t: &str) -> Result<i64> {
    Ok(db.query_row("INSERT INTO epochs VALUES(?,1) ON CONFLICT(ticket) DO UPDATE SET epoch=epoch+1 RETURNING epoch",[t],|r|r.get(0))?)
}
fn path(s: &str) -> Result<String> {
    let p = s.to_ascii_lowercase().replace('\\', "/");
    check(
        p.contains('/')
            && p.is_ascii()
            && p.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-/".contains(&c))
            && p.split('/').all(|c| !c.is_empty() && !c.ends_with('.')),
        "Use project/path",
    )?;
    Ok(p)
}
pub fn change(db: &Db, a: &str, cmd: &str, t: &str, tail: &[&str], now: i64) -> Result<String> {
    if cmd == "claim" {
        check(
            !tail.is_empty() && ready(db, a, now)?,
            "Need ready availability, recent brief and paths",
        )?;
        let paths = tail.iter().map(|p| path(p)).collect::<Result<Vec<_>>>()?;
        let mut stmt = db.prepare("SELECT paths FROM locks")?;
        for entry in stmt.query_map([], |r| r.get::<_, String>(0))? {
            for p in entry?.split_whitespace() {
                check(
                    !paths.iter().any(|q| {
                        q == p || q.starts_with(&format!("{p}/")) || p.starts_with(&format!("{q}/"))
                    }),
                    "Conflict: file or parent reserved",
                )?;
            }
        }
        let joined = paths.join(" ");
        db.execute(
            "INSERT INTO locks VALUES(?,?,?,?)",
            params![t, a, joined, now + 7200],
        )?;
        event(db, a, cmd, t, &joined, None)?;
        return Ok(format!("{t}@{}", bump(db, t)?));
    }
    let (owner, epoch, expires): (String, i64, i64) = db.query_row(
        "SELECT actor,epoch,expiry FROM locks JOIN epochs USING(ticket) WHERE ticket=?",
        [t],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let [token, extra @ ..] = tail else {
        return Err("Expected epoch".into());
    };
    check(epoch == token.parse::<i64>()?, "Stale epoch")?;
    let status = flag(db, &owner, t, epoch, now)?;
    if cmd == "gate" {
        check(owner == a && status == "RUN", &format!("STOP {status}"))?;
        return Ok("RUN".into());
    }
    let note = extra.join(" ");
    memo(&note)?;
    let free = !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM lab WHERE ticket=?)",
        [t],
        |r| r.get::<_, bool>(0),
    )?;
    let mut next = epoch;
    check(
        !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM holds WHERE ticket=? AND requested_by='!session')",
            [t],
            |r| r.get::<_, bool>(0),
        )?,
        "Session handoff pending",
    )?;
    let mut dest = None;
    match cmd {
        "pause" => {
            check(
                status == "RUN" || status == "LIMIT",
                "Cannot pause this state",
            )?;
            db.execute("INSERT INTO holds VALUES(?,?,0)", params![t, a])?;
            dest = Some(owner);
        }
        "paused" => {
            check(a == owner && status == "PAUSE", "No pause request")?;
            db.execute("UPDATE holds SET confirmed=1 WHERE ticket=?", [t])?;
            dest = Some(db.query_row(
                "SELECT requested_by FROM holds WHERE ticket=?",
                [t],
                |r| r.get(0),
            )?);
        }
        "resume" => {
            check(
                status == "PAUSED"
                    && db.execute(
                        "DELETE FROM holds WHERE ticket=? AND requested_by=?",
                        params![t, a],
                    )? == 1,
                "Only requester can resume after confirmation",
            )?;
            dest = Some(owner);
            next = bump(db, t)?;
        }
        "offer" => {
            check(
                owner == a
                    && free
                    && matches!(status.as_str(), "PAUSED" | "RUN" | "LIMIT")
                    && extra.len() >= 2,
                "Need owner, released resources, recipient and checkpoint",
            )?;
            let to = resolve(db, extra[0])?;
            check(to != a, "Self transfer")?;
            db.execute(
                "INSERT OR REPLACE INTO checkpoints VALUES(?,?,?)",
                params![t, extra[1..].join(" "), to],
            )?;
            dest = Some(to);
        }
        "accept" => {
            check(
                free && expires > now
                    && ready(db, a, now)?
                    && status == "OFFER"
                    && db.execute(
                        "DELETE FROM checkpoints WHERE ticket=? AND recipient=?",
                        params![t, a],
                    )? == 1,
                "Offer unavailable",
            )?;
            db.execute(
                "UPDATE locks SET actor=?,expiry=? WHERE ticket=?",
                params![a, now + 7200, t],
            )?;
            db.execute("DELETE FROM holds WHERE ticket=?", [t])?;
            dest = Some(owner);
            next = bump(db, t)?;
        }
        "cancel" => {
            check(owner == a && status == "OFFER", "Cannot cancel")?;
            dest = Some(db.query_row(
                "SELECT recipient FROM checkpoints WHERE ticket=?",
                [t],
                |r| r.get(0),
            )?);
            db.execute("UPDATE checkpoints SET recipient=NULL WHERE ticket=?", [t])?;
            next = bump(db, t)?;
        }
        "checkpoint" | "renew" => {
            check(owner == a && status != "OFFER", "Not current owner")?;
            if cmd == "renew" {
                check(status == "RUN", "Cannot renew inactive work")?;
                db.execute(
                    "UPDATE locks SET expiry=? WHERE ticket=?",
                    params![now + 7200, t],
                )?;
            }
            db.execute(
                "INSERT OR REPLACE INTO checkpoints VALUES(?,?,NULL)",
                params![t, note],
            )?;
        }
        "release" => {
            check(
                owner == a && free && !matches!(status.as_str(), "OFFER" | "PAUSE"),
                "Cannot release",
            )?;
            db.execute("DELETE FROM locks WHERE ticket=?", [t])?;
            db.execute("DELETE FROM holds WHERE ticket=?", [t])?;
            db.execute("DELETE FROM checkpoints WHERE ticket=?", [t])?;
        }
        _ => return Err("Unknown command".into()),
    }
    event(db, a, cmd, t, &note, dest.as_deref())?;
    Ok(format!("OK {t}@{next}"))
}
