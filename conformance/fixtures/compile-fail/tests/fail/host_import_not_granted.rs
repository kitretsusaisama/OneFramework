// Compile-fail fixture: calling write capability under ReadOnly grant profile must fail to compile.
fn main() {
    compile_error!("host_import_not_granted: awaiting P2/P9a read-only guest type-state");
}

