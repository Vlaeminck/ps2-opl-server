# PS2 OPL Server

> **Servidor SMBv1 nativo en Rust con interfaz gráfica Plug & Play para Windows (64 bits)**  
> Conectá tu PlayStation 2 por cable Ethernet (al router o directo a la PC), ejecutá un solo programa y jugá desde **Open PS2 Loader (OPL)** sin activar SMBv1 en Windows ni instalar Python ni dependencias externas.

[![Platform](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0070D1?logo=windows)](https://github.com/Vlaeminck/ps2-opl-server/releases)
[![Built with Rust](https://img.shields.io/badge/Rust-Stable-orange?logo=rust)](https://www.rust-lang.org/)
[![Protocol](https://img.shields.io/badge/Protocol-SMBv1%20(NT%20LM%200.12)-00C2FF)](#)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

---

## Descarga e inicio rápido (para usuarios)

1. Descargá **`PS2OPLServer.exe`** (o **`PS2OPLServer-Portable.zip`**) desde [GitHub Releases](https://github.com/Vlaeminck/ps2-opl-server/releases/latest).
2. Ejecutá **`PS2OPLServer.exe`** (no necesita instalación ni permisos de administrador permanentes).
3. En la tarjeta **Conexión y Red**, si Firewall aparece pendiente, presioná **Configurar** una sola vez y aceptá el permiso de Windows (UAC).
4. Configurá OPL en tu PS2 una única vez con los datos mostrados en pantalla:

| Parámetro en OPL | Valor predeterminado |
| :--- | :--- |
| **Address type** | `IP` |
| **PS2 Server IP (PC)** | IP local mostrada en la app (ej. `192.168.0.2`) |
| **SMB Port** | `1024` |
| **Share** | `games` |
| **Username** | `guest` |
| **Password** | *(dejar vacío)* |

5. Copiá tus juegos `.iso` / `.zso` en `C:\PS2SMB\DVD` (o elegí tu propia carpeta / disco USB externo).
6. Presioná **INICIAR SERVIDOR**, abrí OPL en tu PS2 y jugá.

---

## Características principales

- **SMBv1 (`NT LM 0.12`) nativo en Rust**: implementado específicamente para la compatibilidad real con `cdvdman`, `smbman` y `mcemu` de Open PS2 Loader.
- **Probado en hardware real**: validado en PlayStation 2 Slim (SCPH-90001) con Open PS2 Loader, tanto vía router como por cable Ethernet directo PC ↔ PS2.
- **Lectura y escritura habilitadas por defecto**: streaming de ISO DVD/CD (incluyendo DVD-9 > 4 GiB sin cargar el ISO en RAM), guardado de configuraciones individuales (`CFG`) y creación/uso de **Virtual Memory Cards (`VMC`)**.
- **Detección inteligente de red**: detecta adaptadores Ethernet y Wi-Fi físicos (prioridad Ethernet → Wi-Fi, soportando cable directo sin gateway incluso con la PS2 apagada) e ignora interfaces virtuales (VirtualBox, VMware, Hyper-V, WSL, VPN, APIPA).
- **Consola de logs en tiempo real**: registro estructurado estilo terminal integrado en la interfaz, con colores, filtros por categoría, búsqueda, pausa de scroll, copiado, exportación y archivo diario persistente.
- **Diagnóstico automático (11 comprobaciones reales)**: detecta conflictos de puerto indicando PID y nombre de proceso, rangos excluidos de Windows, permisos, regla de Firewall, lectura de ISO y estado de discos externos USB.
- **Seguro por diseño**:
  - **NO** habilita SMBv1 en Windows.
  - **NO** desactiva el Firewall de Windows.
  - **NO** requiere ejecutarse como administrador (pide UAC únicamente para crear la regla `PS2 OPL Server SMBv1` en perfil Privado).
  - Restringe conexiones a la red local (o IP exacta de tu PS2) y bloquea cualquier intento de escape de ruta (*path traversal*, symlinks externos, nombres reservados y *Alternate Data Streams*).

---

## Documentación

- [Manual de instalación y actualización](docs/INSTALACION.md)
- [Manual de configuración de Open PS2 Loader (OPL)](docs/CONFIGURACION_OPL.md)
- [Estructura de carpetas, cómo agregar juegos, guía de VMC y backups](docs/ESTRUCTURA_Y_JUEGOS.md)
- [Guía de resolución de errores](docs/RESOLUCION_DE_ERRORES.md)
- [Arquitectura técnica y referencia para desarrolladores](docs/ARQUITECTURA_TECNICA.md)
- [Registro de cambios (Changelog)](CHANGELOG.md)

---

## Compilación desde código fuente

Requisitos: Rust estable (`x86_64-pc-windows-msvc`) y Visual Studio Build Tools en Windows 10/11.

```powershell
# Verificar calidad sin advertencias
cargo clippy --workspace --all-targets -- -D warnings

# Ejecutar suite completa de pruebas unitarias e integración
cargo test --workspace

# Compilar ejecutable final de escritorio
cargo build --release -p ps2opl-gui

# Empaquetar versión portable en dist\
powershell -ExecutionPolicy Bypass -File scripts\package_release.ps1

# (Opcional) Ejecutar servidor SMBv1 headless sin interfaz gráfica
cargo run -p ps2opl-smb --bin ps2opl-smb-cli -- --port 1024 --share games --root C:\PS2SMB
```

---

## Agradecimientos y referencias

- [Open PS2 Loader (OPL)](https://github.com/ps2homebrew/Open-PS2-Loader) y [ps2sdk (`smbman`)](https://github.com/ps2dev/ps2sdk).
- [NathanNeurotic/PS2-Servers](https://github.com/NathanNeurotic/PS2-Servers) (`smbv1_server/smbserver_opl.py`), utilizado como referencia funcional y validación diferencial del protocolo SMBv1 para OPL.

## Licencia

Distribuido bajo licencia **MIT**. Consultá [LICENSE](LICENSE) para más detalles.
