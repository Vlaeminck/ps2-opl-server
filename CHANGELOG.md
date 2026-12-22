# Changelog

Todos los cambios relevantes de **PS2 OPL Server** se documentan en este archivo.

## [1.0.0] - 2026-12-21

### Agregado
- **Servidor SMBv1 (`NT LM 0.12`) nativo en Rust** (`crates/ps2opl-smb`):
  - Implementación completa de las 21 operaciones SMB1 requeridas por Open PS2 Loader (`cdvdman`, `smbman`, `mcemu`), validada byte-a-byte contra `smbserver_opl.py`.
  - Soporte de lectura y escritura habilitado por defecto (ISO DVD/CD, DVD-9 > 4 GiB, guardado de configuraciones `CFG` con truncado exacto y Virtual Memory Cards `VMC` con I/O posicional coherente sin buffering en espacio de usuario).
  - Sandbox estricto de rutas (bloqueo de `..`, symlinks/junctions externos, nombres reservados de Windows y Alternate Data Streams) y restricción a red local LAN / IP específica de PS2.
  - Runner CLI headless independiente (`ps2opl-smb-cli`) para pruebas y automatización.
- **Gestores de sistema Windows** (`crates/ps2opl-sys`):
  - Detección automática de red Win32 (`GetAdaptersAddresses`) con prioridad Ethernet → Wi-Fi, soporte de cable directo PC ↔ PS2 sin gateway (incluso antes de encender la consola) y filtrado de interfaces virtuales/VPN/APIPA.
  - Gestor de Firewall de Windows (`PS2 OPL Server SMBv1`) con verificación COM sin privilegios elevados (`HNetCfg.FwPolicy2`), elevación UAC puntual únicamente al crear/actualizar la regla, y detección de conflictos de puerto con PID/proceso (`GetExtendedTcpTable`).
  - Gestor de biblioteca (`DVD`, `CD`, `VMC`, `CFG`, `ART`) con detección de desconexión o cambio de letra en discos externos USB (`VolumeSerialNumber`).
  - Motor de diagnóstico automático de 11 comprobaciones reales y `LogManager` estructurado persistente.
- **Interfaz gráfica Plug & Play** (`crates/ps2opl-gui` con `egui`/`eframe`):
  - Tema oscuro inspirado en PlayStation 2 con fuentes nativas de Windows (`Segoe UI` / `Consolas`), ícono embebido y manifiesto `asInvoker`.
  - Consola de logs en tiempo real integrada (filtros, búsqueda, auto-scroll, copiado, exportación).
  - Asistente de configuración OPL con botones de copiado rápido y guía visual paso a paso.
- **Empaquetado y documentación**:
  - Script de paquete portable (`scripts/package_release.ps1`) e instalador Windows Inno Setup (`installer/PS2OPLServer.iss`).
  - Documentación completa en español (`README.md` y `docs/`).
