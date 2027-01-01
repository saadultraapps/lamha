fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.contains("windows") { return; }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let rc = out.join("lamha.rc");
    let icon = format!("{}/assets/icon.ico", manifest).replace('\\', "/");
    let man = format!("{}/assets/lakta.manifest", manifest).replace('\\', "/");
    std::fs::write(&rc, format!(r#"1 ICON "{icon}"
1 24 "{man}"
1 VERSIONINFO
FILEVERSION 2,10,0,0
PRODUCTVERSION 2,10,0,0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Saad Mahmoud"
      VALUE "FileDescription", "Lamha - screen capture and image editor"
      VALUE "LegalCopyright", "(c) 2026-2027 Saad Mahmoud"
      VALUE "Comments", "Developer: Saad Mahmoud, simplemason.sm@gmail.com"
      VALUE "InternalName", "Lamha"
      VALUE "FileVersion", "2.10.0"
      VALUE "ProductName", "Lamha"
      VALUE "ProductVersion", "2.10.0"
      VALUE "OriginalFilename", "Lamha.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#)).unwrap();
    let obj = out.join("lamha_res.o");
    let st = std::process::Command::new("x86_64-w64-mingw32-windres").arg(&rc).arg("-O").arg("coff").arg("-o").arg(&obj).status().expect("windres");
    assert!(st.success());
    println!("cargo:rustc-link-arg-bins={}", obj.display());
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/lakta.manifest");
    println!("cargo:rerun-if-changed=build.rs");
}
