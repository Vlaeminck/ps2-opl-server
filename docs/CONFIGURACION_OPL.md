# Manual de Configuración de Open PS2 Loader (OPL)

Esta configuración se hace **una sola vez** en tu PlayStation 2 y queda guardada en tu Memory Card.

---

## 1. Conexión física

1. Conectá un cable de red **Ethernet (RJ-45)** desde la parte trasera de tu PlayStation 2 hasta un puerto LAN del router.
2. Asegurate de que tu PC esté conectada al **mismo router** (Ethernet recomendado para máxima estabilidad, o Wi-Fi).

---

## 2. Configurar la red dentro de OPL

1. Encendé tu PS2 y abrí **Open PS2 Loader (OPL)**.
2. Presioná **START** para abrir el menú principal y seleccioná **Network config**.
3. En el bloque **- PS2 -**:
   - **IP address type**: `Static` (o `DHCP` si preferís que el router asigne la IP automáticamente).
   - **IP address**: una IP libre en la misma red que tu router (por ejemplo `192.168.0.10`).
   - **Mask**: `255.255.255.0`.
   - **Gateway**: la IP de tu router (por ejemplo `192.168.0.1`).
   - **DNS Server**: `192.168.0.1` (o igual al Gateway).
4. En el bloque **- SMB Server -** (usando los valores que muestra **PS2 OPL Server** en pantalla):
   - **Address type**: `IP`
   - **Address**: la IP local de tu PC (ejemplo: `192.168.0.2`).
   - **Port**: `1024`
   - **Share**: `games`
   - **User**: `guest`
   - **Password**: *(dejar completamente vacío)*
5. Seleccioná **OK** al pie de la pantalla.

---

## 3. Activar los juegos por red (ETH) y guardar

1. En el menú principal de OPL (tecla **START**), entrá en **Settings**.
2. Configurá **ETH device start mode** en **`Auto`** (o `Manual` si preferís conectar presionando X en la pestaña ETH).
3. Seleccioná **OK**.
4. Volvé al menú principal de OPL y elegí **Save changes** para guardar en tu Memory Card.

---

## 4. Conectarse y jugar

1. En tu PC, abrí **PS2 OPL Server** y presioná **INICIAR SERVIDOR**.
2. En tu PS2, entrá a la pestaña de juegos **ETH** en OPL.
3. En la consola en tiempo real de la PC verás eventos como:
   - `[SMB] Nueva conexión desde 192.168.0.10.`
   - `[SMB] Negociación SMBv1 (NT LM 0.12) completada.`
   - `[SMB] Sesión guest establecida.`
   - `[SMB] Recurso compartido 'games' conectado.`
4. Seleccioná tu juego y disfrutalo.
