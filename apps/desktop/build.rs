//! Windows: embeds the app icon into scriba.exe (resource id 1, which GPUI
//! also loads as the window icon). Nothing to do on Linux.
//!
//! The check is on the *host*, because the Windows build is done natively on
//! Windows (see docs/windows.md); a cross-compiled exe would have no icon.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/windows/scriba.rc");
        println!("cargo:rerun-if-changed=assets/icon/scriba.ico");
        embed_resource::compile("assets/windows/scriba.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
