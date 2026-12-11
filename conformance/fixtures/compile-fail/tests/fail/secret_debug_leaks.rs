// Compile-fail fixture (blocked until P2.2.1 lands Secret without Debug + gated expose).
use eghil::Secret;

fn main() {
    let s = Secret::from(vec![1u8, 2, 3]);
    println!("{:?}", s);
}

