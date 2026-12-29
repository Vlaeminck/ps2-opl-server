# Manual de Instalación y Actualización

## Requisitos del sistema

- **Sistema operativo**: Windows 10 o Windows 11 de 64 bits.
- **Red**: PC y PlayStation 2 conectadas al mismo router o mediante **cable Ethernet directo PC ↔ PS2**.
- **Dependencias externas**: Ninguna. No necesitás instalar Python, Node.js, Java, Rust, ni activar SMBv1 en Windows ni compartir carpetas en Windows.
- **Conexión a Internet**: No se requiere después de descargar la aplicación.

---

## Opción 1: Versión Portable (sin instalador)

1. Descomprimí **`PS2OPLServer-Portable.zip`** en la carpeta que prefieras (por ejemplo `C:\Programas\PS2OPLServer` o un pendrive).
2. Verificá que el archivo `portable.flag` esté junto a `PS2OPLServer.exe` (eso le indica al programa que guarde `config.toml` y los `logs/` dentro de esa misma carpeta).
3. El paquete incluye además:
   - `OPNPS2LD-PS2OPLServer.ELF` (OPL Plug & Play para UDPFS).
   - `ps2opl-cli.exe` (CLI unificado Dual con asistente interactivo).
4. Hacé doble clic en **`PS2OPLServer.exe`**.

> **¿Conectás la PS2 por cable Ethernet directo a la PC (sin router)?** En **Configuración → Cable Ethernet Directo PC ↔ PS2 (1 clic)** podés preparar automáticamente la IP fija `192.168.0.2/24` y las reglas de Firewall para *"Red no identificada (Pública)"* con un solo permiso UAC (y restaurar DHCP cuando quieras).

## Opción 2: Instalador de Windows

1. Ejecutá `PS2OPLServer-Setup.exe` (generado desde `installer\PS2OPLServer.iss` con Inno Setup).
2. Seguí el asistente (podés marcar la casilla para crear un acceso directo en el Escritorio).
3. Abrí **PS2 OPL Server** desde el Escritorio o el Menú Inicio.
4. Para desinstalar en cualquier momento, usá **Configuración de Windows → Aplicaciones → PS2 OPL Server → Desinstalar**. Tus juegos, VMC y configuraciones en `C:\PS2SMB` **nunca se eliminan** al desinstalar.

---

## Primer inicio (Plug & Play)

Al abrir **PS2 OPL Server** por primera vez:

1. Detecta automáticamente tu interfaz Ethernet o Wi-Fi y tu IP local (incluyendo placas Ethernet conectadas directo a la PS2 aunque la consola esté apagada).
2. Verifica o crea `C:\PS2SMB` con las subcarpetas `DVD`, `CD`, `VMC`, `CFG` y `ART` (sin tocar archivos existentes).
3. Comprueba si existen las reglas de entrada del Firewall de Windows (`PS2 OPL Server SMBv1` en `TCP 1024` y `PS2 OPL Server UDPFS` en `UDP 62966`). Si faltan, presioná **Configurar** en la tarjeta de Conexión y aceptá el permiso UAC una única vez.
4. Presioná **INICIAR SERVIDOR** (por defecto inicia en **Modo Dual: UDPFS + SMBv1**).
5. En tu PS2 ejecutá **`OPNPS2LD-PS2OPLServer.ELF`** (sin configurar nada) o tu OPL clásico en SMBv1.

En los inicios siguientes solo tenés que abrir el programa y presionar **INICIAR SERVIDOR**.

---

## Cómo actualizar la aplicación

- **Versión portable**: cerrá PS2 OPL Server y reemplazá `PS2OPLServer.exe` (y opcionalmente los CLIs y `OPNPS2LD-PS2OPLServer.ELF`) por la nueva versión. Mantené tu `config.toml` y `portable.flag` intactos.
- **Versión instalada**: ejecutá el nuevo instalador sobre la instalación actual. Tu configuración en `%APPDATA%\PS2OPLServer\config.toml` y tus juegos/VMC se conservarán automáticamente.
