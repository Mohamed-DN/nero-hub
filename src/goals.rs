//! A goal follows a specific wake receipt. Only the sender signs off.
use super::*;

pub fn dispatch(db: &Db, a: &str, cmd: &str, args: &[&str], now: i64) -> Result<String> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS work_goals(
        receipt INTEGER PRIMARY KEY, objective TEXT NOT NULL, outcome TEXT, evidence TEXT);",
    )?;
    let n = match (cmd, args) {
        ("goals", []) => None,
        ("goals", [n]) => Some(n.parse::<i64>()?),
        ("goal" | "verify-goal" | "cancel-goal", [s, text]) => {
            let n = s.parse::<i64>()?;
            let text = memo(text)?;
            let t: String = db.query_row(
                "SELECT ticket FROM events JOIN mail USING(id)
                WHERE id=? AND actor=? AND kind='wake' AND recipient<>actor",
                params![n, a],
                |r| r.get(0),
            )?;
            if cmd == "goal" {
                db.execute(
                    "INSERT INTO work_goals(receipt,objective) VALUES(?,?)",
                    params![n, text],
                )?;
            } else {
                let outcome = if cmd == "verify-goal" {
                    check(db.query_row("SELECT seen=1 AND EXISTS(
                        SELECT 1 FROM events c JOIN events r ON r.ticket=c.ticket AND r.actor=c.actor
                        WHERE c.kind='claim' AND c.ticket=?1 AND c.actor=m.recipient AND c.id>?2
                        AND r.kind='release' AND r.id>c.id)
                        AND NOT EXISTS(SELECT 1 FROM events WHERE ticket=?1 AND kind='wake' AND id>?2)
                        AND NOT EXISTS(SELECT 1 FROM locks WHERE ticket=?1)
                        FROM mail m WHERE m.id=?2",params![t,n],|r|r.get::<_,bool>(0))?,
                        "Need acknowledgement, claim and release before verification")?;
                    "verified"
                } else {
                    "cancelled"
                };
                check(db.execute("UPDATE work_goals SET outcome=?,evidence=? WHERE receipt=? AND outcome IS NULL",
                    params![outcome,text,n])?==1,"No open goal")?;
            }
            event(db, a, cmd, &t, &format!("#{n}"), None)?;
            Some(n)
        }
        _ => return Err("goals ACTOR [ID] or goal|verify-goal|cancel-goal ACTOR ID TEXT".into()),
    };
    let mut q = db.prepare(
        "SELECT e.id,e.ticket,e.actor,m.recipient,
        CASE WHEN g.outcome IS NOT NULL THEN g.outcome
        WHEN EXISTS(SELECT 1 FROM events w WHERE w.ticket=e.ticket AND w.kind='wake' AND w.id>e.id)
            THEN 'superseded'
        WHEN l.actor IS NOT NULL AND (l.actor<>m.recipient OR l.expiry<=?3) THEN 'check-owner'
        WHEN l.actor IS NOT NULL AND EXISTS(SELECT 1 FROM events c WHERE c.ticket=e.ticket
            AND c.actor=m.recipient AND c.kind='claim' AND c.id>e.id) THEN 'claimed'
        WHEN l.actor IS NOT NULL THEN 'check-owner'
        WHEN EXISTS(SELECT 1 FROM events c JOIN events r ON r.actor=c.actor AND r.ticket=c.ticket
            WHERE c.ticket=e.ticket AND c.actor=m.recipient AND c.kind='claim' AND c.id>e.id
            AND r.kind='release' AND r.id>c.id) THEN 'review'
        WHEN m.seen=1 THEN 'acked' ELSE 'pending' END,g.objective,coalesce(g.evidence,'')
        FROM work_goals g JOIN events e ON e.id=g.receipt JOIN mail m ON m.id=e.id
        LEFT JOIN locks l ON l.ticket=e.ticket
        WHERE (e.actor=?1 OR m.recipient=?1) AND (?2 IS NULL OR e.id=?2)
        ORDER BY g.outcome IS NOT NULL,e.id DESC LIMIT 10",
    )?;
    let rows = q
        .query_map(params![a, n, now], |r| {
            let mut line = format!("#{}", r.get::<_, i64>(0)?);
            for i in 1..=6 {
                let value = r.get::<_, String>(i)?;
                if !value.is_empty() {
                    line.push(' ');
                    line.push_str(&value);
                }
            }
            Ok(line)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(if rows.is_empty() {
        "EMPTY".into()
    } else {
        rows.join("\n")
    })
}
