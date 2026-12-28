use super::*;
fn setup() -> Db {
    let mut db = Db::open_in_memory().unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    for a in ["alice", "bob", "carol"] {
        invoke(&mut db, &format!("join {a}"), 1).unwrap();
        invoke(&mut db, &format!("quota {a} ready 30"), 1).unwrap();
    }
    db
}
fn invoke(db: &mut Db, line: &str, now: i64) -> Result<String> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = run(
        &tx,
        &line
            .split_whitespace()
            .map(str::to_string)
            .collect::<Vec<_>>(),
        now,
    )?;
    tx.commit()?;
    Ok(result)
}
#[test]
fn route_once() {
    let mut db = setup();
    let req = "route alice fix @bob request1 hello";
    let receipt = invoke(&mut db, req, 2).unwrap();
    assert_eq!(receipt, invoke(&mut db, req, 2).unwrap());
    assert!(invoke(&mut db, "route alice fix bob request1 changed", 2).is_err());
    let key = receipt.split('#').nth(1).unwrap();
    assert!(invoke(&mut db, &format!("ack carol {key}"), 2).is_err());
    assert_eq!(inbox(&db, "carol").unwrap(), "EMPTY");
    invoke(&mut db, &format!("ack bob {key}"), 2).unwrap();
    assert!(invoke(&mut db, "receipts alice", 3)
        .unwrap()
        .ends_with("ACK"));
    assert_eq!(
        invoke(&mut db, "route bob fix @all r2 done", 3)
            .unwrap()
            .split_whitespace()
            .count(),
        2
    );
}
#[test]
fn mutual_wake() {
    let mut db = setup();
    for a in ["alice", "bob", "carol"] {
        for b in ["alice", "bob", "carol"] {
            if a == b {
                continue;
            }
            invoke(&mut db, &format!("wake {a} {a} {b} {b} help"), 2).unwrap();
            assert!(invoke(&mut db, &format!("wake {a} {a} {b} twice help"), 2).is_err());
        }
    }
    assert_eq!(inbox(&db, "bob").unwrap().lines().count(), 2);
}
#[test]
fn leader_term_fences_old_assignment() {
    let mut db = setup();
    assert_eq!(elect(&db, 2).unwrap(), ("alice".into(), 1));
    invoke(&mut db, "prefer bob", 3).unwrap();
    assert!(invoke(&mut db, "assign alice x 1 carol a1 test", 4).is_err());
    invoke(&mut db, "assign bob x 2 carol a2 test", 4).unwrap();
    invoke(&mut db, "quota bob exhausted 30", 5).unwrap();
    assert_ne!(elect(&db, 6).unwrap().0, "bob");
    assert_eq!(elect(&db, 310).unwrap().0, "");
}
#[test]
fn transfer_fences_old_actor() {
    let mut db = setup();
    invoke(&mut db, "claim alice x project/src", 2).unwrap();
    assert!(invoke(&mut db, "claim bob y PROJECT/src/file", 2).is_err());
    invoke(&mut db, "pause bob x 1 check", 3).unwrap();
    assert!(invoke(&mut db, "gate alice x 1", 3).is_err());
    assert!(invoke(&mut db, "resume bob x 1 early", 4).is_err());
    invoke(&mut db, "paused alice x 1 idle", 5).unwrap();
    invoke(&mut db, "offer alice x 1 bob tested", 6).unwrap();
    assert!(invoke(&mut db, "accept carol x 1 checked", 7).is_err());
    invoke(&mut db, "accept bob x 1 checked", 7).unwrap();
    assert!(invoke(&mut db, "gate alice x 1", 8).is_err());
    assert_eq!(invoke(&mut db, "gate bob x 2", 8).unwrap(), "RUN");
}
#[test]
fn explicit_limit_stops_work() {
    let mut db = setup();
    invoke(&mut db, "claim alice x project/src", 2).unwrap();
    db.execute(
        "INSERT INTO meters VALUES('alice','exhausted',0,300,3,'exhausted',0)",
        [],
    )
    .unwrap();
    assert!(invoke(&mut db, "gate alice x 1", 5).is_err());
    assert_ne!(elect(&db, 5).unwrap().0, "alice");
    assert_eq!(quota(&db, "alice", 301).unwrap(), "unknown");
}
