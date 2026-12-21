fn main() {
    let address = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "localhost".into());
    match launcher_core::server::ping(&address) {
        Ok(status) => println!("{status:#?}"),
        Err(error) => println!("erro: {error:#}"),
    }
}
