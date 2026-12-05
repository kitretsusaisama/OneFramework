// P8 consumer qualification (ADR-P0-06, design §8).
//
// An application that depends on ONE crate (`kelson`) and reaches the database
// through `kelson::db`, naming no adapter crate. If this compiles, the
// "single public dependency, private internals" contract holds for the DB path.
use kelson::db;

fn takes_handle(_: db::DbPool) {}

#[tokio::main]
async fn main() {
    // Documented handle type and both per-driver helpers are reachable.
    let _pg = db::postgres::create_pool;
    let _my = db::mysql::create_pool;
    let _no_pool_at_startup: Option<db::DbPool> = None;
    if let Some(pool) = _no_pool_at_startup {
        takes_handle(pool);
    }
    println!("kelson consumer: db surface resolves with a single dependency");
}
