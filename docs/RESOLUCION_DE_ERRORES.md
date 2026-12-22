# Guía de Resolución de Errores

Usá siempre primero el botón **DIAGNOSTICAR CONEXIÓN** en la pestaña **Diagnóstico**: realiza 11 comprobaciones reales y te indica exactamente qué falta.

---

## Error 300 en OPL ("Cannot connect to SMB server")

**Causas más frecuentes:**
1. **El servidor está detenido**: verificá que el estado arriba a la derecha diga **Escuchando** (verde).
2. **Firewall bloqueando TCP 1024**: en la tarjeta **Conexión y Red**, si Firewall figura como *Regla no configurada*, presioná **Configurar** y aceptá la ventana UAC.
3. **IP equivocada en OPL**: comprobá que el campo `Address` en OPL coincida exactamente con la **IP de la PC** mostrada en PS2 OPL Server (si tu router cambió la IP de tu PC por DHCP, actualizala en OPL).
4. **Adaptador virtual seleccionado**: verificá en el selector de red que esté elegida tu tarjeta física **Ethernet** o **Wi-Fi** y no una VPN.
5. **Perfil de red en Windows en "Público"**: la regla `PS2 OPL Server SMBv1` se crea para redes **Privadas** por seguridad. Asegurate de que tu red doméstica en Windows esté marcada como **Red privada** (*Configuración de Windows → Red e Internet → Propiedades*).

---

## Error: "Puerto 1024 ocupado" o "Reservado por Windows"

- **Si otro programa ocupa el puerto**: el diagnóstico te mostrará el **nombre del programa y PID**. Cerralo o cambiá el puerto en **Configuración** (por ejemplo a **`1111`**).
- **Si Windows reservó el puerto 1024** (frecuente cuando Hyper-V, WSL2 o Docker están instalados): cambiá el puerto en **Configuración** a **`1111`** o **`1025`**, presioná **Configurar Firewall para este puerto**, y actualizá el campo **Port** en OPL con el mismo número.

---

## OPL conecta, pero no guarda configuraciones (CFG) ni crea VMC

- Comprobá en el Panel Principal que el interruptor **Permitir escritura (CFG / VMC)** esté en **`ACTIVADO`**.
- Ejecutá **Diagnóstico** para comprobar la prueba de **Permisos de escritura** en tu carpeta de juegos (por ejemplo, evitá ubicarla dentro de `C:\Program Files`).

---

## Los juegos no aparecen en la lista de OPL

1. Verificá en la tarjeta **Biblioteca de Juegos** que aparezca la cantidad esperada de ISO DVD / CD.
2. Asegurate de que los archivos tengan extensión `.iso` o `.zso` y estén dentro de **`DVD\`** o **`CD\`** (no sueltos en la raíz de `C:\PS2SMB`).
3. Confirmá que en OPL el campo **Share** sea exactamente **`games`** (en minúsculas).

---

## El disco externo USB no se detecta o cambió de letra

- Si Windows asignó una nueva letra (por ejemplo de `E:\` a `F:\`), PS2 OPL Server mostrará un aviso rojo indicando la nueva unidad detectada.
- Presioná **Seleccionar carpeta de juegos** y elegí la carpeta en la nueva letra.

---

## Tirones en cinemáticas o lecturas lentas

- Conectá la PC al router por **cable Ethernet** en lugar de Wi-Fi si es posible.
- Evitá descargas pesadas o copias de archivos en el mismo disco mientras jugás.
- Revisá la velocidad real en la tarjeta **Conexión y Red** (una PS2 Slim con Ethernet 100 Mbps suele transferir entre 2 y 7 MB/s en carga secuencial).
