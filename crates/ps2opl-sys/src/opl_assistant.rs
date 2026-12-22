use std::net::Ipv4Addr;

#[derive(Debug, Clone)]
pub struct OplConfigView {
    pub server_ip: String,
    pub smb_port: u16,
    pub share: String,
    pub username: String,
    pub password_display: String,
    pub protocol: String,
}

impl OplConfigView {
    pub fn build(ip: Option<Ipv4Addr>, port: u16, share: &str, username: &str) -> Self {
        Self {
            server_ip: ip
                .map(|v| v.to_string())
                .unwrap_or_else(|| "Sin red detectada".to_string()),
            smb_port: port,
            share: share.to_string(),
            username: username.to_string(),
            password_display: "(vacío)".to_string(),
            protocol: "SMBv1".to_string(),
        }
    }

    pub fn full_clipboard_text(&self) -> String {
        format!(
            "=== Configuración OPL (PS2 OPL Server) ===\n\
             PS2 Server IP (PC): {}\n\
             SMB Port: {}\n\
             Share: {}\n\
             Username: {}\n\
             Password: {}\n\
             Protocolo: {}",
            self.server_ip,
            self.smb_port,
            self.share,
            self.username,
            self.password_display,
            self.protocol
        )
    }
}

#[derive(Debug, Clone)]
pub struct GuideStep {
    pub number: usize,
    pub title: &'static str,
    pub details: &'static str,
}

pub fn opl_setup_steps() -> Vec<GuideStep> {
    vec![
        GuideStep {
            number: 1,
            title: "Conectar la PS2 y la PC al mismo router",
            details: "Conectá tu PlayStation 2 al router mediante cable Ethernet. Tu PC puede estar conectada al mismo router por Ethernet (recomendado) o por Wi-Fi.",
        },
        GuideStep {
            number: 2,
            title: "Abrir la configuración de red en Open PS2 Loader",
            details: "Encendé la PS2, abrí Open PS2 Loader (OPL), presioná START para abrir el menú y entrá en 'Network config' (Configuración de red).",
        },
        GuideStep {
            number: 3,
            title: "Configurar la IP de la PS2 (una sola vez)",
            details: "En la sección PS2, elegí IP fija (por ejemplo 192.168.0.10, máscara 255.255.255.0, gateway la IP de tu router como 192.168.0.1) o DHCP si tu router la asigna automáticamente.",
        },
        GuideStep {
            number: 4,
            title: "Cargar los datos del servidor SMB de esta PC",
            details: "En la sección SMB Server de OPL elegí Address type: IP, ingresá la IP de la PC, el puerto SMB (1024 por defecto), Share 'games', User 'guest' y dejá Password vacío.",
        },
        GuideStep {
            number: 5,
            title: "Activar ETH Games y guardar cambios en OPL",
            details: "Confirmá con OK en Network config, luego en Settings activá 'ETH device start mode' en Auto (o Manual) y presioná 'Save changes' para guardar en tu Memory Card.",
        },
        GuideStep {
            number: 6,
            title: "Iniciar PS2 OPL Server y jugar",
            details: "En esta aplicación presioná INICIAR SERVIDOR. Volvé a la lista de juegos ETH en OPL: verás tus juegos DVD y CD listos para jugar, junto con guardado de CFG y VMC.",
        },
    ]
}
