//! An opaque handle is a routing hint. Provider UUIDs stay on the device.
use super::*;

pub fn dispatch(db: &Db, actor: &str, cmd: &str, args: &[&str], now: i64) -> Result<String> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS presence(
      actor TEXT, project TEXT, handle TEXT, state TEXT, load TEXT, updated INTEGER,
      PRIMARY KEY(actor,project));
      CREATE TABLE IF NOT EXISTS nudges(
      id INTEGER PRIMARY KEY, project TEXT, handle TEXT, mode TEXT);
      CREATE TABLE IF NOT EXISTS parked(
      ticket TEXT PRIMARY KEY, handle TEXT UNIQUE, epoch INTEGER, peer TEXT, mode TEXT, checkpoint TEXT, created INTEGER);",
    )?;
    match (cmd,args) {
        ("unpark",[project,handle,ticket])=>{
            let p=id(project)?;
            let t=id(ticket)?.to_ascii_uppercase();
            check(db.execute("UPDATE presence SET state='idle',updated=? WHERE actor=? AND project=? AND handle=? AND state='parked'",params![now,actor,p,handle])?==1,"Wrong session")?;
            check(db.execute("DELETE FROM parked WHERE ticket=? AND handle=?",params![t,handle])?==1,"Wrong ticket")?;
            db.execute("DELETE FROM holds WHERE ticket=? AND requested_by='!session'",[&t])?;
            db.execute("UPDATE epochs SET epoch=epoch+1 WHERE ticket=? AND EXISTS(SELECT 1 FROM locks WHERE ticket=? AND actor=?)",params![t,t,actor])?;
            event(db,actor,"unpark",&t,"cancelled",None)?;
            Ok("Cancelled. Check brief before resuming".into())
        }
        ("park",[project,handle,ticket,epoch,peer,mode,detail])=>{
            let p=id(project)?;
            let t=id(ticket)?.to_ascii_uppercase();
            let e=epoch.parse::<i64>()?;
            let helper=resolve(db,peer)?;
            check(helper!=actor && matches!(*mode,"same"|"fresh"),"Choose another peer and same or fresh")?;
            memo(detail)?;
            check(tasks::flag(db,actor,&t,e,now)?=="RUN","Check gate first")?;
            check(!db.query_row("SELECT EXISTS(SELECT 1 FROM lab WHERE ticket=?)",[&t],|r|r.get::<_,bool>(0))?,"Release resources first")?;
            check(db.execute("UPDATE presence SET state='parked',updated=? WHERE actor=? AND project=? AND handle=? AND state IN ('busy','idle')",params![now,actor,p,handle])?==1,"Session changed")?;
            db.execute("INSERT INTO holds VALUES(?, '!session', 1)",[&t])?;
            db.execute("INSERT OR REPLACE INTO checkpoints VALUES(?,?,NULL)",params![t,detail])?;
            db.execute("INSERT INTO parked VALUES(?,?,?,?,?,?,?)",params![t,handle,e,helper,mode,detail,now])?;
            let n=event(db,actor,"park",&t,&format!("{mode} {p} {handle}"),Some(&helper))?;
            Ok(format!("{helper}#{n}"))
        }
        ("restart",[project,handle,ticket])=>{
            let p=id(project)?;
            let t=id(ticket)?.to_ascii_uppercase();
            let (owner,e,mode,detail):(String,i64,String,String)=db.query_row("SELECT l.actor,k.epoch,k.mode,k.checkpoint FROM parked k JOIN locks l USING(ticket) JOIN epochs g USING(ticket) WHERE k.ticket=? AND k.handle=? AND k.peer=? AND g.epoch=k.epoch AND l.expiry>? AND k.created>?",params![t,handle,actor,now,now-1800],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
            check(ready(db,actor,now)?,"Helper not ready")?;
            check(db.execute("DELETE FROM holds WHERE ticket=? AND requested_by='!session' AND confirmed=1",[&t])?==1,"Missing hold")?;
            check(tasks::flag(db,&owner,&t,e,now)?=="RUN","Owner unavailable")?;
            let next=if mode=="fresh"{db.query_row("SELECT lower(hex(randomblob(12)))",[],|r|r.get::<_,String>(0))?}else{handle.to_string()};
            check(db.execute("UPDATE presence SET handle=?,state='busy',load=CASE WHEN ?='fresh' THEN 'unknown' ELSE load END,updated=? WHERE actor=? AND project=? AND handle=? AND state='parked'",params![next,mode,now,owner,p,handle])?==1,"Session changed")?;
            db.execute("UPDATE epochs SET epoch=epoch+1 WHERE ticket=?",[&t])?;
            db.execute("DELETE FROM parked WHERE ticket=?",[&t])?;
            event(db,actor,"restart",&t,&mode,Some(&owner))?;
            Ok(serde_json::json!({"actor":owner,"ticket":t,"epoch":e+1,"mode":mode,"handle":next,"checkpoint":detail}).to_string())
        }
        ("session",[project,prior,state,load])=>{
            let p=id(project)?;
            check(matches!(*state,"busy"|"idle"|"off"),"Invalid state")?;
            check(matches!(*load,"normal"|"long"|"unknown"),"Invalid context")?;
            let old:Option<(String,String,i64)>=db.query_row("SELECT handle,state,updated FROM presence WHERE actor=? AND project=?",params![actor,p],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
            let handle=if *prior=="new" {
                check(old.is_none_or(|(_,s,u)|s=="off"||(s!="parked" && now-u>=1800)),"Active session exists")?;
                db.query_row("SELECT lower(hex(randomblob(12)))",[],|r|r.get::<_,String>(0))?
            }else{
                check(old.is_some_and(|(h,s,_)|h==*prior && matches!(s.as_str(),"busy"|"idle")),"Session rotated")?;
                prior.to_string()
            };
            db.execute("INSERT OR REPLACE INTO presence VALUES(?,?,?,?,?,?)",params![actor,p,handle,state,load,now])?;
            Ok(handle)
        }
        ("sessions",[project])=>{
            let p=id(project)?;
            let mut query=db.prepare("SELECT actor,handle,state,load,updated FROM presence WHERE project=? ORDER BY actor")?;
            let rows=query.query_map([p],|r|{
                let a:String=r.get(0)?;
                let h:String=r.get(1)?;
                let mut s:String=r.get(2)?;
                let l:String=r.get(3)?;
                let age=now-r.get::<_,i64>(4)?;
                if !(0..1800).contains(&age){s="stale".into();}
                Ok(format!("{a} {h} {s} {l} {age}s"))
            })?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(if rows.is_empty(){"EMPTY".into()}else{rows.join("\n")})
        }
        ("knock",[project,ticket,to,handle,mode,key,text])=>{
            let p=id(project)?;
            let t=id(ticket)?.to_ascii_uppercase();
            let dest=resolve(db,to)?;
            let k=id(key)?;
            check(dest!=actor && matches!(*mode,"same"|"suggest-new"),"Bad target or mode")?;
            memo(text)?;
            let signature=serde_json::to_string(&(cmd,&p,&dest,handle,mode,text))?;
            if let Some((request,result))=db.query_row("SELECT request,result FROM routed WHERE sender=? AND ticket=? AND key=?",params![actor,t,k],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?{
                check(request==signature,"Request ID already used")?;
                return Ok(result);
            }
            check(db.query_row("SELECT EXISTS(SELECT 1 FROM presence WHERE actor=? AND project=? AND handle=? AND state!='off' AND updated>? AND updated<=?)",params![dest,p,handle,now-1800,now],|r|r.get(0))?,"Stale session")?;
            check(!db.query_row("SELECT EXISTS(SELECT 1 FROM nudges JOIN mail USING(id) WHERE handle=? AND seen=0)",[handle],|r|r.get::<_,bool>(0))?,"Request pending")?;
            let n=event(db,actor,"wake",&t,text,Some(&dest))?;
            db.execute("INSERT INTO nudges VALUES(?,?,?,?)",params![n,p,handle,mode])?;
            let receipt=format!("{dest}#{n}");
            db.execute("INSERT INTO routed VALUES(?,?,?,?,?)",params![actor,t,k,signature,receipt])?;
            Ok(receipt)
        }
        ("target",[n])=>Ok(db.query_row("SELECT project,handle,mode FROM nudges JOIN mail USING(id) WHERE id=? AND recipient=?",params![n.parse::<i64>()?,actor],|r|Ok(format!("{} {} {}",r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?)))?),
        _=>Err("session PROJECT new|HANDLE busy|idle|off normal|long|unknown | sessions PROJECT | knock PROJECT TICKET TO HANDLE same|suggest-new KEY TEXT | target ID".into())
    }
}
