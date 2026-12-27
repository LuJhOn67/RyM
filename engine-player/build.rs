//! Windows: the player's .exe carries RyM's icon, so Explorer and a taskbar pin show it.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = format!("{}/../assets/icons/rym-slint.ico", std::env::var("CARGO_MANIFEST_DIR").unwrap().replace('\\', "/"));
    println!("cargo:rerun-if-changed={icon}");
    let script = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("rym-engine.rc");
    std::fs::write(&script, format!("1 ICON \"{icon}\"\n")).unwrap();
    embed_resource::compile(&script, embed_resource::NONE).manifest_optional().unwrap();
}
