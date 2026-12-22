# Arquitectura Técnica — PS2 OPL Server

Documento de referencia para desarrolladores y mantenedores.

---

## Estructura del Cargo Workspace

| Crate | Responsabilidad | Dependencia de GUI |
| :--- | :--- | :--- |
| `crates/ps2opl-smb` | Servidor **SMBv1 (`NT LM 0.12`)** puro en Rust + binario CLI headless (`ps2opl-smb-cli`) | **Ninguna** (100% independiente y testeable en CI/CLI) |
| `crates/ps2opl-sys` | Gestores de sistema Windows: `network`, `firewall`, `fs_manager`, `logging`, `settings`, `opl_assistant`, `diagnostics` | **Ninguna** |
| `crates/ps2opl-gui` | Aplicación de escritorio nativa Windows (`PS2OPLServer.exe`) construida con `eframe`/`egui` | Capa UI únicamente |

---

## Detalles del Protocolo SMBv1 Implementado (`ps2opl-smb`)

Basado en MS-CIFS, `Open-PS2-Loader` (`cdvdman/smb.h`, `cdvdman/smb.c`, `mcemu/device-smb.c`), `ps2sdk/smbman` y validado byte-a-byte contra `NathanNeurotic/PS2-Servers/smbv1_server/smbserver_opl.py`.

### Parámetros críticos de compatibilidad OPL

- **Transporte**: Direct-TCP (NetBIOS session framing de 4 bytes: `0x00` + longitud 24-bit big-endian). `TCP_NODELAY = true` en todos los sockets aceptados.
- **Header SMB1 (32 bytes LE)**: `FLAGS1 = 0x80`, `FLAGS2 = 0x4001` (`KNOWS_LONG_NAMES | 32BIT_STATUS`, **sin `UNICODE` `0x8000`**).
- **`NTSTATUS`**: codificado en `ErrorClass = status & 0xFF`, `Reserved = 0`, `ErrorCode = status >> 16`. Solo se devuelven códigos con bits `8..15 == 0`.
- **`SMB_COM_NEGOTIATE (0x72)`**: exactamente **`WordCount = 17` (34 bytes)** para `NT LM 0.12`, `SecurityMode = 0x00` (share-level + guest sin challenge), `EncryptionKeyLength = 0`, `MaxBufferSize = 65535`, `Capabilities = CAP_LARGE_FILES | CAP_NT_SMBS | CAP_STATUS32 | CAP_LARGE_READX` (**`CAP_UNICODE` desactivado**).
- **`SMB_COM_READ_ANDX (0x2E)`**: offsets 64-bit (`OffsetLow | (OffsetHigh << 32)` para DVD-9), `DataOffset = 59` exacto, lectura posicional directa Win32 (`FileExt::seek_read`) sin `BufReader`, buffer reutilizable por conexión (cero carga de ISO en RAM).
- **`SMB_COM_WRITE_ANDX (0x2F)`**: escritura posicional directa (`FileExt::seek_write`) con handle compartido `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`, asegurando coherencia inmediata lectura-tras-escritura para páginas VMC de `mcemu`.
- **`SMB_COM_NT_CREATE_ANDX (0xA2)`**: implementa las 6 `CreateDisposition` (`FILE_SUPERSEDE`..`FILE_OVERWRITE_IF`), truncando inmediatamente en sobrescritura para evitar bytes residuales al reescribir CFGs más cortos.
- **`SMB_COM_TRANS2 (0x32)`**: `FIND_FIRST2` (params 10B con `SID`), `FIND_NEXT2` (params 8B sin `SID`) en nivel `0x0104` alineado a 8 bytes con lote acotado a `FIND_BATCH_MAX = 2048` bytes (buffer 4 KiB del IOP de PS2), y `QUERY_PATH_INFORMATION` (`0x0101` Basic y `0x0102` Standard).
- **`SMB_COM_TRANSACTION (0x25)`**: RAP `NetShareEnum` nivel 1 para descubrimiento de share cuando el campo Share en OPL está vacío.

### Controles de seguridad

1. **Sandbox de rutas (`ps2opl-smb/src/share.rs`)**: canonicalización con `dunce::canonicalize`, comparación por componentes (evita escapes por prefijo hermano), bloqueo de `..`, symlinks/junctions salientes, NUL, `:` (letras de unidad y *Alternate Data Streams*), nombres reservados de Windows (`CON`, `NUL`, `COM1`..`LPT9`) y puntos/espacios finales.
2. **Aislamiento de red**: bind en la IP LAN seleccionada + filtro de subred local (`lan_subnet`) + filtro opcional de IP exacta de la PS2.
3. **Privilegios mínimos**: manifiesto `asInvoker` incrustado en `PS2OPLServer.exe`. Solo se solicita elevación UAC (`ShellExecuteW("runas")`) al crear o actualizar la regla de Firewall `PS2 OPL Server SMBv1` (`profile=private`, `remoteip=localsubnet`).

---

## Pruebas automatizadas y paridad

```powershell
# Pruebas unitarias y de integración (flujo completo OPL, DVD-9 >4GB, CFG, VMC, sandbox, concurrencia)
cargo test --workspace

# Validación diferencial byte-a-byte contra smbserver_opl.py
cargo build -p ps2opl-smb --bin ps2opl-smb-cli
python scripts\compare_with_python.py
```
