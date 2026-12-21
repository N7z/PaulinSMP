use launcher_core::fetch_mods;

fn main() -> anyhow::Result<()> {
    let list = fetch_mods(&|_| {})?;
    println!(
        "Minecraft {} | Fabric {:?} | {} mods",
        list.minecraft,
        list.fabric,
        list.mods.len()
    );
    for entry in &list.mods {
        println!(
            "{:<38} {:?}{} | {}",
            entry.name,
            entry.side,
            if entry.library { " [lib]" } else { "" },
            entry
                .description
                .as_deref()
                .unwrap_or("-")
                .chars()
                .take(60)
                .collect::<String>()
        );
    }
    Ok(())
}
