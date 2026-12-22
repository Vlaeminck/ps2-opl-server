# Manual de Instalación y Actualización

## Requisitos del sistema

- **Sistema operativo**: Windows 10 o Windows 11 de 64 bits.
- **Red**: PC y PlayStation 2 conectadas al mismo router (PS2 por Ethernet; PC por Ethernet o Wi-Fi).
- **Dependencias externas**: Ninguna. No necesitás instalar Python, Node.js, Java, Rust ni activar SMBv1 en Windows.
- **Conexión a Internet**: No se requiere después de descargar la aplicación.

---

## Opción 1: Versión Portable (sin instalador)

1. Descomprimí el archivo `PS2OPLServer-Portable.zip` en la carpeta que prefieras (por ejemplo `C:\Programas\PS2OPLServer` o un pendrive).
2. Verificá que el archivo `portable.flag` esté junto a `PS2OPLServer.exe` (eso le indica al programa que guarde `config.toml` y los `logs/` dentro de esa misma carpeta).
3. Hacé doble clic en **`PS2OPLServer.exe`**.

## Opción 2: Instalador de Windows

1. Ejecutá `PS2OPLServer-Setup.exe` (generado desde `installer\PS2OPLServer.iss` con Inno Setup).
2. Seguí el asistente (podés marcar la casilla para crear un acceso directo en el Escritorio).
3. Abrí **PS2 OPL Server** desde el Escritorio o el Menú Inicio.
4. Para desinstalar en cualquier momento, usá **Configuración de Windows → Aplicaciones → PS2 OPL Server → Desinstalar**. Tus juegos, VMC y configuraciones en `C:\PS2SMB` **nunca se eliminan** al desinstalar.

---

## Primer inicio (Plug & Play)

Al abrir **PS2 OPL Server** por primera vez:

1. Detecta automáticamente tu interfaz Ethernet o Wi-Fi y tu IP local.
2. Verifica o crea `C:\PS2SMB` con las subcarpetas `DVD`, `CD`, `VMC`, `CFG` y `ART` (sin tocar archivos existentes).
3. Comprueba si existe la regla de entrada `PS2 OPL Server SMBv1` en el Firewall de Windows. Si falta, presioná **Configurar** en la tarjeta de Conexión y aceptá el permiso UAC una única vez.
4. Copiá los datos que aparecen en **Configuración OPL** dentro de tu PlayStation 2 (una sola vez).
5. Presioná **INICIAR SERVIDOR** y jugá desde OPL.

En los inicios siguientes solo tenés que abrir el programa y presionar **INICIAR SERVIDOR**.

---

## Cómo actualizar la aplicación

- **Versión portable**: cerrá PS2 OPL Server y reemplazá únicamente `PS2OPLServer.exe` por la nueva versión. Mantené tu `config.toml` y `portable.flag` intactos.
- **Versión instalada**: ejecutá el nuevo instalador sobre la instalación actual. Tu configuración en `%APPDATA%\PS2OPLServer\config.toml` y tus juegos/VMC se conservarán automáticamente.
