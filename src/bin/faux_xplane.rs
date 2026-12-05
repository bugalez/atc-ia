//! Faux X-Plane pour tester le contrôleur et l'instructeur sans lancer le simulateur.
//!
//! Scénario « depart » (par défaut) : parking, roulage, décollage SANS attendre
//! (pour tester les alertes), montée puis palier à 6000 ft.
//! Scénario « approche » : finale ILS depuis 10 NM, trop à droite à 1000 ft,
//! stabilisée à 500 ft, arrondi et toucher.
//!
//!   faux-xplane --lat 49.0 --lon 2.52 --hdg 270 --elev 392 --com1 121.800 --vitesse 2
//!   faux-xplane --scenario approche --lat 49.0 --lon 2.52 --hdg 270 --elev 392
//!   (lat/lon = seuil de la piste, hdg = QFU vrai)
use std::collections::BTreeMap;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

const R: f64 = 6_371_000.0;

fn arg(args: &[String], name: &str, def: f64) -> f64 {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok()).unwrap_or(def)
}

fn moved(lat: f64, lon: f64, hdg: f64, d: f64) -> (f64, f64) {
    let h = hdg.to_radians();
    (lat + (d * h.cos() / R).to_degrees(), lon + (d * h.sin() / (R * lat.to_radians().cos())).to_degrees())
}

#[derive(Default)]
struct Ac {
    lat: f64, lon: f64, alt: f64, elev: f64, gs_kt: f64, ias: f64, hdg: f64, vs: f64, com1: f64,
    park: f64, gear: f64, flaps: f64, at: f64, hdef: f64, vdef: f64, nav_ok: f64, nav1: f64, g: f64,
    pitch: f64, throttle: f64,
    /// autres datarefs écrites (copilote) : relues telles quelles
    extra: std::collections::HashMap<String, f64>,
}

impl Ac {
    fn value(&self, p: &str) -> f64 {
        match p {
            "sim/flightmodel/position/latitude" => self.lat,
            "sim/flightmodel/position/longitude" => self.lon,
            "sim/cockpit2/gauges/indicators/altitude_ft_pilot" => self.alt,
            "sim/flightmodel/position/y_agl" => (self.alt - self.elev) / 3.28084,
            "sim/flightmodel/position/psi" | "sim/flightmodel/position/mag_psi" => self.hdg.rem_euclid(360.0),
            "sim/flightmodel/position/indicated_airspeed" => self.ias,
            "sim/flightmodel/position/groundspeed" => self.gs_kt * 0.514444,
            "sim/flightmodel/position/vh_ind_fpm" => self.vs,
            "sim/flightmodel/failures/onground_any" => (self.alt < self.elev + 1.0) as i32 as f64,
            "sim/cockpit2/radios/actuators/com1_frequency_hz_833" => self.com1,
            "sim/cockpit/radios/transponder_code" => 2000.0,
            "sim/cockpit2/controls/parking_brake_ratio" => self.park,
            "sim/flightmodel/engine/ENGN_running[0]" => 1.0,
            "sim/cockpit2/controls/gear_handle_down" => self.gear,
            "sim/cockpit2/controls/flap_handle_deploy_ratio" => self.flaps,
            "sim/cockpit2/autopilot/autothrottle_on" => self.at,
            "sim/cockpit2/radios/indicators/nav1_hdef_dots_pilot" => self.hdef,
            "sim/cockpit2/radios/indicators/nav1_vdef_dots_pilot" => self.vdef,
            "sim/cockpit2/radios/indicators/nav1_display_horizontal"
            | "sim/cockpit2/radios/indicators/nav1_display_vertical" => self.nav_ok,
            "sim/cockpit2/radios/actuators/nav1_frequency_hz" => self.nav1,
            "sim/cockpit2/gauges/indicators/wind_speed_kts" => 8.0,
            "sim/cockpit2/gauges/indicators/wind_heading_deg_mag" => 300.0,
            "sim/flightmodel2/misc/gforce_normal" => self.g,
            "sim/flightmodel/position/theta" => self.pitch,
            "sim/cockpit2/engine/actuators/throttle_ratio_all" => self.throttle,
            _ => self.extra.get(p).copied().unwrap_or(0.0),
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let approach = a.iter().any(|x| x == "approche");
    // « --scenario sol » : l'avion reste au parking (tests du copilote)
    let parked = a.iter().any(|x| x == "sol");
    let (thr_lat, thr_lon, rwy_hdg) = (arg(&a, "--lat", 49.0), arg(&a, "--lon", 2.52), arg(&a, "--hdg", 270.0));
    let elev = arg(&a, "--elev", 392.0);
    let speed = arg(&a, "--vitesse", 1.0);
    let sock = UdpSocket::bind("127.0.0.1:49000").expect("port 49000 occupé (X-Plane déjà lancé ?)");
    sock.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    println!("Faux X-Plane prêt sur 127.0.0.1:49000 (scénario {}, x{speed})", if approach { "approche" } else { "départ" });

    let mut ac = Ac { elev, alt: elev, com1: arg(&a, "--com1", 121.8) * 1000.0, g: 1.0, ..Default::default() };
    // départ : 150 m à gauche du seuil
    (ac.lat, ac.lon) = moved(thr_lat, thr_lon, rwy_hdg - 90.0, 150.0);
    ac.hdg = rwy_hdg - 90.0;
    let mut dist = 18_520.0f64; // approche : distance au seuil (m)
    let mut touched = false;
    if approach {
        ac.gear = 1.0; ac.flaps = 1.0; ac.at = 1.0; ac.nav_ok = 1.0; ac.nav1 = 11055.0; ac.hdg = rwy_hdg;
        ac.alt = elev + 50.0 + dist * 3.28084 * 3.0f64.to_radians().tan() + 300.0;
    }

    let mut subs: BTreeMap<i32, (String, SocketAddr)> = BTreeMap::new();
    let start = Instant::now();
    let mut last = Instant::now();
    let mut last_send = Instant::now();
    let mut buf = [0u8; 2048];
    let mut phase_shown = String::new();
    loop {
        if let Ok((n, from)) = sock.recv_from(&mut buf) {
            if n >= 413 && &buf[..4] == b"RREF" {
                let freq = i32::from_le_bytes(buf[5..9].try_into().unwrap());
                let idx = i32::from_le_bytes(buf[9..13].try_into().unwrap());
                let path = String::from_utf8_lossy(&buf[13..413]).trim_end_matches('\0').to_string();
                if freq > 0 { subs.insert(idx, (path, from)); } else { subs.remove(&idx); }
            } else if n >= 509 && &buf[..4] == b"DREF" {
                let v = f32::from_le_bytes(buf[5..9].try_into().unwrap()) as f64;
                let path = String::from_utf8_lossy(&buf[9..509]).trim_end_matches('\0').to_string();
                match path.as_str() {
                    p if p.ends_with("com1_frequency_hz_833") => { ac.com1 = v; println!("COM1 réglé sur {:.3}", v / 1000.0); }
                    "sim/cockpit2/radios/actuators/nav1_frequency_hz" => ac.nav1 = v,
                    "sim/cockpit2/controls/parking_brake_ratio" => ac.park = v,
                    p => { println!("DREF {p} = {v}"); ac.extra.insert(p.to_string(), v); }
                }
            } else if n > 5 && &buf[..5] == b"CMND\0" {
                // commandes : train, volets, feux (le faux avion « Magknight » ignore les strobes, pour tester le ✗)
                let cmd = String::from_utf8_lossy(&buf[5..n]).trim_end_matches('\0').to_string();
                println!("CMND {cmd}");
                let sw = |ac: &mut Ac, k: &str, v: f64| { ac.extra.insert(format!("sim/cockpit2/switches/{k}"), v); };
                match cmd.as_str() {
                    "sim/flight_controls/landing_gear_down" => ac.gear = 1.0,
                    "sim/flight_controls/landing_gear_up" => ac.gear = 0.0,
                    "sim/flight_controls/flaps_down" => ac.flaps = (ac.flaps + 0.25).min(1.0),
                    "sim/flight_controls/flaps_up" => ac.flaps = (ac.flaps - 0.25).max(0.0),
                    "sim/lights/landing_lights_on" => sw(&mut ac, "landing_lights_on", 1.0),
                    "sim/lights/landing_lights_off" => sw(&mut ac, "landing_lights_on", 0.0),
                    "sim/lights/taxi_lights_on" => sw(&mut ac, "taxi_light_on", 1.0),
                    "sim/lights/taxi_lights_off" => sw(&mut ac, "taxi_light_on", 0.0),
                    "sim/lights/beacon_lights_on" => sw(&mut ac, "beacon_on", 1.0),
                    "sim/lights/beacon_lights_off" => sw(&mut ac, "beacon_on", 0.0),
                    _ => {}
                }
            }
        }
        let dt = last.elapsed().as_secs_f64() * speed;
        last = Instant::now();
        let t = start.elapsed().as_secs_f64() * speed;

        let phase = if parked { "au parking" } else if approach { step_approach(&mut ac, &mut dist, &mut touched, dt, thr_lat, thr_lon, rwy_hdg) }
                    else { step_departure(&mut ac, t, dt, thr_lat, thr_lon, rwy_hdg) };
        if phase != phase_shown { println!("[scénario t={t:.0}s] {phase}"); phase_shown = phase.to_string(); }

        if last_send.elapsed() >= Duration::from_millis(200) {
            last_send = Instant::now();
            let mut pkt = b"RREF,".to_vec();
            for (idx, (p, _)) in &subs {
                pkt.extend_from_slice(&idx.to_le_bytes());
                pkt.extend_from_slice(&(ac.value(p) as f32).to_le_bytes());
            }
            if let Some((_, addr)) = subs.values().next() { let _ = sock.send_to(&pkt, addr); }
        }
    }
}

fn step_departure(ac: &mut Ac, t: f64, dt: f64, thr_lat: f64, thr_lon: f64, rwy_hdg: f64) -> &'static str {
    let elev = ac.elev;
    let phase;
    ac.park = (t < 30.0) as i32 as f64;
    if t < 30.0 { phase = "parking"; ac.gs_kt = 0.0; }
    else if t < 60.0 { phase = "roulage vers la piste"; ac.gs_kt = 10.0; ac.hdg = rwy_hdg + 90.0; }
    else if t < 66.0 { phase = "alignement"; ac.gs_kt = 0.0; ac.hdg = rwy_hdg; ac.lat = thr_lat; ac.lon = thr_lon; }
    else if ac.alt < elev + 5.0 && ac.gs_kt < 160.0 {
        phase = "course au décollage"; ac.gs_kt += 5.0 * dt; ac.throttle = 0.95;
        // rotation à 150 kt, 2,5°/s
        if ac.gs_kt > 150.0 { ac.pitch = (ac.pitch + 2.5 * dt).min(9.0); }
    }
    else if ac.alt < 6000.0 { phase = "montée"; ac.gs_kt = (ac.gs_kt + 2.0 * dt).min(250.0); ac.vs = 2500.0; ac.pitch = (ac.pitch + 2.5 * dt).min(15.0); }
    else { phase = "palier 6000 ft"; ac.vs = 0.0; ac.alt = 6000.0; }
    ac.ias = ac.gs_kt;
    if !(60.0..66.0).contains(&t) {
        // hors alignement (position fixée au seuil), l'avion avance
        (ac.lat, ac.lon) = moved(ac.lat, ac.lon, ac.hdg, ac.gs_kt * 0.514444 * dt);
    }
    ac.alt += ac.vs / 60.0 * dt;
    phase
}

fn step_approach(ac: &mut Ac, dist: &mut f64, touched: &mut bool, dt: f64,
                 thr_lat: f64, thr_lon: f64, rwy_hdg: f64) -> &'static str {
    let clamp = |x: f64| x.clamp(0.0, 1.0);
    let tan3 = 3.0f64.to_radians().tan();
    if !*touched {
        // vitesse : 175 kt à 10 NM -> 150 kt en courte finale
        ac.ias = 150.0 + 25.0 * clamp((*dist - 3000.0) / 15_520.0);
        ac.gs_kt = ac.ias - 6.0;
        *dist -= ac.gs_kt * 0.514444 * dt;
        let lateral = 300.0 * clamp((*dist - 2000.0) / 16_520.0) + 5.0; // à droite de l'axe
        let err = 300.0 * clamp((*dist - 3704.0) / 14_816.0); // au-dessus du plan
        let path_alt = ac.elev + 50.0 + *dist * 3.28084 * tan3 + err;
        let prev = ac.alt;
        let hat = prev - ac.elev;
        let new_alt = if hat < 30.0 { prev - 280.0 / 60.0 * dt } else { path_alt }; // arrondi sous 30 ft
        ac.throttle = if hat < 30.0 { 0.0 } else { 0.55 };
        ac.pitch = if hat < 30.0 { (ac.pitch + 1.5 * dt).min(5.0) } else { 2.5 };
        if dt > 0.0 { ac.vs = (new_alt - prev) / dt * 60.0; }
        ac.alt = new_alt.max(ac.elev);
        let (la, lo) = moved(thr_lat, thr_lon, rwy_hdg + 180.0, *dist);
        (ac.lat, ac.lon) = moved(la, lo, rwy_hdg + 90.0, lateral);
        ac.hdef = -(lateral / (*dist + 3000.0)).atan().to_degrees();
        ac.vdef = -(err / 3.28084 / dist.max(300.0)).atan().to_degrees() / 0.35;
        if ac.alt <= ac.elev {
            *touched = true;
            ac.vs = -280.0;
            ac.g = 1.25;
            return "toucher";
        }
        return if hat < 30.0 { "arrondi" } else { "finale ILS" };
    }
    ac.g = 1.0;
    ac.vs = 0.0;
    ac.gs_kt = (ac.gs_kt - 4.0 * dt).max(0.0);
    ac.ias = ac.gs_kt;
    (ac.lat, ac.lon) = moved(ac.lat, ac.lon, rwy_hdg, ac.gs_kt * 0.514444 * dt);
    if ac.gs_kt > 0.0 { "décélération" } else { "arrêté sur la piste" }
}
