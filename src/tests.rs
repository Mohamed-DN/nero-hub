use super::*;

#[test]
fn links_are_local_single_use_data() {
    let mut db = setup();
    let url = invoke(&mut db, "invite-link alice home", 10).unwrap();
    assert!(url.starts_with("nerohub://join/v1/"));
    let cmd = format!("connect coder lab {url}");
    for bad in [
        cmd.replace("nerohub:", "https:"),
        format!("{cmd}?other"),
        cmd.replace("/v1/", "/v2/"),
    ] {
        assert!(invoke(&mut db, &bad, 11).is_err());
    }
    let guest = invoke(&mut db, &cmd, 12).unwrap();
    assert!(guest.contains("peer=alice"));
    assert!(invoke(&mut db, &cmd, 13).is_err());
}

#[test]
fn invite_rotation_expiry_and_single_use() {
    let mut db = setup();
    let mut go = |cmd: &str, t| invoke(&mut db, cmd, t);
    let old = go("invite alice lab", 1).unwrap();
    let code = go("invite alice lab", 2).unwrap();
    assert!(go(&format!("connect bob other {old}"), 3).is_err());
    assert!(go(&format!("connect bob other {code}"), 902).is_err());
    let code = go("invite alice lab", 903).unwrap();
    go("revoke-invite alice lab", 904).unwrap();
    assert!(go(&format!("connect bob other {code}"), 905).is_err());
    let code = go("invite alice lab", 906).unwrap();
    let cmd = format!("connect bob other {code}");
    go(&cmd, 907).unwrap();
    assert!(go(&cmd, 908).is_err());
    assert_eq!(go("links bob", 909).unwrap(), "EMPTY");
}

#[test]
fn independent_mailboxes_and_pair_only_notes() {
    let mut db = setup();
    let mut go = |cmd: &str| invoke(&mut db, cmd, 10);
    let mut connect = || {
        let code = go("invite alice lab").unwrap();
        let result = go(&format!("connect bob other {code}")).unwrap();
        result.split_whitespace().next().unwrap()[6..].to_string()
    };
    let a = connect();
    let b = connect();
    assert_ne!(a, b);
    assert!(go(&format!("links {a}")).unwrap().contains("alice@lab"));
    assert!(go(&format!("tell {a} x carol q test")).is_err());
    assert!(go(&format!("tell carol x {a} q test")).is_err());
    assert!(go(&format!("share {a} alice db password=example")).is_err());
    assert!(go(&format!("share {a} alice db {}", "a".repeat(241))).is_err());
    let send = format!("share {a} alice sql Backfill");
    let r = go(&send).unwrap();
    let key = r.strip_prefix("alice").unwrap();
    assert!(go(&format!("notes alice {key}"))
        .unwrap()
        .contains("Backfill"));
    assert_eq!(go(&format!("notes {b} {key}")).unwrap(), "EMPTY");
    assert_eq!(go(&send).unwrap(), r);
    assert_eq!(
        go("notes alice SQL").unwrap().matches("Backfill").count(),
        1
    );
    assert!(!go("inbox alice").unwrap().contains("Backfill"));
    assert_eq!(go("notes carol").unwrap(), "EMPTY");
    assert_eq!(go(&format!("notes {b}")).unwrap(), "EMPTY");
    go("route alice x @all broad test").unwrap();
    assert_eq!(go(&format!("inbox {a}")).unwrap(), "EMPTY");
    go(&format!("share alice {a} sql thanks")).unwrap();
    assert!(go(&format!("notes {a} thanks"))
        .unwrap()
        .contains("alice@lab"));
    assert!(go(&format!("unlink carol {a}")).is_err());
    go(&format!("unlink alice {a}")).unwrap();
    assert!(go(&send).is_err());
    assert!(go(&format!("inbox {a}")).is_err());
    assert_eq!(go("notes alice").unwrap(), "EMPTY");
    assert!(go(&format!("share {b} alice db independent")).is_ok());
}
#[test]
fn newer_wake_cannot_complete_old_goal() {
    let mut db = setup();
    let receipt = invoke(&mut db, "wake alice x bob g start", 2).unwrap();
    let n = receipt.split_once('#').unwrap().1;
    let mut go = |cmd: &str| invoke(&mut db, &cmd.replace('@', n), 3);
    go("goal alice @ qa").unwrap();
    go("ack bob @").unwrap();
    go("wake alice x bob again retry").unwrap();
    go("claim bob x project/src").unwrap();
    go("release bob x 1 tested").unwrap();
    assert!(go("goals bob").unwrap().contains("superseded"));
    assert!(go("verify-goal alice @ ok").is_err());
    assert!(go("cancel-goal alice @ replaced")
        .unwrap()
        .contains("cancelled"));
}
#[test]
fn goals_require_evidence() {
    let mut db = setup();
    let receipt = invoke(&mut db, "wake alice x bob g start", 2).unwrap();
    let n = receipt.split_once('#').unwrap().1;
    let mut go = |cmd: &str| invoke(&mut db, &cmd.replace('@', n), 3);
    assert!(go("goal bob @ x").is_err());
    assert!(go("goal alice @ qa").unwrap().contains("pending"));
    assert_eq!(go("goals carol").unwrap(), "EMPTY");
    go("ack bob @").unwrap();
    assert!(go("goals bob").unwrap().contains("acked"));
    go("claim bob x project/src").unwrap();
    assert!(go("goals alice @").unwrap().contains("claimed"));
    assert!(go("verify-goal alice @ ok").is_err());
    go("release bob x 1 tests").unwrap();
    assert!(go("goals alice").unwrap().contains("review"));
    assert!(go("verify-goal bob @ ok").is_err());
    assert!(go("verify-goal alice @ tested")
        .unwrap()
        .contains("verified"));
    assert!(go("cancel-goal alice @ duplicate").is_err());
}
#[test]
fn rotate_once_and_fence() {
    let mut db = setup();
    for (owner, helper) in [("alice", "bob"), ("bob", "carol"), ("carol", "alice")] {
        let h = invoke(&mut db, &format!("session {owner} demo new busy long"), 2).unwrap();
        invoke(&mut db, &format!("claim {owner} {owner} repo/{owner}"), 3).unwrap();
        invoke(
            &mut db,
            &format!("park {owner} demo {h} {owner} 1 {helper} fresh checkpoint"),
            4,
        )
        .unwrap();
        assert!(invoke(&mut db, &format!("gate {owner} {owner} 1"), 5).is_err());
        assert!(invoke(&mut db, &format!("restart {owner} demo {h} {owner}"), 5).is_err());
        let command = format!("restart {helper} demo {h} {owner}");
        let v: serde_json::Value =
            serde_json::from_str(&invoke(&mut db, &command, 6).unwrap()).unwrap();
        assert_eq!(v["checkpoint"], "checkpoint");
        assert_ne!(v["handle"], h);
        assert!(invoke(&mut db, &command, 7).is_err());
        assert!(invoke(&mut db, &format!("gate {owner} {owner} 1"), 8).is_err());
        assert_eq!(
            invoke(&mut db, &format!("gate {owner} {owner} 2"), 9).unwrap(),
            "RUN"
        );
    }
}
#[test]
fn targeted_conversation() {
    let mut db = setup();
    let h = invoke(&mut db, "session bob demo new busy long", 2).unwrap();
    assert!(invoke(&mut db, "session bob demo new idle normal", 3).is_err());
    assert!(invoke(&mut db, "sessions alice demo", 4)
        .unwrap()
        .contains(&format!("{h} busy long")));
    let line = format!("knock alice demo t bob {h} same k hi");
    let first = invoke(&mut db, &line, 5).unwrap();
    assert_eq!(invoke(&mut db, &line, 6).unwrap(), first);
    let n = first.split_once('#').unwrap().1;
    assert!(invoke(&mut db, &format!("target carol {n}"), 6).is_err());
    assert_eq!(
        invoke(&mut db, &format!("target bob {n}"), 6).unwrap(),
        format!("demo {h} same")
    );
    assert!(invoke(&mut db, &format!("knock carol demo x bob {h} same b hi"), 7).is_err());
    invoke(&mut db, &format!("ack bob {n}"), 8).unwrap();
    invoke(&mut db, &format!("session bob demo {h} off long"), 9).unwrap();
    let h2 = invoke(&mut db, "session bob demo new idle normal", 10).unwrap();
    assert_ne!(h, h2);
    assert!(invoke(
        &mut db,
        &format!("knock alice demo t bob {h} same retry hi"),
        11
    )
    .is_err());
    assert!(invoke(&mut db, &format!("session bob demo {h} idle normal"), 11).is_err());
    assert!(invoke(
        &mut db,
        &format!("knock alice demo t bob {h2} same retry hi"),
        1810
    )
    .is_err());
}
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
