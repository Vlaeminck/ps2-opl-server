# Manual de Configuración: PC, Open PS2 Loader (OPL) y Free McBoot

Esta guía cubre tanto la configuración inicial de tu PC como los dos modos de conexión en tu PlayStation 2 (**UDPFS Ultra-Rápido Plug & Play** y **SMBv1 Clásico**), además de cómo agregar `OPNPS2LD-PS2OPLServer.ELF` al menú de arranque de **Free McBoot**.

---

## 1. Preparar la PC (Windows 10 / 11)

> Con **PS2 OPL Server** **NO necesitás compartir carpetas en propiedades de Windows**, **NO necesitás activar SMBv1 de Windows**, **NO necesitás crear usuarios locales** ni desactivar el Firewall.

### Opción A — PC y PS2 conectadas al mismo router

1. Conectá un cable de red **Ethernet (RJ-45)** desde tu PS2 a un puerto LAN del router.
2. Asegurate de que tu PC esté conectada al mismo router (por Ethernet o Wi-Fi).
3. Abrí **`PS2OPLServer.exe`**, presioná **Configurar** en la fila *Firewall* (una sola vez, aceptando el permiso UAC de Windows) y luego **INICIAR SERVIDOR**.

### Opción B — Cable Ethernet directo entre la PC y la PS2 (recomendado para máxima estabilidad)

Si conectás el cable de red directo del puerto Ethernet de la PC a la PS2 (mientras usás Wi-Fi para Internet):

1. Presioná `Win + R`, escribí `ncpa.cpl` y apretá **Enter**.
2. Hacé clic derecho sobre tu adaptador **Ethernet** → **Propiedades**.
3. Seleccioná **Protocolo de Internet versión 4 (TCP/IPv4)** → **Propiedades**.
4. Elegí **Usar la siguiente dirección IP** y completá:
   - **Dirección IP:** `192.168.0.2`
   - **Máscara de subred:** `255.255.255.0`
   - **Puerta de enlace predeterminada:** *(dejar vacío para no interferir con tu Wi-Fi)*
   - **DNS:** *(dejar vacío)*
5. Aceptá los cambios.
6. Abrí **`PS2OPLServer.exe`**: detectará automáticamente `Ethernet (192.168.0.2)` incluso con la PS2 apagada. Presioná **Configurar** en *Firewall* (una única vez) e **INICIAR SERVIDOR**.

---

## 2. Modo Ultra-Rápido UDPFS con `OPNPS2LD-PS2OPLServer.ELF` (Recomendado)

El archivo **`OPNPS2LD-PS2OPLServer.ELF`** (1.52 MB) está compilado específicamente para **UDPFS** en modo Plug & Play: alcanza hasta **~4.6 MB/s** en hardware real (casi velocidad de lector DVD original) y **no requiere configurar IP de PC, puerto, share ni usuario**.

### ¿Conviene copiarlo a la Memory Card o ejecutarlo desde pendrive?

- **Recomendado — Copiarlo a la Memory Card (`mc0:/BOOT/` o `mc0:/APPS/`):**
  - Carga más rápido que desde USB.
  - No deja ocupado ningún puerto USB de la PS2.
  - Te permite agregarlo al menú principal de **Free McBoot** o hacerlo iniciar automáticamente al encender la consola.
- **Para probar rápido — Ejecutarlo desde un pendrive USB (FAT32):**
  - Copiá `OPNPS2LD-PS2OPLServer.ELF` a un pendrive formateado en FAT32.
  - En la PS2 abrí **uLaunchELF** → `FileBrowser` → `mass:/` → seleccioná `OPNPS2LD-PS2OPLServer.ELF` y ejecutalo.

### Cómo conectar por UDPFS

1. En la PC, abrí **`PS2OPLServer.exe`** y presioná **INICIAR SERVIDOR** (en modo *Dual UDPFS + SMBv1* o *Solo UDPFS*).
2. Ejecutá **`OPNPS2LD-PS2OPLServer.ELF`** en tu PS2.
3. Esperá 2–3 segundos: la PS2 se conecta sola usando su IP local (`192.168.0.10` por defecto o la que ya tengas guardada en `mc0:/OPL/conf_network.cfg`) y lista tus juegos automáticamente.
4. En la consola en tiempo real de la PC verás:
   - `[UDPFS_DISCOVERY] PS2 descubierta por UDPFS (192.168.0.10) -> INFORM puerto UDP 62966.`
   - `[FILES] Listado UDPFS 'DVD' (...)`

*(Solo si tu red/router usa otra subred distinta de `192.168.0.x`, por ejemplo `192.168.1.x`, presioná `START` → `Network` dentro de OPL y cambiá únicamente la **IP de la PS2** a una de tu subred, como `192.168.1.10`, y guardá cambios.)*

---

## 3. Modo Clásico SMBv1 (con cualquier OPL estándar)

Si preferís usar una versión clásica de Open PS2 Loader ya instalada en tu Memory Card:

1. Abrí tu OPL, presioná **START** y entrá en **Network config**.
2. En **- PS2 -**:
   - **IP address type**: `Static`
   - **IP address**: `192.168.0.10` (una IP libre en la misma subred que tu PC)
   - **Mask**: `255.255.255.0`
   - **Gateway**: `192.168.0.1`
   - **DNS Server**: `192.168.0.1`
3. En **- SMB Server -** (usando los datos que muestra **PS2 OPL Server**):
   - **Address type**: `IP`
   - **Address**: la IP de tu PC (ejemplo `192.168.0.2`)
   - **Port**: `1024`
   - **Share**: `games`
   - **User**: `guest`
   - **Password**: *(dejar completamente vacío)*
4. Seleccioná **OK**.
5. Volvé a **START** → **Settings** → **ETH device start mode**: **`Auto`** → **OK** → **Save changes**.

---

## 4. Agregar `OPNPS2LD-PS2OPLServer.ELF` al menú de Free McBoot (y Auto-Boot)

> Si preferís seguirlo de forma visual, existen múltiples tutoriales en video en YouTube buscando **"agregar ELF al menú de Free McBoot Configurator"** o **"iniciar OPL automático Free McBoot"**. Acá tenés el paso a paso exacto:

### Paso previo: copiar el `.ELF` a la Memory Card

1. Copiá `OPNPS2LD-PS2OPLServer.ELF` a un pendrive USB (FAT32) y conectalo a la PS2.
2. Abrí **uLaunchELF** → `FileBrowser` → `mass:/`.
3. Marcá `OPNPS2LD-PS2OPLServer.ELF`, presioná **R1** → **Copy**.
4. Volvé atrás (`..`), entrá a `mc0:/BOOT/` (o `mc0:/APPS/`), presioná **R1** → **Paste**.
   - *(Tip: si querés un nombre más corto, podés renombrarlo a `OPL_UDPFS.ELF`.)*

### Opción A — Agregarlo como una opción más en el menú de arranque de Free McBoot

1. Desde el menú principal de Free McBoot abrí **FreeMcBoot Configurator**.
2. Elegí tu botón de confirmación (**X** o **O**).
3. Entrá en **Configure OSDSYS options...**.
4. Bajá hasta **Configure Item X:** y mové con derecha/izquierda hasta encontrar un espacio vacío (que diga nada o sin asignar), luego entrá con **X**.
5. Configurá:
   - **Name:** escribí el nombre que querés ver en el menú (por ejemplo `OPL UDPFS`).
   - **Path1:** navegá hasta `mc0:/BOOT/OPNPS2LD-PS2OPLServer.ELF`.
6. Seleccioná **Return** → **Return** hasta volver al menú principal de *FreeMcBoot Configurator*.
7. Seleccioná **Save CNF to MC0** y luego **PS2 Browser (FMCB Restart)** para ver el nuevo acceso directo en el menú.

### Opción B — Hacer que la PS2 arranque directo en OPL al encenderla (Auto-Boot)

1. Abrí **FreeMcBoot Configurator**.
2. Entrá en **Configure E1 launch keys...**.
3. Seleccioná **Auto:** y elegí `mc0:/BOOT/OPNPS2LD-PS2OPLServer.ELF`.
4. Verificá que algún botón (por ejemplo **R1:**) quede apuntando a `mc0:/BOOT/BOOT.ELF` (`uLaunchELF`) para poder entrar al gestor de archivos cuando lo necesites.
5. *(Opcional)* Volvé atrás, entrá en **Configure OSDSYS options...** y activá **Skip Sony Logo = ON** para ahorrar 2–3 segundos extra en cada arranque.
6. Volvé al menú principal del configurador y elegí **Save CNF to MC0**.

Con esto, cada vez que enciendas la PS2 sin apretar ningún botón, **entrará directo a OPL UDPFS y cargará tu lista de juegos desde la PC automáticamente**. Si alguna vez necesitás abrir `uLaunchELF`, solo mantené apretado **R1** al encender la consola.
