use std::hint::black_box;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
fn before() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|e| e.as_millis() as i64).unwrap_or(0)
}
fn time(name: &str, threads: usize, f: fn() -> i64) {
    const N: u32 = 2_000_000;
    let start = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| for _ in 0..N { black_box(f()); });
        }
    });
    println!("{name}, {threads} thread(s): {:.0} ns a call", start.elapsed().as_nanos() as f64 / f64::from(N));
}
fn main() {
    for threads in [1, 4] {
        time("before", threads, before);
        time("now_ms", threads, nocturne_app::util::now_ms);
        time("before", threads, before);
        time("now_ms", threads, nocturne_app::util::now_ms);
    }
    let dir = tempfile::tempdir().unwrap();
    let store = nocturne_app::store::Store::open(&dir.path().join("x.db")).unwrap();
    let now = nocturne_app::util::now_ms();
    store.with(|conn| {
        conn.execute_batch("BEGIN; WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2000) INSERT INTO series SELECT i,'d'||(i/20),'m',i FROM n;")?;
        conn.execute("WITH RECURSIVE b(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM b WHERE i<8640) INSERT INTO rollups SELECT s.id,300,(?1/300000-b.i)*300000,1,1,1,5 FROM series s, b", [now])?;
        conn.execute("INSERT INTO rollups SELECT series_id,3600,(bucket/3600000)*3600000,1,1,1,1 FROM rollups WHERE res=300 GROUP BY 1,3", [])?;
        conn.execute_batch("COMMIT")
    }).unwrap();
    let start = Instant::now();
    store.samples_maintain(now, Some(now)).unwrap();
    println!("first pass, 2000 series of 30 days: {:?}", start.elapsed());
    let start = Instant::now();
    store.samples_maintain(now + 3_600_000, Some(now)).unwrap();
    println!("the next one: {:?}", start.elapsed());
}
