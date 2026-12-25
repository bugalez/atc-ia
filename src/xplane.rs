//! Liaison avec X-Plane, de deux façons :
//! - par son protocole UDP natif (aucun plugin requis) : on s'abonne à des datarefs avec des paquets « RREF »,
//!   X-Plane renvoie ensuite les valeurs en continu sur notre port ;
//! - par le script FlyWithLua `atc_ia_liaison.lua` (3.6.2) : il lit les datarefs et échange avec ATC IA par
//!   des fichiers du dossier Output d'X-Plane. Utile quand le réseau d'X-Plane tombe en panne (Proton sous Linux).
use std::collections::VecDeque;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// (nom court, dataref X-Plane) — l'ordre donne l'index RREF.
pub const DATAREFS: &[(&str, &str)] = &[
    ("lat", "sim/flightmodel/position/latitude"),
    ("lon", "sim/flightmodel/position/longitude"),
    ("alt_ft", "sim/cockpit2/gauges/indicators/altitude_ft_pilot"),
    ("agl_m", "sim/flightmodel/position/y_agl"),
    ("hdg_true", "sim/flightmodel/position/psi"),
    ("hdg_mag", "sim/flightmodel/position/mag_psi"),
    ("ias", "sim/flightmodel/position/indicated_airspeed"),
    ("gs_ms", "sim/flightmodel/position/groundspeed"),
    ("vs_fpm", "sim/flightmodel/position/vh_ind_fpm"),
    ("on_ground", "sim/flightmodel/failures/onground_any"),
    ("com1_khz", "sim/cockpit2/radios/actuators/com1_frequency_hz_833"),
    ("xpdr", "sim/cockpit/radios/transponder_code"),
    ("park_brake", "sim/cockpit2/controls/parking_brake_ratio"),
    ("eng1_running", "sim/flightmodel/engine/ENGN_running[0]"),
    ("paused", "sim/time/paused"),
    // --- approche / instructeur
    ("nav1_hdef", "sim/cockpit2/radios/indicators/nav1_hdef_dots_pilot"),
    ("nav1_vdef", "sim/cockpit2/radios/indicators/nav1_vdef_dots_pilot"),
    ("nav1_show_h", "sim/cockpit2/radios/indicators/nav1_display_horizontal"),
    ("nav1_show_v", "sim/cockpit2/radios/indicators/nav1_display_vertical"),
    ("nav1_freq", "sim/cockpit2/radios/actuators/nav1_frequency_hz"),
    ("nav1_crs", "sim/cockpit2/radios/actuators/nav1_obs_deg_mag_pilot"),
    ("flaps", "sim/cockpit2/controls/flap_handle_deploy_ratio"),
    ("gear_down", "sim/cockpit2/controls/gear_handle_down"),
    ("speedbrake", "sim/cockpit2/controls/speedbrake_ratio"),
    ("ap_on", "sim/cockpit2/autopilot/servos_on"),
    ("at_on", "sim/cockpit2/autopilot/autothrottle_on"),
    ("appr_status", "sim/cockpit2/autopilot/approach_status"),
    ("gs_status", "sim/cockpit2/autopilot/glideslope_status"),
    ("throttle", "sim/cockpit2/engine/actuators/throttle_ratio_all"),
    ("wind_dir_mag", "sim/cockpit2/gauges/indicators/wind_heading_deg_mag"),
    ("wind_kt", "sim/cockpit2/gauges/indicators/wind_speed_kts"),
    ("pitch", "sim/flightmodel/position/theta"),
    ("bank", "sim/flightmodel/position/phi"),
    ("gforce", "sim/flightmodel2/misc/gforce_normal"),
    // --- copilote : relecture de ce qu'il règle
    ("ap_alt_dial", "sim/cockpit2/autopilot/altitude_dial_ft"),
    ("ap_hdg_dial", "sim/cockpit2/autopilot/heading_dial_deg_mag_pilot"),
    ("ap_spd_dial", "sim/cockpit2/autopilot/airspeed_dial_kts_mach"),
    ("lt_landing", "sim/cockpit2/switches/landing_lights_on"),
    ("lt_taxi", "sim/cockpit2/switches/taxi_light_on"),
    ("lt_beacon", "sim/cockpit2/switches/beacon_on"),
    ("lt_strobe", "sim/cockpit2/switches/strobe_lights_on"),
    // --- check-lists : vérifications
    ("xpdr_mode", "sim/cockpit2/radios/actuators/transponder_mode"),
    ("baro_inhg", "sim/cockpit2/gauges/actuators/barometer_setting_in_hg_pilot"),
    ("qnh_inhg", "sim/weather/barometer_sealevel_inhg"),
    ("autobrake", "sim/cockpit2/switches/auto_brake_level"),
    ("fuel_kg", "sim/flightmodel/weight/m_fuel_total"),
    // train avant par rapport au centre de gravité (négatif = devant) : le poste de parking marque la roue avant
    ("nose_gear_z", "sim/aircraft/parts/acf_gear_znodef[0]"),
    // --- rejeu, modes verticaux du PA, station captée par NAV1 (surveillance de l'ILS)
    ("replay", "sim/time/is_in_replay"),
    ("alt_hold_status", "sim/cockpit2/autopilot/altitude_hold_status"),
    ("vs_status", "sim/cockpit2/autopilot/vvi_status"),
    ("flch_status", "sim/cockpit2/autopilot/speed_status"),
    ("vnav_status", "sim/cockpit2/autopilot/fms_vnav"),
    ("nav1_dme_nm", "sim/cockpit2/radios/indicators/nav1_dme_distance_nm"),
    ("nav1_rel_brg", "sim/cockpit2/radios/indicators/nav1_relative_bearing_deg"),
    ("nav1_id0", "sim/cockpit2/radios/indicators/nav1_nav_id[0]"),
    ("nav1_id1", "sim/cockpit2/radios/indicators/nav1_nav_id[1]"),
    ("nav1_id2", "sim/cockpit2/radios/indicators/nav1_nav_id[2]"),
    ("nav1_id3", "sim/cockpit2/radios/indicators/nav1_nav_id[3]"),
    ("nav1_id4", "sim/cockpit2/radios/indicators/nav1_nav_id[4]"),
    // --- 3.6.8 : COM2 (ATIS écouté sans quitter le contrôle) et les trois phares d'atterrissage du 787
    ("com2_khz", "sim/cockpit2/radios/actuators/com2_frequency_hz_833"),
    ("lt_land0", "sim/cockpit2/switches/landing_lights_switch[0]"),
    ("lt_land1", "sim/cockpit2/switches/landing_lights_switch[1]"),
    ("lt_land2", "sim/cockpit2/switches/landing_lights_switch[2]"),
    // --- 3.6.9 : relief sondé par le script FlyWithLua (valeurs calculées, pas des datarefs d'X-Plane)
    ("relief_ok", "atcia/relief_ok"),
    ("relief_max_ft", "atcia/relief_max_ft"),
    ("relief_ahead_ft", "atcia/relief_ahead_ft"),
    // TerrainRadar de DrGluck, s'il est installé (sinon 0)
    ("tr_state", "drgluck/terrain_radar/gpws/terrain_prediction/state"),
    ("tr_visible", "drgluck/terrain_radar/display1/visible"),
    ("tr_high_ft", "drgluck/terrain_radar/display1/high_elevation_altitude"),
];

/// Indicatif de la station captée par NAV1 (« IGPE »), si X-Plane le transmet.
pub fn nav1_ident(r: &Raw) -> Option<String> {
    let s: String = (0..5).map(|i| r.g(&format!("nav1_id{i}")) as u32)
        .take_while(|&c| c > 0).filter_map(char::from_u32).filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    (!s.is_empty()).then_some(s)
}

/// Les premières valeurs sont indispensables ; les suivantes (instructeur, copilote) valent 0 si
/// X-Plane ne les envoie pas (dataref absente d'une version ou d'un avion).
const ESSENTIAL: usize = 15;

/// Valeurs brutes reçues de X-Plane.
#[derive(Clone, Debug, Default)]
pub struct Raw {
    pub lat: f64,
    pub lon: f64,
    pub alt_ft: f64,
    pub agl_m: f64,
    pub hdg_true: f64,
    pub hdg_mag: f64,
    pub ias: f64,
    pub gs_ms: f64,
    pub vs_fpm: f64,
    pub on_ground: f64,
    pub com1_khz: f64,
    pub xpdr: f64,
    pub park_brake: f64,
    pub eng1_running: f64,
    pub paused: f64,
    /// toutes les valeurs par nom court (y compris celles ci-dessus)
    pub all: std::collections::HashMap<&'static str, f64>,
}

impl Raw {
    pub(crate) fn from_values(v: &[f64]) -> Raw {
        Raw {
            lat: v[0], lon: v[1], alt_ft: v[2], agl_m: v[3], hdg_true: v[4], hdg_mag: v[5],
            ias: v[6], gs_ms: v[7], vs_fpm: v[8], on_ground: v[9], com1_khz: v[10], xpdr: v[11],
            park_brake: v[12], eng1_running: v[13], paused: v[14],
            all: DATAREFS.iter().zip(v).map(|((n, _), x)| (*n, *x)).collect(),
        }
    }

    /// Valeur par nom court (0 si inconnue).
    pub fn g(&self, name: &str) -> f64 {
        self.all.get(name).copied().unwrap_or(0.0)
    }
}

struct Shared {
    values: Vec<Option<f64>>,
    last_rx: Option<Instant>,
    /// arrêt demandé : le fil de réception se désabonne et s'arrête
    stopped: bool,
}

/// Script FlyWithLua de la liaison par fichiers (installé dans X-Plane par ATC IA).
pub const LINK_SCRIPT: &str = include_str!("../xplane/atc_ia_liaison.lua");
pub const LINK_SCRIPT_NAME: &str = "atc_ia_liaison.lua";
pub const SUB_FILE: &str = "atc_ia_abonnement.txt";
pub const DATA_FILE: &str = "atc_ia_donnees.txt";
pub const ORDERS_FILE: &str = "atc_ia_ordres.txt";
/// ordres gardés dans le fichier (le script exécute ceux qu'il n'a pas encore vus)
const ORDERS_KEPT: usize = 60;

/// Comment ATC IA parle à X-Plane.
enum Link {
    /// protocole UDP natif d'X-Plane (port 49000)
    Udp { sock: UdpSocket, addr: SocketAddr },
    /// fichiers échangés avec le script FlyWithLua `atc_ia_liaison.lua` (dossier Output d'X-Plane)
    Lua(Arc<LuaLink>),
}

struct LuaLink {
    dir: PathBuf,
    /// numéro d'abonnement : le script ne renvoie que les valeurs demandées par cette session
    sub_id: u64,
    orders: Mutex<Orders>,
}

struct Orders {
    next: u64,
    lines: VecDeque<String>,
}

impl LuaLink {
    fn sub_path(&self) -> PathBuf { self.dir.join(SUB_FILE) }
    fn data_path(&self) -> PathBuf { self.dir.join(DATA_FILE) }
    fn orders_path(&self) -> PathBuf { self.dir.join(ORDERS_FILE) }

    fn write_sub(&self) {
        let mut out = format!("A|{}\n", self.sub_id);
        for (i, (_, path)) in DATAREFS.iter().enumerate() { out += &format!("D|{i}|{path}\n"); }
        out += "Z\n";
        write_atomic(&self.sub_path(), &out);
    }

    /// Fin de session : le script arrête d'écrire (seulement si l'abonnement est encore le nôtre).
    fn unsubscribe(&self) {
        let p = self.sub_path();
        if std::fs::read_to_string(&p).is_ok_and(|t| t.starts_with(&format!("A|{}\n", self.sub_id))) {
            let _ = std::fs::remove_file(p);
        }
    }

    fn push(&self, order: String) {
        let mut o = self.orders.lock().unwrap();
        o.next += 1;
        let line = format!("O|{}|{order}", o.next);
        o.lines.push_back(line);
        while o.lines.len() > ORDERS_KEPT { o.lines.pop_front(); }
        let mut out = String::new();
        for l in &o.lines { out += l; out.push('\n'); }
        out += "Z\n";
        write_atomic(&self.orders_path(), &out);
    }
}

/// Écriture puis renommage : le script ne lit jamais un fichier à moitié écrit.
fn write_atomic(path: &Path, text: &str) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() { let _ = std::fs::rename(&tmp, path); }
}

/// Lit le fichier de données du script : (numéro, valeurs) s'il est complet et répond à notre abonnement.
pub fn parse_data(text: &str, sub_id: u64) -> Option<(u64, Vec<f64>)> {
    if !text.lines().any(|l| l.trim() == "Z") { return None; }
    let mut lines = text.lines();
    let head = lines.next()?.strip_prefix("N|")?;
    let (seq, id) = head.split_once('|')?;
    if id.trim().parse::<u64>().ok()? != sub_id { return None; }
    let vals = lines.find_map(|l| l.strip_prefix("V|"))?;
    let v: Vec<f64> = vals.split('|').map(|x| x.trim().parse::<f64>().unwrap_or(0.0))
        .map(|x| if x.is_finite() { x } else { 0.0 }).collect();
    Some((seq.trim().parse().ok()?, v))
}

/// Mode de liaison choisi dans la configuration : « udp », « flywithlua » ou « auto »
/// (auto : FlyWithLua sous Linux, où le réseau d'X-Plane lancé par Proton tombe en panne ; UDP ailleurs).
pub fn link_mode(setting: &str) -> &'static str {
    match setting.trim().to_lowercase().as_str() {
        "udp" | "reseau" | "réseau" => "udp",
        "flywithlua" | "lua" | "fichiers" => "flywithlua",
        _ => if cfg!(target_os = "linux") { "flywithlua" } else { "udp" },
    }
}

/// Installe ou met à jour le script de liaison dans FlyWithLua. `Ok(true)` : fichier écrit (nouveau ou changé),
/// il faut recharger les scripts dans X-Plane ; `Ok(false)` : déjà à jour.
pub fn install_link_script(xplane_path: &str) -> Result<bool, String> {
    let dir = Path::new(xplane_path).join("Resources").join("plugins").join("FlyWithLua").join("Scripts");
    if !dir.is_dir() {
        return Err("FlyWithLua n'est pas installé dans X-Plane (dossier Resources/plugins/FlyWithLua/Scripts introuvable)".into());
    }
    let p = dir.join(LINK_SCRIPT_NAME);
    if std::fs::read_to_string(&p).is_ok_and(|t| t == LINK_SCRIPT) { return Ok(false); }
    std::fs::write(&p, LINK_SCRIPT).map_err(|e| format!("écriture de {} impossible : {e}", p.display()))?;
    Ok(true)
}

pub struct XPlane {
    link: Link,
    shared: Arc<Mutex<Shared>>,
    rate_hz: i32,
}

pub fn rref_packet(freq: i32, idx: i32, path: &str) -> Vec<u8> {
    let mut p = Vec::with_capacity(413);
    p.extend_from_slice(b"RREF\0");
    p.extend_from_slice(&freq.to_le_bytes());
    p.extend_from_slice(&idx.to_le_bytes());
    let mut name = [0u8; 400];
    let b = path.as_bytes();
    name[..b.len().min(399)].copy_from_slice(&b[..b.len().min(399)]);
    p.extend_from_slice(&name);
    p
}

impl Drop for XPlane {
    fn drop(&mut self) {
        self.shared.lock().unwrap().stopped = true;
    }
}

fn new_shared() -> Arc<Mutex<Shared>> {
    Arc::new(Mutex::new(Shared { values: vec![None; DATAREFS.len()], last_rx: None, stopped: false }))
}

impl XPlane {
    /// Liaison UDP (protocole natif d'X-Plane).
    pub fn new(host: &str, port: u16) -> std::io::Result<XPlane> {
        let addr = (host, port).to_socket_addrs()?.next()
            .ok_or_else(|| std::io::Error::other("adresse X-Plane invalide"))?;
        let sock = UdpSocket::bind("0.0.0.0:0")?;
        sock.set_read_timeout(Some(Duration::from_millis(500)))?;
        Ok(XPlane { link: Link::Udp { sock, addr }, rate_hz: 5, shared: new_shared() })
    }

    /// Liaison par le script FlyWithLua : fichiers dans `<X-Plane>/Output`.
    pub fn new_lua(xplane_path: &str) -> std::io::Result<XPlane> {
        let dir = Path::new(xplane_path).join("Output");
        if !dir.is_dir() {
            return Err(std::io::Error::other(format!("dossier {} introuvable (vérifie le dossier X-Plane)", dir.display())));
        }
        // numéros tirés de l'horloge : toujours plus grands que ceux d'une session précédente
        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(1);
        let link = LuaLink { dir, sub_id: now_ms, orders: Mutex::new(Orders { next: now_ms, lines: VecDeque::new() }) };
        Ok(XPlane { link: Link::Lua(Arc::new(link)), rate_hz: 10, shared: new_shared() })
    }

    /// « udp » ou « flywithlua »
    pub fn mode(&self) -> &'static str {
        match self.link { Link::Udp { .. } => "udp", Link::Lua(_) => "flywithlua" }
    }

    fn subscribe(sock: &UdpSocket, addr: SocketAddr, freq: i32) {
        for (i, (_, path)) in DATAREFS.iter().enumerate() {
            let _ = sock.send_to(&rref_packet(freq, i as i32, path), addr);
        }
    }

    /// Lance le fil de réception (et le réabonnement tant que X-Plane ne répond pas).
    pub fn start(&self) -> std::io::Result<()> {
        match &self.link {
            Link::Udp { sock, addr } => self.start_udp(sock.try_clone()?, *addr),
            Link::Lua(l) => { self.start_lua(l.clone()); Ok(()) }
        }
    }

    fn start_udp(&self, sock: UdpSocket, addr: SocketAddr) -> std::io::Result<()> {
        let (shared, rate) = (self.shared.clone(), self.rate_hz);
        Self::subscribe(&sock, addr, rate);
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut last_sub = Instant::now();
            loop {
                if shared.lock().unwrap().stopped {
                    // session terminée (changement de configuration) : plus de réabonnement concurrent
                    Self::subscribe(&sock, addr, 0);
                    break;
                }
                let stale = shared.lock().unwrap().last_rx.is_none_or(|t| t.elapsed() > Duration::from_secs(3));
                if stale && last_sub.elapsed() > Duration::from_secs(3) {
                    Self::subscribe(&sock, addr, rate);
                    last_sub = Instant::now();
                }
                let n = match sock.recv_from(&mut buf) {
                    Ok((n, from)) if from.ip() == addr.ip() => n, // ignore les paquets d'autres machines
                    _ => continue,
                };
                if n < 5 || &buf[..4] != b"RREF" {
                    continue;
                }
                let payload = &buf[5..n];
                let mut sh = shared.lock().unwrap();
                for rec in payload.chunks_exact(8) {
                    let idx = i32::from_le_bytes(rec[0..4].try_into().unwrap());
                    let val = f32::from_le_bytes(rec[4..8].try_into().unwrap());
                    if idx >= 0 && (idx as usize) < DATAREFS.len() {
                        sh.values[idx as usize] = Some(val as f64);
                    }
                }
                sh.last_rx = Some(Instant::now());
            }
        });
        Ok(())
    }

    fn start_lua(&self, link: Arc<LuaLink>) {
        link.write_sub();
        let shared = self.shared.clone();
        thread::spawn(move || {
            let mut last_seq: Option<u64> = None;
            let mut last_sub = Instant::now();
            loop {
                if shared.lock().unwrap().stopped {
                    link.unsubscribe();
                    break;
                }
                // abonnement effacé (dossier nettoyé) : on le réécrit
                if last_sub.elapsed() > Duration::from_secs(3) {
                    if !link.sub_path().is_file() { link.write_sub(); }
                    last_sub = Instant::now();
                }
                if let Some((seq, v)) = std::fs::read_to_string(link.data_path()).ok().and_then(|t| parse_data(&t, link.sub_id)) {
                    if last_seq != Some(seq) {
                        last_seq = Some(seq);
                        let mut sh = shared.lock().unwrap();
                        for (i, x) in v.into_iter().enumerate().take(DATAREFS.len()) { sh.values[i] = Some(x); }
                        sh.last_rx = Some(Instant::now());
                    }
                }
                thread::sleep(Duration::from_millis(100));
            }
        });
    }

    pub fn stop(&self) {
        self.shared.lock().unwrap().stopped = true;
        match &self.link {
            Link::Udp { sock, addr } => Self::subscribe(sock, *addr, 0),
            Link::Lua(l) => l.unsubscribe(),
        }
    }

    pub fn connected(&self) -> bool {
        self.shared.lock().unwrap().last_rx.is_some_and(|t| t.elapsed() < Duration::from_secs(3))
    }

    pub fn snapshot(&self) -> Option<Raw> {
        let sh = self.shared.lock().unwrap();
        let v: Option<Vec<f64>> = sh.values.iter().enumerate()
            .map(|(i, x)| x.or(if i >= ESSENTIAL { Some(0.0) } else { None })).collect();
        v.map(|v| Raw::from_values(&v))
    }

    /// Déclenche une commande X-Plane (ex. « sim/flight_controls/landing_gear_up »), comme un bouton du cockpit.
    pub fn command(&self, path: &str) {
        match &self.link {
            Link::Udp { sock, addr } => {
                let mut p = Vec::with_capacity(path.len() + 6);
                p.extend_from_slice(b"CMND\0");
                p.extend_from_slice(path.as_bytes());
                p.push(0);
                let _ = sock.send_to(&p, *addr);
            }
            Link::Lua(l) => l.push(format!("C|{}", path.trim())),
        }
    }

    /// Écrit une valeur de dataref (ex. régler COM1).
    pub fn set_dataref(&self, path: &str, value: f32) {
        match &self.link {
            Link::Udp { sock, addr } => {
                let mut p = Vec::with_capacity(509);
                p.extend_from_slice(b"DREF\0");
                p.extend_from_slice(&value.to_le_bytes());
                let mut name = [0u8; 500];
                let b = path.as_bytes();
                name[..b.len().min(499)].copy_from_slice(&b[..b.len().min(499)]);
                p.extend_from_slice(&name);
                let _ = sock.send_to(&p, *addr);
            }
            Link::Lua(l) => l.push(format!("S|{}|{}", path.trim(), value)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_xplane(tag: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("atcia-liaison-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Output")).unwrap();
        base
    }

    #[test]
    fn fichier_de_donnees() {
        assert_eq!(parse_data("N|7|42\nV|1.5|2|nan|x\nZ\n", 42), Some((7, vec![1.5, 2.0, 0.0, 0.0])));
        assert_eq!(parse_data("N|7|41\nV|1\nZ\n", 42), None, "autre abonnement");
        assert_eq!(parse_data("N|7|42\nV|1|2", 42), None, "fichier en cours d'écriture");
        assert_eq!(link_mode("UDP"), "udp");
        assert_eq!(link_mode("flywithlua"), "flywithlua");
        assert_eq!(link_mode("auto"), if cfg!(target_os = "linux") { "flywithlua" } else { "udp" });
    }

    #[test]
    fn liaison_par_fichiers() {
        let base = temp_xplane("rust");
        let xp = XPlane::new_lua(&base.to_string_lossy()).unwrap();
        xp.start().unwrap();
        let out = base.join("Output");
        let sub = std::fs::read_to_string(out.join(SUB_FILE)).unwrap();
        assert!(sub.contains("D|0|sim/flightmodel/position/latitude") && sub.ends_with("Z\n"));
        let id: u64 = sub.lines().next().unwrap()[2..].parse().unwrap();
        // le « script » répond
        let vals: Vec<String> = (0..DATAREFS.len()).map(|i| format!("{}", i as f64 + 0.5)).collect();
        std::fs::write(out.join(DATA_FILE), format!("N|1|{id}\nV|{}\nZ\n", vals.join("|"))).unwrap();
        std::thread::sleep(Duration::from_millis(350));
        assert!(xp.connected());
        let r = xp.snapshot().unwrap();
        assert_eq!((r.lat, r.lon, r.paused), (0.5, 1.5, 14.5));
        xp.command("sim/lights/beacon_lights_on");
        xp.set_dataref("sim/cockpit2/radios/actuators/com1_frequency_hz_833", 121900.0);
        let o = std::fs::read_to_string(out.join(ORDERS_FILE)).unwrap();
        let lines: Vec<&str> = o.lines().collect();
        assert!(lines[0].starts_with("O|") && lines[0].ends_with("|C|sim/lights/beacon_lights_on"));
        assert!(lines[1].ends_with("|S|sim/cockpit2/radios/actuators/com1_frequency_hz_833|121900") && lines[2] == "Z");
        xp.stop();
        assert!(!out.join(SUB_FILE).exists(), "abonnement retiré à l'arrêt");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// De bout en bout avec le vrai script Lua et un faux FlyWithLua (si lua5.1 est installé).
    #[test]
    fn liaison_avec_le_script_lua() {
        let lua = ["lua5.1", "lua"].into_iter().find(|l| std::process::Command::new(l).arg("-v").output().is_ok());
        let Some(lua) = lua else { eprintln!("lua5.1 absent : test du script ignoré"); return };
        let base = temp_xplane("lua");
        let script = base.join(LINK_SCRIPT_NAME);
        std::fs::write(&script, LINK_SCRIPT).unwrap();
        let xp = XPlane::new_lua(&base.to_string_lossy()).unwrap();
        xp.start().unwrap();
        let mut child = std::process::Command::new(lua)
            .args([concat!(env!("CARGO_MANIFEST_DIR"), "/tests/lua/faux_flywithlua.lua")])
            .arg(&base).arg(&script).arg("3")
            // texte rendu « à partir de i » (cas réel : « IP » lu pour « IGPE » en 3.6.5)
            .env("FAUX_FWL_SUFFIXE", "1")
            .stderr(std::process::Stdio::null()).spawn().unwrap();
        // laisse le script démarrer, puis envoie des ordres
        let t0 = Instant::now();
        while !xp.connected() && t0.elapsed() < Duration::from_secs(3) { std::thread::sleep(Duration::from_millis(50)); }
        assert!(xp.connected(), "le script n'a pas répondu");
        let r = xp.snapshot().unwrap();
        assert!((r.lat - 33.9425123).abs() < 1e-7 && (r.lon + 118.4080567).abs() < 1e-7, "position {} {}", r.lat, r.lon);
        assert_eq!((r.com1_khz, r.eng1_running), (121650.0, 1.0));
        assert_eq!(nav1_ident(&r).as_deref(), Some("ILAX"));
        xp.command("sim/lights/beacon_lights_on");
        xp.set_dataref("sim/cockpit2/radios/actuators/com1_frequency_hz_833", 124050.0);
        xp.set_dataref("sim/inexistante/valeur", 1.0);
        std::thread::sleep(Duration::from_millis(600));
        let r = xp.snapshot().unwrap();
        assert_eq!(r.com1_khz, 124050.0, "COM1 réglé par le script");
        let _ = child.wait();
        let done = std::fs::read_to_string(base.join("Output/faux_commandes.txt")).unwrap();
        assert_eq!(done.lines().filter(|l| *l == "sim/lights/beacon_lights_on").count(), 1, "commande exécutée une seule fois : {done}");
        xp.stop();
        let _ = std::fs::remove_dir_all(&base);
    }
}
