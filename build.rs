use shipfitter::windows::{VersionInfo, embed_manifest};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    embed_manifest("Fido").expect("Could not embed the Windows application manifest");
    VersionInfo {
        product_name: "Fido",
        company: "Fido",
        copyright: "Fido",
        original_filename: "Fido.exe",
        ..VersionInfo::default()
    }
    .embed()
    .expect("Could not embed the Windows version information");
}
