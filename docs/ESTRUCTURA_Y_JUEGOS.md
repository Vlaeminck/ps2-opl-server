# Estructura de Carpetas, Juegos, VMC y Backups

## Estructura estándar de carpetas

Por defecto, **PS2 OPL Server** crea y utiliza `C:\PS2SMB`, aunque podés moverla a cualquier disco interno, SSD/HDD externo USB o pendrive usando el botón **Seleccionar carpeta de juegos**.

```text
C:\PS2SMB\
├── DVD\    ← Juegos de PS2 en formato DVD (.iso / .zso)
├── CD\     ← Juegos de PS2 originalmente en CD (.iso / .zso)
├── VMC\    ← Virtual Memory Cards (.bin creadas por OPL)
├── CFG\    ← Configuraciones individuales de cada juego (.cfg)
└── ART\    ← Carátulas, fondos e íconos para OPL
```

> **Importante:** PS2 OPL Server **nunca elimina ni modifica** tus archivos ISO existentes ni sobrescribe partidas o configuraciones por su cuenta.

---

## Cómo agregar juegos

1. Hacé clic en **Abrir carpeta de juegos** en la pantalla principal.
2. Copiá tus juegos `.iso` (o `.zso`):
   - Juegos mayores a 700 MB (DVD): dentro de **`DVD\`**.
   - Juegos de CD (menores a 700 MB originalmente en CD azul): dentro de **`CD\`**.
3. Recomendación de nombres: evitá caracteres especiales o nombres excesivamente largos (por ejemplo `God_of_War.iso` o `SLUS_200.62.Juego.iso`).
4. Presioná **Actualizar** en la tarjeta de Biblioteca para ver el conteo actualizado.

---

## Uso de Discos Externos USB

- Podés elegir cualquier unidad externa (`D:\PS2SMB`, `E:\JuegosPS2`, etc.).
- El programa recuerda el identificador del volumen (número de serie).
- Si desconectás el disco o Windows le asigna otra letra al reconectarlo, la aplicación te avisará automáticamente para que selecciones nuevamente la carpeta sin crear directorios falsos.

---

## Guía de Virtual Memory Cards (VMC)

Las **VMC** permiten guardar tus partidas de PS2 directamente en tu computadora en lugar de llenar la Memory Card física:

1. Verificá que el interruptor **Permitir escritura (CFG / VMC)** esté en **`ACTIVADO`** (valor predeterminado).
2. En OPL, resaltá un juego y presioná **Triángulo (△)** para abrir *Game Settings*.
3. Seleccioná **Configure VMC** → **VMC Slot 1** → elegí un nombre (por ejemplo `generic_0`) y el tamaño (8 MB recomendado para máxima compatibilidad).
4. Seleccioná **Create** (OPL creará el archivo `.bin` dentro de `VMC\` en tu PC).
5. Guardá la configuración del juego (**Save Changes** → OPL creará el archivo `.cfg` en `CFG\`).

---

## Cómo hacer backups de tus partidas y configuraciones

Para resguardar todas tus partidas y ajustes de OPL:

1. Detené el servidor o asegurate de que la PS2 no esté guardando una partida.
2. Hacé clic en **Abrir carpeta de juegos**.
3. Copiá las carpetas **`VMC\`** y **`CFG\`** a otro disco, pendrive o servicio en la nube.
4. Para guardar también los ajustes de la aplicación, abrí **Configuración → Abrir carpeta de configuración y logs** y copiá `config.toml`.
