"""Disposable, network-isolated PostgreSQL queue experiment. Requires cached PG19."""
import subprocess
from pathlib import Path
from uuid import uuid4
import time

name = "nh-probe-" + uuid4().hex[:12]
base = ["podman", "exec", "-i", name, "psql", "-XqAt", "-U", "postgres", "-v", "ON_ERROR_STOP=1"]
scope = "SET ROLE nh_worker; BEGIN; SET LOCAL nh.tenant='lab'; SET LOCAL nh.recipient='alpha'; "


def sql(statement):
    return subprocess.check_output(base, input=statement, text=True, timeout=15).strip()


def check(statement, expected):
    got = sql(statement)
    if got != expected:
        raise AssertionError((expected, got))


def exercise():
    for _ in range(40):
        if subprocess.run(["podman","exec",name,"pg_isready","-U","postgres","-h","127.0.0.1"],
                          stdout=subprocess.DEVNULL,timeout=5).returncode == 0:
            break
        time.sleep(0.5)
    sql(Path(__file__).with_suffix(".sql").read_text(encoding="utf-8"))
    check("SET ROLE nh_worker; SELECT count(*) FROM deliveries;", "0")
    check(scope + "SELECT count(*) FROM deliveries; COMMIT; SELECT count(*) FROM deliveries;", "2\n0")
    # Keep a real transaction open while a second backend consumes the other row.
    with subprocess.Popen(base, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as one:
        try:
            one.stdin.write(scope + "SELECT * FROM take_one();\n")
            one.stdin.flush()
            for _ in range(25):
                if sql("SELECT count(*) FROM pg_stat_activity WHERE state='idle in transaction' AND query LIKE '%take_one%';") == "1":
                    break
                time.sleep(.1)
            else:
                raise TimeoutError("First worker did not acquire its lease")
            check(scope + "SET LOCAL statement_timeout='2s'; SELECT * FROM take_one(); COMMIT;", "2|1")
            out,_ = one.communicate("COMMIT;\n", timeout=10)
            if one.returncode or out.strip() != "1|1":
                raise AssertionError(out)
        finally:
            if one.poll() is None:
                one.kill()
    check(scope + "SELECT * FROM take_one(); COMMIT;", "")
    sql("UPDATE deliveries SET lease_until='-infinity' WHERE id=1;")
    check(scope + "SELECT * FROM take_one(); SELECT finish_job(1,1),finish_job(3,1); COMMIT;", "1|2\nf|f")
    check(scope + "SELECT finish_job(1,2); SELECT finish_job(1,2); COMMIT;", "t\nf")
    print("PASS PG19 scopes, deduplication, concurrent claims, expiry, stale and duplicate ACK")


if __name__ == "__main__":
    subprocess.run(["podman","run","--rm","--pull=never","--network","none","--name",name,
                    "-d","-e","POSTGRES_HOST_AUTH_METHOD=trust","docker.io/library/postgres:19-alpine"],check=True)
    try:
        exercise()
    finally:
        subprocess.run(["podman","rm","-f","--ignore","-t","1",name],check=True)
