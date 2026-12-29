# Changelog

Todos los cambios relevantes de **PS2 OPL Server** se documentan en este archivo.

## [Unreleased]

### Agregado
- **Configuración en 1 clic de Cable Ethernet Directo PC ↔ PS2 en Windows (`PS2OPLServer.exe` y `ps2opl-cli.exe`)**:
  - Detección de placas Ethernet físicas incluso en estado DHCP, APIPA (`169.254.x.x`) o sin enlace (`PS2 apagada`).
  - Nueva tarjeta opcional en **Configuración** (*Cable Ethernet Directo PC ↔ PS2 · 1 clic*) con elevación UAC puntual (`PowerShell -EncodedCommand`):
    - Asigna IP fija `192.168.0.2 / 255.255.255.0` sin puerta de enlace (sin tocar el Wi-Fi).
    - Cambia el perfil activo a **Privado** si el enlace está levantado y crea reglas estrictas de Firewall (`localip=192.168.0.2`, `remoteip=192.168.0.0/24`, `profile=private,public`) para evitar bloqueos por **"Red no identificada (Pública)"** en Windows 10/11.
    - Botón complementario **Restaurar DHCP (automático · UAC)** para revertir la placa a configuración de fábrica y limpiar las reglas de cable directo.
  - Aviso contextual en el Panel Principal y Diagnóstico cuando se detecta una placa Ethernet en APIPA o en *Red Pública* sin reglas de cable directo.
  - Paso 4/4 opcional en el asistente interactivo de `ps2opl-cli.exe` en Windows (paridad con el Paso 4/4 de Linux).

## [2.0.0] - 2026-12-24

### Agregado
- **Servidor nativo `UDPFS` (`UDPRDMA`) en Rust** (`crates/ps2opl-udpfs`):
  - Implementación completa sobre `UDP 62966` (`0xF5F6`) con auto-descubrimiento `0xF5F5`, ACK inmediato, ventana deslizante Go-Back-N (`SEND_WINDOW = 8`), y todas las operaciones de archivo y bloque (`OPEN`, `CLOSE`, `READ`, `WRITE`, `LSEEK`, `DREAD`, `GETSTAT`, `MKDIR`, `REMOVE`, `RMDIR`, `BREAD`, `BWRITE`).
  - Preservación de handles abiertos y reinicio limpio de secuencias `UDPRDMA` en cada `PT_DISCOVERY` para el traspaso tras el reset del IOP (`udpfs_ioman` → `udpfs_fhi`) al lanzar juegos con soporte de VMC y CFG.
  - Validado en hardware real (**PS2 Slim SCPH-90001**): **4.64 MB/s de pico** (~2.6× más rápido que SMBv1), 31+ minutos continuos sin cortes, lectura de 182.4 MB y escritura real confirmada.
  - Nuevo runner CLI headless independiente (`ps2opl-udpfs-cli.exe`).
- **Compilación dedicada Plug & Play de OPL (`OPNPS2LD-PS2OPLServer.ELF`, 1.52 MB LZMA)**:
  - Compilado con `ps2dev v2.0.0` en modo `RIPTOPLITE=udpfs` con auto-inicio UDPFS al arrancar (sin menús complejos ni configuración manual de IP/puerto/share) y fallback silencioso al core nativo `udpfs_cdvdman` + `udpfs_mcemu`.
- **Modo Dual (`UDPFS + SMBv1`) en GUI y Firewall**:
  - `PS2OPLServer.exe` inicia ambos motores en paralelo por defecto (configurable a Dual, Solo UDPFS o Solo SMBv1).
  - Indicador en tiempo real del protocolo activo (`UDPFS` o `SMBv1`) y medidor de **Pico MB/s** con botón de reinicio.
  - Verificación y creación unificada de reglas de Firewall de Windows (`PS2 OPL Server SMBv1` en `TCP 1024` + `PS2 OPL Server UDPFS` en `UDP 62966`).
- **Documentación v2.0**:
  - Captura real del servidor conectado por UDPFS, guía de configuración de PC (router y cable Ethernet directo), recomendación de Memory Card vs pendrive USB y tutorial paso a paso para agregar el `.ELF` al menú o Auto-Boot de Free McBoot.

### Mejorado
- **Optimizaciones SMBv1 (`crates/ps2opl-smb`)**: lectura *zero-copy* en `READ_ANDX` (`ReplyData::IoBuf`) y apertura con `FILE_FLAG_SEQUENTIAL_SCAN` en Windows.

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
