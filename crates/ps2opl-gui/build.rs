fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        let icon_path = std::path::Path::new("../../assets/icon.ico");
        if icon_path.exists() {
            res.set_icon("../../assets/icon.ico");
        }
        res.set("ProductName", "PS2 OPL Server");
        res.set(
            "FileDescription",
            "PS2 OPL Server — Servidor SMBv1 nativo para Open PS2 Loader",
        );
        res.set("OriginalFilename", "PS2OPLServer.exe");
        res.set("CompanyName", "PS2 OPL Server");
        // Explicitly request asInvoker so Windows never forces permanent elevation.
        res.set_manifest(
            r#"
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#,
        );
        if let Err(e) = res.compile() {
            println!("cargo:warning=No se pudo incrustar recurso Windows: {}", e);
        }
    }
}
