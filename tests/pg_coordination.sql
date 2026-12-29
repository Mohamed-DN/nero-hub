-- Disposable database only. Coordination experiment, not a production migration.
\set ON_ERROR_STOP on
CREATE ROLE nh_worker NOLOGIN;
CREATE TABLE deliveries (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    tenant text NOT NULL,
    recipient text NOT NULL,
    request_key text NOT NULL,
    epoch bigint NOT NULL DEFAULT 0,
    lease_until timestamptz NOT NULL DEFAULT '-infinity',
    acknowledged boolean NOT NULL DEFAULT false,
    UNIQUE(tenant,recipient,request_key)
);
CREATE INDEX waiting ON deliveries(tenant,recipient,id) WHERE NOT acknowledged;
INSERT INTO deliveries(tenant,recipient,request_key) VALUES
 ('lab','alpha','a'),('lab','alpha','b'),('lab','beta','c'),('other','alpha','d');
INSERT INTO deliveries(tenant,recipient,request_key) VALUES ('lab','alpha','a')
 ON CONFLICT DO NOTHING;
ALTER TABLE deliveries ENABLE ROW LEVEL SECURITY;
CREATE POLICY own_inbox ON deliveries TO nh_worker
 USING (tenant=current_setting('nh.tenant',true) AND recipient=current_setting('nh.recipient',true));
GRANT SELECT,UPDATE(epoch,lease_until,acknowledged) ON deliveries TO nh_worker;
CREATE FUNCTION take_one() RETURNS TABLE(job bigint,fence bigint)
 LANGUAGE sql AS $$
 WITH next AS (
   SELECT id FROM deliveries WHERE NOT acknowledged AND lease_until<=statement_timestamp()
   ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED
 )
 UPDATE deliveries d SET epoch=d.epoch+1,lease_until=clock_timestamp()+interval '1 minute'
 FROM next WHERE d.id=next.id RETURNING d.id,d.epoch;
$$;
CREATE FUNCTION finish_job(job bigint,fence bigint) RETURNS boolean
 LANGUAGE sql AS $$
 WITH done AS (
   UPDATE deliveries SET acknowledged=true WHERE id=job AND epoch=fence
    AND NOT acknowledged AND lease_until>clock_timestamp() RETURNING id
 ) SELECT EXISTS(SELECT FROM done);
$$;
REVOKE ALL ON FUNCTION take_one(),finish_job(bigint,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION take_one(),finish_job(bigint,bigint) TO nh_worker;
