//! Nest desktop application. The UI toolkit is chosen by spike T0.6 (PLAN D3).

fn main() {
    println!(
        "nest-app {} (UI comes with T0.6)",
        env!("CARGO_PKG_VERSION")
    );
    let _ = (nest_core::VERSION, nest_store::VERSION);
}
