//! The scaling runner: every action on every source at 100, 1,000 and 10,000
//! formulas, and the direction of growth. Manual and local only:
//! `cargo bench --features bench --bench scaling`. See `src/scaling/mod.rs` for the options.

fn main() {
    siffra_engine::scaling::main();
}
