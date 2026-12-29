# PS2 OPL Server

> **Servidor nativo Dual (`UDPFS` Ultra-Rápido + `SMBv1`) en Rust con interfaz gráfica Plug & Play para Windows y CLI interactivo para Linux / Raspberry Pi**  
> Conectá tu PlayStation 2 por cable Ethernet (al router o directo a la PC), ejecutá un solo programa y jugá desde **Open PS2 Loader (OPL)** sin activar SMBv1 en Windows, sin compartir carpetas ni instalar Samba, Python ni dependencias externas.

[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0070D1?logo=windows)](https://github.com/Vlaeminck/ps2-opl-server/releases)
[![Linux](https://img.shields.io/badge/Linux-x86__64%20%26%20ARM64-FCC624?logo=linux&logoColor=black)](https://github.com/Vlaeminck/ps2-opl-server/releases)
[![Built with Rust](https://img.shields.io/badge/Rust-Stable-orange?logo=rust)](https://www.rust-lang.org/)
[![Protocols](https://img.shields.io/badge/Protocols-UDPFS%20%2B%20SMBv1-00C2FF)](#)
[![Real Hardware Verified](https://img.shields.io/badge/PS2%20Slim%20Verified-4.64%20MB%2Fs%20Peak-22C55E)](#rendimiento-medido-en-hardware-real)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

![PS2 OPL Server v2.0 conectado por UDPFS a PS2 Slim](docs/assets/ps2-opl-server-v2-udpfs.jpg)

---

## Rendimiento medido en hardware real

Probado en una **PlayStation 2 Slim (SCPH-90001)** conectada por cable Ethernet directo a Windows 10 (`192.168.0.2` ↔ `192.168.0.10`):

| Protocolo | Velocidad pico medida | Configuración en OPL | Estado |
| :--- | :---: | :--- | :---: |
| **UDPFS (`OPNPS2LD-PS2OPLServer.ELF`)** | **4.64 MB/s** (~velocidad de lector DVD real) | **Cero configuración** (auto-descubrimiento `UDP 62966`) | Validado (31+ min, lectura + escritura real) |
| **SMBv1 (`NT LM 0.12`, OPL clásico)** | **1.77 MB/s** | IP, puerto `1024`, share `games`, usuario `guest` | Validado (22+ min estables) |

---

## Descarga e inicio rápido

Descargá los archivos desde [GitHub Releases](https://github.com/Vlaeminck/ps2-opl-server/releases/latest):

| Archivo | Plataforma | Descripción |
| :--- | :--- | :--- |
| **`PS2OPLServer.exe`** | Windows 10/11 x64 | Aplicación principal con interfaz gráfica + servidor Dual (`UDPFS + SMBv1`). |
| **`OPNPS2LD-PS2OPLServer.ELF`** | PlayStation 2 | OPL Plug & Play exclusivo para **UDPFS** (1.52 MB, para Memory Card o pendrive USB). |
| **`PS2OPLServer-Portable.zip`** | Windows 10/11 x64 | Paquete portable completo (GUI + `.ELF` + `ps2opl-cli.exe` + guías). |
| **`ps2opl-cli-linux-x86_64`** (o `.tar.gz`) | Linux PC 64-bit | Binario estático (`musl`) Dual (`UDPFS + SMBv1`) con asistente USB interactivo. |
| **`ps2opl-cli-linux-aarch64`** (o `.tar.gz`) | Raspberry Pi 3/4/5 · ARM64 | Binario estático (`musl`) Dual (`UDPFS + SMBv1`) para mini-servidores ARM64. |
| **`ps2opl-cli.exe`** | Windows 10/11 x64 | Versión CLI unificada con asistente interactivo (sin interfaz gráfica). |

### Opción A — Modo Ultra-Rápido UDPFS (Recomendado, 100% Plug & Play)

1. Copiá tus juegos `.iso` / `.zso` en `C:\PS2SMB\DVD` (o elegí tu propia carpeta / disco USB externo desde la app).
2. Ejecutá **`PS2OPLServer.exe`** en la PC. Si Firewall aparece como pendiente, tocá **Configurar** una sola vez (acepta UAC para crear las reglas `TCP 1024` y `UDP 62966`).
3. Presioná **INICIAR SERVIDOR**.
4. Abrí **`OPNPS2LD-PS2OPLServer.ELF`** en tu PS2. **No tenés que escribir IP del servidor, puerto, usuario ni nombre de carpeta**: la PS2 descubre la PC automáticamente por `UDP 62966` y muestra tus juegos al instante.

### Opción B — Modo Clásico SMBv1 (con cualquier OPL existente)

Si ya usás tu propio OPL clásico en la Memory Card, **PS2 OPL Server** también escucha en **SMBv1** al mismo tiempo:

| Parámetro en OPL | Valor predeterminado |
| :--- | :--- |
| **Address type** | `IP` |
| **PS2 Server IP (PC)** | IP local mostrada en la app (ej. `192.168.0.2`) |
| **SMB Port** | `1024` |
| **Share** | `games` |
| **Username** | `guest` |
| **Password** | *(dejar vacío)* |

---

## Cómo configurar la PC (Windows 10 / 11)

> **Importante:** con **PS2 OPL Server** **NO tenés que compartir carpetas en las propiedades de Windows**, **NO tenés que habilitar SMBv1 en Características de Windows**, **NO tenés que crear usuarios locales** y **NO tenés que desactivar el Firewall**. El programa gestiona todo internamente.

### Escenario 1 — PC y PS2 conectadas al mismo router (el más simple)

1. Conectá la PS2 al router por cable Ethernet.
2. Conectá la PC al mismo router (por cable Ethernet o Wi-Fi).
3. Abrí **`PS2OPLServer.exe`**, presioná **Configurar** en la fila *Firewall* (una sola vez) y luego **INICIAR SERVIDOR**.

### Escenario 2 — Cable Ethernet directo entre la PC y la PS2 (máxima velocidad y sin ocupar el router)

Si conectás la PS2 **directo al puerto Ethernet de tu PC** mientras seguís usando Wi-Fi para Internet:

#### Opción rápida (1 clic desde la app — Recomendado)

1. Abrí **`PS2OPLServer.exe`** y entrá a la pestaña **Configuración**.
2. En la tarjeta **Cable Ethernet Directo PC ↔ PS2 (1 clic · Opcional)**, elegí tu placa Ethernet (se detecta incluso si está en DHCP, APIPA `169.254.x.x` o con el cable desconectado).
3. Presioná **Configurar cable directo (192.168.0.2 · UAC)** y aceptá el único permiso de Windows:
   - Asigna IP fija `192.168.0.2` / máscara `255.255.255.0` sin puerta de enlace (no toca tu Wi-Fi).
   - Pasa el perfil a **Red Privada** si el cable ya está activo y crea reglas estrictas de Firewall (`localip=192.168.0.2` + `remoteip=192.168.0.0/24`) para que **"Red no identificada (Pública)"** en Windows 10/11 nunca bloquee a la PS2.
   - Si alguna vez querés volver a conectar esa placa a un router, presioná **Restaurar DHCP (automático · UAC)** en la misma pantalla.
4. Volvé al **Panel Principal** y presioná **INICIAR SERVIDOR**.

#### Alternativa manual (`ncpa.cpl`)

1. Presioná `Win + R`, escribí `ncpa.cpl` y apretá Enter.
2. Hacé clic derecho en tu placa **Ethernet** → **Propiedades** → **Protocolo de Internet versión 4 (TCP/IPv4)** → **Propiedades**.
3. Elegí **Usar la siguiente dirección IP** y cargá:
   - **Dirección IP:** `192.168.0.2`
   - **Máscara de subred:** `255.255.255.0`
   - **Puerta de enlace predeterminada y DNS:** *(dejar en blanco — así Windows sigue usando tu Wi-Fi para Internet sin conflictos)*
4. Presioná **Aceptar**. Si Windows marca esa conexión como *Red Pública (Red no identificada)*, cambiala a **Privada** o usá el botón de 1 clic de arriba.

*(Si usás `OPNPS2LD-PS2OPLServer.ELF`, la PS2 ya viene configurada por defecto con IP `192.168.0.10` y máscara `255.255.255.0`, lista para hablar directo con `192.168.0.2`.)*

---

## Cómo usar `OPNPS2LD-PS2OPLServer.ELF` en tu PS2 (Memory Card vs Pendrive)

- **Recomendado — Copiarlo a la Memory Card (`mc0:/BOOT/` o `mc0:/APPS/`):**
  - Arranca mucho más rápido, no te ocupa un puerto USB y te permite agregarlo al menú principal de **Free McBoot** o configurarlo para que **inicie automáticamente al encender la PS2**.
  - Pesa solo **1.52 MB** comprimido (entra cómodo en cualquier Memory Card de 8 MB).
- **Alternativa rápida — Ejecutarlo desde un pendrive USB (FAT32):**
  - Ideal para probarlo la primera vez sin modificar nada en tu Memory Card: copiás `OPNPS2LD-PS2OPLServer.ELF` en la raíz del pendrive, abrís **uLaunchELF** en la PS2, entrás a `mass:/` y lo ejecutás con **X** (o **O** según tu región).

### Agregar el `.ELF` al menú de arranque (o Auto-Boot) de Free McBoot

En la guía [Manual de configuración de OPL y Free McBoot](docs/CONFIGURACION_OPL.md#4-agregar-opnps2ld-ps2oplserverelf-al-menú-de-free-mcboot-y-auto-boot) tenés el paso a paso completo con **Free McBoot Configurator** para:
- Sumar `OPNPS2LD-PS2OPLServer.ELF` como una entrada visible en el menú principal de arranque de la PS2 (*Configure OSDSYS options*).
- O configurarlo en modo **Auto-Boot** (*Configure E1 launch keys → Auto*) para que la PS2 encienda directo en tu lista de juegos (manteniendo **R1** para entrar a `uLaunchELF` cuando necesites).

*(Si preferís verlo en video, en YouTube hay muchos tutoriales cortos buscando **"agregar ELF al menú de Free McBoot Configurator"** o **"auto boot OPL Free McBoot"**.)*

---

## Características principales

- **Motor Dual nativo en Rust (`UDPFS` + `SMBv1`)**:
  - **`crates/ps2opl-udpfs`**: protocolo `UDPRDMA`/`UDPFS` con auto-descubrimiento `0xF5F5`, ACK inmediato, ventana deslizante Go-Back-N, preservación de handles tras el reset del IOP (`udpfs_ioman` → `udpfs_fhi`) y soporte completo de lectura/escritura (`ISO`, `ZSO`, `CFG`, `VMC`).
  - **`crates/ps2opl-smb`**: `SMBv1 (NT LM 0.12)` con lectura *zero-copy* y `FILE_FLAG_SEQUENTIAL_SCAN`, validado byte-a-byte contra `smbserver_opl.py`.
- **Lectura y escritura habilitadas por defecto**: streaming de ISO DVD/CD (incluyendo DVD-9 > 4 GiB sin cargar el ISO en RAM), guardado de configuraciones (`CFG`) y **Virtual Memory Cards (`VMC`)**.
- **Detección inteligente de red**: prioridad Ethernet → Wi-Fi, soporte de cable directo sin gateway incluso con la PS2 apagada, e ignorado automático de adaptadores virtuales (VirtualBox, VMware, Hyper-V, WSL, VPN, APIPA).
- **Consola de logs en tiempo real + métricas en vivo**: velocidad actual, **Pico MB/s** con botón de reset, protocolo activo (`UDPFS` / `SMBv1`), filtros, búsqueda, exportación y log diario en disco.
- **Diagnóstico automático (11 comprobaciones reales)** y **seguro por diseño** (sin SMBv1 de Windows, sin desactivar Firewall, UAC solo puntual para reglas privadas, sandbox estricto contra *path traversal*).

---

## Documentación

- [Manual de instalación y actualización](docs/INSTALACION.md)
- [Manual de configuración de PC, OPL (UDPFS / SMBv1) y Free McBoot](docs/CONFIGURACION_OPL.md)
- [Estructura de carpetas, cómo agregar juegos, guía de VMC y backups](docs/ESTRUCTURA_Y_JUEGOS.md)
- [Guía de resolución de errores](docs/RESOLUCION_DE_ERRORES.md)
- [Arquitectura técnica y referencia para desarrolladores](docs/ARQUITECTURA_TECNICA.md)
- [Registro de cambios (Changelog)](CHANGELOG.md)

---

## Modo CLI con Asistente Plug & Play (Linux, Raspberry Pi y Windows)

![PS2 OPL Server CLI v2.0 con asistente interactivo](docs/assets/ps2-opl-cli-v2.png)

Además de la aplicación con interfaz gráfica de Windows, el proyecto incluye **`ps2opl-cli`** — un ejecutable liviano que corre **UDPFS + SMBv1 en paralelo** y cuenta con un **asistente interactivo** que detecta automáticamente tus pendrives USB, discos externos y carpetas `PS2SMB` con juegos:

```bash
# Linux (PC x86_64 como Linux Mint/Ubuntu o Raspberry Pi ARM64)
chmod +x ps2opl-cli-linux-x86_64
./ps2opl-cli-linux-x86_64
```

> **Tip rápido en Linux Mint / Ubuntu:** una vez que le diste permiso de ejecución (`chmod +x` o *clic derecho → Propiedades → Permisos → Permitir ejecutar el archivo como un programa*), podés **arrastrar `ps2opl-cli-linux-x86_64` directo adentro de una terminal abierta y apretar Enter** para ejecutarlo sin escribir ninguna ruta.

Al ejecutarlo sin parámetros, el **asistente Plug & Play** hace todo automáticamente:
1. Escanea tus pendrives USB / discos montados (`/media`, `/run/media`, `/mnt`) y `~/PS2SMB` (o `C:\`–`Z:\` en Windows) mostrando cuántos juegos `.iso`/`.zso` encontró en cada uno.
2. Te permite elegir con un número o **arrastrar cualquier carpeta** directo a la terminal.
3. Crea `DVD`, `CD`, `VMC`, `CFG`, `ART` si faltan y configura escritura para `CFG` y `VMC`.
4. **Paso 4 automático de red Ethernet:**
   - **En Linux:** detecta tu placa Ethernet y ofrece crear y activar el perfil **`PS2-OPL` (`192.168.0.2/24`, autoconexión)** para cable directo a la PS2 — y si detecta que tu Wi-Fi está en la misma subred `192.168.0.x`, te pregunta si querés **pausar el Wi-Fi temporalmente** mientras jugás (**se reactiva solo al cerrar con `Ctrl+C`**). También avisa si `ufw` estuviera bloqueando `UDP 62966` / `TCP 1024`.
   - **En Windows:** detecta tu placa Ethernet física (incluso en DHCP/APIPA) y ofrece prepararla en 1 clic (`192.168.0.2/24` + reglas de Firewall para cable directo vía UAC) o dejar la red sin tocar si usás router.

Para servidores sin pantalla o arranque automático (`systemd`), pasá `--root` para saltear el asistente:

```bash
# Modo automático (sin preguntas, ideal para Raspberry Pi / systemd)
./ps2opl-cli-linux-x86_64 --root "/media/usuario/PS2USB" --mode dual

# En Windows (headless)
.\dist\ps2opl-cli.exe --root C:\PS2SMB
```

---

## Compilación desde código fuente

Requisitos para compilar en Windows: Rust estable (`x86_64-pc-windows-msvc`) y Visual Studio Build Tools en Windows 10/11.

```powershell
# Verificar calidad sin advertencias
cargo clippy --workspace --all-targets -- -D warnings

# Ejecutar suite completa de pruebas unitarias e integración
cargo test --workspace

# Compilar ejecutables finales (GUI + CLIs)
cargo build --release -p ps2opl-gui -p ps2opl-cli -p ps2opl-smb -p ps2opl-udpfs

# Empaquetar versión portable en dist\
powershell -ExecutionPolicy Bypass -File scripts\package_release.ps1
```

---

## Roadmap / Ideas futuras

- **TUI interactiva a pantalla completa (`ratatui`) para `ps2opl-cli`:** navegación con flechas `↑/↓` + panel en vivo en terminal con gráfico de velocidad **MB/s + Pico MB/s**, estado de conexión de la PS2 y consola de logs integrada (ideal para Linux Mint y Raspberry Pi sin entorno gráfico).
- **Interfaz gráfica nativa para Linux** (adaptación de red, firewall `ufw`/`firewalld` y `pkexec` en `ps2opl-sys`).

---

## Agradecimientos y referencias

- [Open PS2 Loader (OPL)](https://github.com/ps2homebrew/Open-PS2-Loader), [NathanNeurotic/Open-PS2-Loader](https://github.com/NathanNeurotic/Open-PS2-Loader) (`RIPTOPLITE=udpfs`) y [ps2dev/ps2sdk](https://github.com/ps2dev/ps2sdk).
- [rickgaiser/neutrino](https://github.com/rickgaiser/neutrino) (especificación y diseño del protocolo `UDPRDMA`/`UDPFS`).
- [NathanNeurotic/PS2-Servers](https://github.com/NathanNeurotic/PS2-Servers) (`smbv1_server/smbserver_opl.py`), utilizado como referencia funcional y validación diferencial de SMBv1 para OPL.

## Licencia

Distribuido bajo licencia **MIT**. Consultá [LICENSE](LICENSE) para más detalles.
