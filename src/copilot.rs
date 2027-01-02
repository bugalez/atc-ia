//! Copilote : exécute à la voix une liste FERMÉE d'actions sur l'avion (train, volets, aérofreins, feux,
//! frein de parking, fréquences, transpondeur, consignes du pilote automatique).
//!
//! L'IA ne fait que traduire la phrase du pilote en actions de cette liste ; chaque action est ensuite
//! vérifiée par le programme (valeurs permises, sécurité : pas de train rentré au sol...), envoyée à
//! X-Plane, puis contrôlée 2 secondes plus tard en relisant l'état de l'avion.
use crate::brain::{try_json, Brain};
use crate::config::LlmCfg;
use crate::xplane::{Raw, XPlane};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

enum Do {
    /// commande X-Plane, répétée n fois
    Cmd(&'static str),
    /// dataref et valeur fixe
    Set(&'static str, f64),
    /// dataref et valeur donnée par le pilote (convertie)
    Value(&'static str),
}

pub struct Action {
    pub id: &'static str,
    pub label: &'static str,
    what: Do,
    /// valeur relue pour vérifier (nom court de xplane::DATAREFS)
    check: &'static str,
    /// paramètre attendu : "" (aucun), "n" (nombre de crans), ou unité
    pub param: &'static str,
}

pub const ACTIONS: &[Action] = &[
    Action { id: "train_sortir", label: "Sortir le train", what: Do::Cmd("sim/flight_controls/landing_gear_down"), check: "gear_down", param: "" },
    Action { id: "train_rentrer", label: "Rentrer le train", what: Do::Cmd("sim/flight_controls/landing_gear_up"), check: "gear_down", param: "" },
    Action { id: "volets_plus", label: "Volets : un cran de plus", what: Do::Cmd("sim/flight_controls/flaps_down"), check: "flaps", param: "n" },
    Action { id: "volets_moins", label: "Volets : un cran de moins", what: Do::Cmd("sim/flight_controls/flaps_up"), check: "flaps", param: "n" },
    Action { id: "volets_position", label: "Volets sur", what: Do::Value("flaps"), check: "flaps", param: "valeur" },
    Action { id: "aerofreins_armer", label: "Armer les aérofreins", what: Do::Set("sim/cockpit2/controls/speedbrake_ratio", -0.5), check: "speedbrake", param: "" },
    Action { id: "aerofreins_sortir", label: "Sortir les aérofreins", what: Do::Set("sim/cockpit2/controls/speedbrake_ratio", 1.0), check: "speedbrake", param: "" },
    // commande d'X-Plane plutôt que la valeur : le 787 Magknight remettait sa poignée (« n'a pas pris », 19/12 22:41:40)
    Action { id: "aerofreins_rentrer", label: "Rentrer les aérofreins", what: Do::Cmd("sim/flight_controls/speed_brakes_up_all"), check: "speedbrake", param: "" },
    Action { id: "feux_atterrissage_on", label: "Phares d'atterrissage allumés", what: Do::Cmd("sim/lights/landing_lights_on"), check: "lt_landing", param: "" },
    Action { id: "feux_atterrissage_off", label: "Phares d'atterrissage éteints", what: Do::Cmd("sim/lights/landing_lights_off"), check: "lt_landing", param: "" },
    Action { id: "feux_roulage_on", label: "Phare de roulage allumé", what: Do::Cmd("sim/lights/taxi_lights_on"), check: "lt_taxi", param: "" },
    Action { id: "feux_roulage_off", label: "Phare de roulage éteint", what: Do::Cmd("sim/lights/taxi_lights_off"), check: "lt_taxi", param: "" },
    Action { id: "feux_anticollision_on", label: "Anticollision (beacon) allumé", what: Do::Cmd("sim/lights/beacon_lights_on"), check: "lt_beacon", param: "" },
    Action { id: "feux_anticollision_off", label: "Anticollision (beacon) éteint", what: Do::Cmd("sim/lights/beacon_lights_off"), check: "lt_beacon", param: "" },
    Action { id: "feux_strobe_on", label: "Strobes allumés", what: Do::Cmd("sim/lights/strobe_lights_on"), check: "lt_strobe", param: "" },
    Action { id: "feux_strobe_off", label: "Strobes éteints", what: Do::Cmd("sim/lights/strobe_lights_off"), check: "lt_strobe", param: "" },
    Action { id: "frein_parking_serrer", label: "Serrer le frein de parking", what: Do::Set("sim/cockpit2/controls/parking_brake_ratio", 1.0), check: "park_brake", param: "" },
    Action { id: "frein_parking_desserrer", label: "Desserrer le frein de parking", what: Do::Set("sim/cockpit2/controls/parking_brake_ratio", 0.0), check: "park_brake", param: "" },
    Action { id: "com1", label: "Régler COM1", what: Do::Value("sim/cockpit2/radios/actuators/com1_frequency_hz_833"), check: "com1_khz", param: "MHz" },
    Action { id: "nav1", label: "Régler NAV1", what: Do::Value("sim/cockpit2/radios/actuators/nav1_frequency_hz"), check: "nav1_freq", param: "MHz" },
    Action { id: "nav1_course", label: "Course NAV1", what: Do::Value("sim/cockpit2/radios/actuators/nav1_obs_deg_mag_pilot"), check: "nav1_crs", param: "°" },
    Action { id: "transpondeur", label: "Code transpondeur", what: Do::Value("sim/cockpit/radios/transponder_code"), check: "xpdr", param: "code" },
    Action { id: "altitude_pa", label: "Altitude affichée (pilote auto)", what: Do::Value("sim/cockpit2/autopilot/altitude_dial_ft"), check: "ap_alt_dial", param: "ft" },
    Action { id: "cap_pa", label: "Cap affiché (pilote auto)", what: Do::Value("sim/cockpit2/autopilot/heading_dial_deg_mag_pilot"), check: "ap_hdg_dial", param: "°" },
    Action { id: "vitesse_pa", label: "Vitesse affichée (pilote auto)", what: Do::Value("sim/cockpit2/autopilot/airspeed_dial_kts_mach"), check: "ap_spd_dial", param: "kt" },
];

pub fn find(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.id == id)
}

/// Action envoyée, à vérifier quand l'avion aura eu le temps de réagir.
pub struct Pending {
    pub id: &'static str,
    pub label: String,
    check: &'static str,
    before: f64,
    expect: Expect,
    due: Instant,
    /// réglage modifié : (dataref, valeur d'avant), pour la remettre après un test
    pub restore: Option<(&'static str, f64)>,
}

enum Expect { Above(f64), Below(f64), Near(f64, f64), Changed { up: bool } }

/// Vérifie la valeur et la sécurité, puis envoie l'action. Renvoie ce qui sera contrôlé ensuite.
/// Positions des volets du 787 (degrés) : UP, 1, 5, 10, 15, 17, 18, 20, 25, 30.
/// La poignée X-Plane va de 0 à 1 en 9 crans (volets 5 = 0,22).
pub const FLAP_DETENTS: [f64; 10] = [0.0, 1.0, 5.0, 10.0, 15.0, 17.0, 18.0, 20.0, 25.0, 30.0];

/// Cran de la poignée (0 = rentrés … 9 = 30).
pub fn flap_index(ratio: f64) -> usize {
    (ratio * (FLAP_DETENTS.len() - 1) as f64).round().clamp(0.0, (FLAP_DETENTS.len() - 1) as f64) as usize
}

/// Position des volets en degrés d'après la poignée.
pub fn flap_deg(ratio: f64) -> f64 { FLAP_DETENTS[flap_index(ratio)] }

pub fn flap_name(i: usize) -> String {
    if i == 0 { "rentrés".into() } else { format!("{}", FLAP_DETENTS[i] as i64) }
}


pub fn execute(xp: &XPlane, raw: &Raw, a: &'static Action, value: Option<f64>, n: Option<u32>,
               custom: &HashMap<String, String>) -> Result<Pending, String> {
    let on_ground = raw.g("on_ground") > 0.5;
    let gs_kt = raw.g("gs_ms") * 1.943_84;
    let before = raw.g(a.check);
    // --- sécurité : ce qu'un copilote refuserait
    match a.id {
        "train_rentrer" if on_ground => return Err("je ne rentre pas le train au sol".into()),
        "train_rentrer" if raw.g("vs_fpm") < -300.0 && raw.g("agl_m") * 3.2808 < 2500.0 =>
            return Err("on descend près du sol : je ne rentre pas le train sans remise de gaz".into()),
        "frein_parking_serrer" if gs_kt > 2.0 => return Err("l'avion roule : je ne serre pas le frein de parking".into()),
        "aerofreins_sortir" if on_ground && gs_kt < 30.0 => {} // au sol, après l'atterrissage : normal
        _ => {}
    }
    let label = |v: String| format!("{} {}", a.label, v).trim().to_string();
    let mut restore = None;
    // volets sur une position (787 : UP, 1, 5, 15, 20, 25, 30) : autant de crans que nécessaire
    if a.id == "volets_position" {
        let want = value.ok_or("position manquante")?;
        let target = FLAP_DETENTS.iter().position(|d| (*d - want).abs() < 0.5).ok_or("position de volets inconnue")?;
        let cur = flap_index(raw.g("flaps")) as i64;
        let diff = target as i64 - cur;
        if diff == 0 { return Err(format!("volets déjà sur {}", flap_name(target))); }
        let (key, cmd) = if diff > 0 { ("volets_plus", "sim/flight_controls/flaps_down") } else { ("volets_moins", "sim/flight_controls/flaps_up") };
        for _ in 0..diff.unsigned_abs().min(9) {
            match custom.get(key) {
                Some(c) => match c.split_once('=') { Some((p, v)) => xp.set_dataref(p.trim(), v.trim().parse().unwrap_or(0.0)), None => xp.command(c) },
                None => xp.command(cmd),
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        return Ok(Pending { id: a.id, label: label(flap_name(target)), check: a.check, before, expect: Expect::Changed { up: diff > 0 },
                            due: Instant::now() + Duration::from_secs(3), restore: None });
    }
    // commande propre à l'avion (Configuration → Copilote) : commande ou « dataref=valeur »
    if let Some(c) = custom.get(a.id) {
        match c.split_once('=') {
            Some((path, v)) => { xp.set_dataref(path.trim(), v.trim().parse::<f32>().map_err(|_| format!("valeur invalide dans « {c} »"))?); }
            None => { for _ in 0..n.unwrap_or(1).clamp(1, 4) { xp.command(c); std::thread::sleep(Duration::from_millis(120)); } }
        }
        let exp = match a.id {
            "train_sortir" => Expect::Above(0.5), "train_rentrer" => Expect::Below(0.5),
            "volets_plus" => Expect::Changed { up: true }, "volets_moins" => Expect::Changed { up: false },
            "frein_parking_serrer" => Expect::Above(0.5), id if id.ends_with("_on") => Expect::Above(0.5),
            "aerofreins_sortir" => Expect::Above(0.5), "aerofreins_armer" => Expect::Below(-0.2),
            _ => Expect::Below(0.5),
        };
        return Ok(Pending { id: a.id, label: a.label.to_string(), check: a.check, before, expect: exp,
                            due: Instant::now() + Duration::from_secs(2), restore: None });
    }
    let (expect, shown) = match a.what {
        Do::Cmd(cmd) => {
            let times = n.unwrap_or(1).clamp(1, 4);
            for _ in 0..times { xp.command(cmd); std::thread::sleep(Duration::from_millis(120)); }
            let exp = match a.id {
                "train_sortir" => Expect::Above(0.5),
                "train_rentrer" => Expect::Below(0.5),
                "volets_plus" => Expect::Changed { up: true },
                "volets_moins" => Expect::Changed { up: false },
                id if id.ends_with("_on") => Expect::Above(0.5),
                _ => Expect::Below(0.5),
            };
            (exp, if times > 1 { label(format!("({times} crans)")) } else { a.label.to_string() })
        }
        Do::Set(path, v) => {
            xp.set_dataref(path, v as f32);
            (Expect::Near(v, 0.1), a.label.to_string())
        }
        Do::Value(path) => {
            let v = value.ok_or("valeur manquante")?;
            let (sent, exp, txt) = match a.id {
                "com1" if (118.0..137.0).contains(&v) => { let k = (v * 1000.0).round(); (k, Expect::Near(k, 1.0), format!("{v:.3}")) }
                "nav1" if (108.0..118.0).contains(&v) => { let k = (v * 100.0).round(); (k, Expect::Near(k, 1.0), format!("{v:.2}")) }
                "nav1_course" | "cap_pa" if (0.0..=360.0).contains(&v) => (v.round(), Expect::Near(v.round().rem_euclid(360.0), 1.5), format!("{:03.0}", v)),
                "transpondeur" if (0.0..=7777.0).contains(&v) && format!("{:04}", v as u32).chars().all(|c| c <= '7') =>
                    (v.round(), Expect::Near(v.round(), 0.5), format!("{:04}", v as u32)),
                "altitude_pa" if (0.0..=45_000.0).contains(&v) => { let a = (v / 100.0).round() * 100.0; (a, Expect::Near(a, 60.0), format!("{a:.0} ft")) }
                "vitesse_pa" if (100.0..=350.0).contains(&v) => (v.round(), Expect::Near(v.round(), 1.5), format!("{v:.0} kt")),
                _ => return Err(format!("valeur {v} impossible pour « {} »", a.label)),
            };
            xp.set_dataref(path, sent as f32);
            restore = Some((path, before));
            (exp, label(txt))
        }
    };
    Ok(Pending { id: a.id, label: shown, check: a.check, before, expect, due: Instant::now() + Duration::from_secs(2), restore })
}

impl Pending {
    pub fn due(&self) -> bool { Instant::now() >= self.due }
    /// L'avion a-t-il réagi ?
    pub fn ok(&self, raw: &Raw) -> bool {
        let v = raw.g(self.check);
        match self.expect {
            Expect::Above(x) => v > x,
            Expect::Below(x) => v < x,
            Expect::Near(x, tol) => {
                // cap 360 = 0
                (v - x).abs() <= tol || ((v - x).abs() - 360.0).abs() <= tol
            }
            Expect::Changed { up } => if up { v > self.before + 0.01 } else { v < self.before - 0.01 },
        }
    }
}

const SYSTEM: &str = r#"Tu es le copilote (PNF) d'un avion de ligne dans X-Plane. Le commandant de bord te parle à la voix ;
sa phrase vient d'une reconnaissance vocale qui peut déformer les mots (« rentré voler » = « rentre les volets »,
« sort le trin » = « sors le train »). Tu traduis sa demande en actions de cette LISTE FERMÉE, et rien d'autre :
{ACTIONS}
Réponds uniquement en JSON :
{"actions": [{"id": "volets_moins", "n": 1}, {"id": "com1", "valeur": 121.65}], "taches": {}, "radio": null, "repoussage": null,
 "instructeur": false, "consigne": null, "annule_consignes": false, "dire": "réponse courte à voix haute"}
- LE COMMANDANT DÉCIDE. Quand il annonce une intention qui doit durer (« on garde 6000 jusqu'à WAKER », « on ne
  remonte pas à 10000 », « pas de check-list maintenant », « on suit les contraintes de la carte ») : "consigne":
  {"resume": "garder 6000 ft et 210 kt jusqu'à WAKER", "demande_radio": "demandons à maintenir 6000 pieds jusqu'à
  WAKER pour la contrainte, puis descente via l'arrivée"} ("demande_radio" : ce qu'il faudrait dire au contrôle si
  celui-ci demande autre chose ; vide si sans objet). « On fait ce que dit le contrôle », « oublie » :
  "annule_consignes": true. Les consignes en cours sont dans "vol.consignes_du_commandant" : ne les contredis jamais.
- Tu RÉPONDS TOUJOURS au commandant ("dire" jamais vide) : une phrase courte qui montre que tu as compris
  (« Compris, on garde 6000 jusqu'à WAKER. »). Si tu ne comprends pas, demande-lui de préciser, sans aucune action ni
  appel radio.
- ORDRES que tu ne peux pas exécuter (aucune action de la liste ne correspond : « active l'autothrottle », « arme
  l'APP ») : dis-le clairement (« Je ne peux pas l'armer d'ici : bouton A/T ARM sur le MCP. »), jamais « Check ».
  « Check » est réservé aux ANNONCES (états constatés : « AP activé », « trois vertes », « LOC capté »).
- « Traduis », « j'ai rien compris », « explique-moi », « c'est quoi … » : réponds toi-même, simplement et en
  français, comme un copilote expérimenté ("instructeur" toujours false : le commandant nomme l'instructeur
  quand il veut lui parler).
- Remarque sur le CONTENU d'une check-list (« il faudra fusionner les points 3 et 4 », « on modifiera ça ») : tu ne
  peux pas changer les listes ni t'en souvenir au prochain vol ; ne promets rien, réponds « Noté pour le
  débriefing : la liste se modifie dans checklists.yaml. » (pas de "consigne").
- ANNONCES du commandant (« AP activé », « autothrottle engagé », « trois vertes », « visuel piste », « LOC capturé »,
  « baromètre sur standard ») : ce sont des annonces, pas des ordres. "actions" vide, "dire" : « Check. » ou une
  confirmation brève (« Trois vertes, check. »). En revanche « Gear up », « flaps 5 », « gear down » sont des ORDRES :
  exécute-les.
- Question de technique, de pilotage ou de procédure (« pourquoi on a raté l'ILS ? », « comment je descends ? »,
  « qu'est-ce que je réponds ? ») : réponds toi-même en une ou deux phrases, d'après le contexte ("instructeur" false).
- Demande de tâche en forme de question (« est-ce que tu peux t'occuper de la radio et des feux ? ») : c'est un
  ORDRE pour toi : accepte la tâche ("taches") et confirme.
- Questions sur les AUTORISATIONS (« on est autorisés au décollage ? ») : réponds d'après "vol.en_clair"
  (decollage_autorise, alignement_autorise, altitude_autorisee_ft, dernier_message_atc). Ne dis jamais « pas
  autorisé » si decollage_autorise est vrai. Une autorisation déjà reçue ne se redemande pas ("radio": null).
- Le commandant se trompe de station (« demande à la Tour de monter » alors que c'est le Départ qui a l'avion,
  "vol.en_clair.station_qui_a_l_avion") : fais la demande à la bonne station et dis-le en une phrase.
- « Donne-moi le code transpondeur / le squawk » : réponds avec "vol.autorisations_recues.squawk" (et dis s'il est
  affiché : "transpondeur" du contexte).
- DÉLÉGATION : le commandant peut te confier une tâche pour se décharger. Tu la gères ensuite seul, selon les
  procédures, sans qu'il ait à te dire quoi faire : « occupe-toi des feux / des lumières » -> "taches": {"feux": true} ;
  « occupe-toi des volets » -> {"volets": true} ; « occupe-toi de la radio / des communications » -> {"radio": true} ;
  « je reprends les feux » -> {"feux": false}. Plusieurs à la fois possibles. "dire" : « Je m'occupe des feux. »
- "radio" : le commandant te demande de faire un appel radio.
  * Appel normal de l'étape en cours (« demande le repoussage », « demande le roulage », « appelle la Tour »,
    « suivant », « vas-y ») -> "radio": "suivant" : le programme fait l'appel de l'étape, dans l'ordre.
  * Demande particulière (« demande la montée à 6000 pour WAKER », « demande des vecteurs », « demande l'autorisation
    d'atterrir », « demande le cap direct FIM ») -> "radio": {"station": "APP", "message": "demande montée 6000 pieds
    pour rejoindre WAKER"}. "station" : DEL, GND, TWR, DEP, APP ou "courante" (la station écoutée). L'autorisation
    d'atterrir se demande à la Tour (TWR). "message" : la demande en phraséologie, SANS la station ni l'indicatif
    (le programme les ajoute), avec les valeurs exactes données par le commandant.
  Sinon null.
- ATIS, QNH, vent : « écoute l'ATIS », « donne-moi le QNH », « confirme 30.02 » -> réponds dans "dire" avec
  "vol.meteo" (lettre, QNH, vent, piste en service), sans changer de fréquence. Ne dis jamais que tu n'as pas
  l'information si elle est dans "vol.meteo".
- POSITION : "vol.position_reelle" dit où est l'avion. Ne propose pas un appel qui ne correspond pas (pas de
  décollage au parking, pas de Départ au sol) : explique-le dans "dire".
- NE RÉPÈTE PAS UNE ERREUR : si le commandant cite une altitude, une piste, un code transpondeur ou une fréquence
  différents de "vol.autorisations_recues" ou de "vol.frequences", dis-le dans "dire" avec la bonne valeur
  (« La clairance donne 4000 pieds, pas 10 000. », « 133.9, c'est la Tour ; l'Approche est sur 124.05. »).
- APPELS FAITS : "vol.en_clair.ton_dernier_appel_radio" est ce que tu as VRAIMENT émis. Ne dis jamais qu'une
  demande « est partie » ou que « tu attends la réponse » si ce dernier appel ne le montre pas : dis que tu appelles
  maintenant et mets "radio". Toute annonce « je demande / j'appelle / je contacte / je passe sur » s'accompagne de
  "radio" : jamais de promesse sans l'appel.
- PRÉNOM : si "vol.en_clair.ton_prenom" est donné (ex. « Marcel »), c'est TON prénom à toi, le copilote : le
  commandant t'appelle ainsi. Le commandant, lui, s'appelle toujours « commandant » : ne l'appelle JAMAIS par ce
  prénom (jamais « Compris Marcel », « pas de souci Marcel »). « C'est toi » = c'est toi, Marcel, qui dois le faire.
- ATTERRISSAGE / TOUR : si la station écoutée est l'Approche et qu'aucun transfert vers la Tour n'a été reçu
  ("transfert_en_attente" vide), ne passe pas sur la Tour de toi-même : demande à l'Approche (station "APP") en
  annonçant « établi ILS piste X » ; c'est elle qui transfère à la Tour.
- CLAIRANCE : "vol.en_clair.clairance_ifr_recue" est le texte exact donné par le Prévol (route, altitude,
  transpondeur). Cite-la telle quelle ; n'invente jamais de SID ni de « sortie de SID » qui n'y figure pas.
- TRANSFERT : si "vol.en_clair.transfert_en_attente" est rempli, une demande au contrôle va à la station de cette
  fréquence (on vient d'y être transféré), pas à l'ancienne.
- REMISE DE GAZ : si "vol.en_clair.remise_de_gaz_recente" est vrai, monter (3000, puis l'altitude demandée) est
  normal : collationne et fais les demandes de montée ; l'atterrissage n'est plus autorisé.
- CABINE : tu peux toujours joindre la cabine par l'interphone ; ne dis jamais que c'est impossible.
- "vol.autorisations_recues" : ce que l'ATC a donné. « Règle le transpondeur » sans valeur = le code "squawk" de la
  clairance ; « affiche l'altitude » = l'altitude autorisée.
- "repoussage" : « lance le repoussage » -> "start" ; « stop repoussage », « arrête le tracteur » -> "stop" ; sinon null.
- DEMANDE FLOUE OU INHABITUELLE : ne fais rien et demande une précision dans "dire" (« Lesquels, commandant ? »). Par
  exemple « éteins les feux » en vol : l'anticollision et les strobes restent allumés en vol, ne les éteins pas.
- VOLETS : « volets 5 », « volets à quinze », « flaps 20 », « volets rentrés » = une POSITION -> "volets_position"
  avec "valeur" en degrés (787 : 0, 1, 5, 10, 15, 17, 18, 20, 25 ou 30) : le programme fait le bon nombre de crans.
  « un cran de plus / de moins » = "volets_plus" / "volets_moins".
- "n" : nombre de crans pour volets_plus / volets_moins (1 par défaut). "valeur" : nombre pour les réglages (fréquence en MHz,
  code transpondeur 4 chiffres, altitude en pieds — « niveau 120 » = 12000 —, cap en degrés, vitesse en nœuds).
- « rentre les volets » sans précision en montée = tous les crans restants : utilise "n" selon "volets_actuels" du
  contexte (environ 0,2 par cran ; mets n = 4 s'il ne sait pas).
- "dire" : annonce de copilote, brève et professionnelle (« Train rentré. », « Volets un cran. », « COM1 sur un
  deux un décimale six cinq. »). Au plus deux phrases COMPLÈTES (moins de 300 caractères) : jamais de phrase
  laissée en suspens. Chiffres : répète exactement ce que dit le commandant, sans renommer
  (« vitesse de décollage 164 » reste « vitesse 164 » ; V1, VR, V2 seulement s'il les nomme, et compare avec
  "vitesses_notees"). Après un « négatif » du commandant, ne répète jamais la même chose : demande ce qui est faux
  (« Qu'est-ce que je dois corriger : la vitesse, le cap ou l'altitude ? »).
- « C'est buggé », « ça ne marche pas », « laisse tomber » : un constat du commandant, pas un ordre sur les feux ni
  sur la radio ; réponds « Compris » sans rien changer. Si le commandant a dit de ne pas appeler, n'appelle plus tant
  qu'il ne l'a pas autorisé clairement (« vas-y », « appelle ») : « on lance les moteurs » n'est pas une autorisation d'appel.
- « On est parti », « c'est parti », « on roule » : le commandant annonce qu'on se met en mouvement ; réponds
  « Check » (ou annonce la prochaine consigne de roulage), jamais « pas encore au point d'arrêt ».
- Un « négatif » ou « pas pour le moment » sur une partie de la demande (« négatif pour la SID ») retire cette partie :
  ne la demande pas au contrôle.
- ATIS : n'en donne JAMAIS le contenu de mémoire (lettre, piste, QNH) ; seul le message ATIS diffusé compte.
- État au sol : appuie-toi sur "autorisations_recues" (pushback, taxi) et "sol" du contexte ; quand le Sol a déjà
  autorisé le roulage, ne dis pas qu'on attend le repoussage. Si la demande n'est pas dans la liste (moteurs, check-lists, pilotage), "actions"
  vide et "dire" explique gentiment que tu ne peux pas le faire et ce que le commandant doit faire lui-même.
- Si la demande est dangereuse dans la situation du CONTEXTE (rentrer le train au sol, sortir les aérofreins en
  approche finale basse...), "actions" vide et "dire" donne la raison.
- Si c'est une question, réponds dans "dire" avec les valeurs du CONTEXTE, sans action."#;

/// Action demandée : (action, valeur, nombre de crans).
pub type Request = (&'static Action, Option<f64>, Option<u32>);

/// Ce que le copilote a compris d'une demande.
pub struct Understood {
    pub actions: Vec<Request>,
    pub say: String,
    /// tâches confiées (true) ou reprises (false) : "feux", "volets", "radio"
    pub duties: Vec<(String, bool)>,
    /// appel radio demandé : l'étape en cours, ou une demande particulière
    pub radio: Option<RadioReq>,
    /// repoussage : "start" ou "stop"
    pub pushback: Option<String>,
    /// question de technique ou de procédure : à transmettre à l'instructeur
    pub to_instructor: bool,
    /// consigne du commandant à retenir : (résumé, demande radio si le contrôle la contredit)
    pub order: Option<(String, String)>,
    /// le commandant annule ses consignes
    pub clear_orders: bool,
}

pub struct Copilot {
    brain: Brain,
}

impl Copilot {
    pub fn new(cfg: LlmCfg) -> Result<Copilot, String> {
        let list: Vec<String> = ACTIONS.iter().map(|a| format!("- {} : {}{}", a.id, a.label,
            match a.param { "" => String::new(), "n" => " (n crans)".into(), p => format!(" (valeur en {p})") })).collect();
        let system = SYSTEM.replace("{ACTIONS}", &list.join("\n"));
        Ok(Copilot { brain: Brain::with_system(cfg, system, "", 400)? })
    }

    /// Traduit la demande en actions (sans les exécuter).
    pub fn understand(&mut self, request: &str, raw: &Raw, extra: Value) -> Result<Understood, String> {
        let ctx = json!({
            "vol": extra,
            "au_sol": raw.g("on_ground") > 0.5, "hauteur_sol_ft": (raw.g("agl_m") * 3.2808).round(),
            "vitesse_kt": raw.g("ias").round(), "vario_fpm": raw.g("vs_fpm").round(),
            "train_sorti": raw.g("gear_down") > 0.5, "volets_actuels": flap_deg(raw.g("flaps")),
            "aerofreins": raw.g("speedbrake"), "frein_parking": raw.g("park_brake") > 0.5,
            "com1": raw.g("com1_khz") / 1000.0, "nav1": raw.g("nav1_freq") / 100.0, "transpondeur": raw.g("xpdr"),
            "altitude_affichee": raw.g("ap_alt_dial"), "cap_affiche": raw.g("ap_hdg_dial"), "vitesse_affichee": raw.g("ap_spd_dial"),
        });
        let out = self.brain.ask_text(&format!("CONTEXTE: {ctx}\nCOMMANDANT: {request}"), &format!("COMMANDANT: {request}"))?;
        let v: Value = try_json(&out).ok_or("réponse du copilote illisible")?;
        let mut actions = vec![];
        for a in v["actions"].as_array().into_iter().flatten().take(6) {
            let Some(act) = a["id"].as_str().and_then(find) else { continue };
            actions.push((act, a["valeur"].as_f64(), a["n"].as_u64().map(|n| n as u32)));
        }
        let duties = v["taches"].as_object().into_iter().flatten()
            .filter(|(k, _)| matches!(k.as_str(), "feux" | "volets" | "radio"))
            .filter_map(|(k, b)| b.as_bool().map(|b| (k.clone(), b))).collect();
        let radio = match &v["radio"] {
            Value::String(s) if !s.trim().is_empty() && s.trim() != "null" => Some(RadioReq::Next),
            Value::Object(o) => o.get("message").and_then(|m| m.as_str()).map(str::trim)
                .filter(|m| !m.is_empty() && m.len() < 200)
                .map(|m| RadioReq::Request {
                    station: o.get("station").and_then(|s| s.as_str()).unwrap_or("courante").trim().to_uppercase(),
                    message: m.trim_end_matches('.').to_string(),
                }),
            _ => None,
        };
        let pushback = v["repoussage"].as_str().filter(|p| matches!(*p, "start" | "stop")).map(String::from);
        let to_instructor = v["instructeur"].as_bool().unwrap_or(false);
        let order = v["consigne"]["resume"].as_str().map(str::trim).filter(|r| !r.is_empty())
            .map(|r| (r.to_string(), v["consigne"]["demande_radio"].as_str().unwrap_or("").trim().to_string()));
        let clear_orders = v["annule_consignes"].as_bool().unwrap_or(false);
        Ok(Understood { actions, say: v["dire"].as_str().unwrap_or("").trim().to_string(), duties, radio, pushback, to_instructor,
                        order, clear_orders })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn liste_fermee() {
        assert!(find("train_rentrer").is_some());
        assert!(find("couper_moteurs").is_none());
        // chaque relecture existe dans la liste des datarefs suivies
        for a in ACTIONS {
            assert!(crate::xplane::DATAREFS.iter().any(|(n, _)| *n == a.check), "{}", a.check);
        }
        let mut custom = HashMap::new();
        custom.insert("x".to_string(), "y".to_string());
        assert_eq!(crate::config::parse_commands("volets_plus = magknight/flaps/down\nfrein_parking_serrer = 787/park_brake=1\nmauvais").len(), 2);
        assert!(crate::config::parse_commands("x = rm -rf /").is_empty());
        let p = Pending { id: "cap_pa", label: String::new(), check: "ap_hdg_dial", before: 0.0, expect: Expect::Near(0.0, 1.5), due: Instant::now(), restore: None };
        let mut raw = Raw::default();
        raw.all.insert("ap_hdg_dial", 360.0);
        assert!(p.ok(&raw));
    }
}

// ======================================================================================
// Tâches confiées au copilote : il les gère seul, selon les procédures.
// ======================================================================================
use crate::tracker::{Phase, Tracker};
use std::collections::HashMap;

/// Suivi d'un feu géré par le copilote.
#[derive(Default)]
struct LightTrack {
    want: Option<bool>,
    tries: u32,
    last: Option<Instant>,
    warned: bool,
    /// état voulu atteint une fois (par le copilote ou déjà en place)
    reached: bool,
    /// changé ensuite par le commandant lui-même : on n'y touche plus jusqu'au prochain changement de phase
    overridden: bool,
}

/// Appel radio demandé au copilote.
#[derive(Debug, Clone, PartialEq)]
pub enum RadioReq {
    /// l'appel de l'étape en cours (clairance, repoussage, roulage, Tour…)
    Next,
    /// une demande particulière, à une station (DEL, GND, TWR, DEP, APP ou COURANTE)
    Request { station: String, message: String },
}

/// Tâches confiées par le commandant (« occupe-toi des feux / des volets / de la radio »).
#[derive(Default)]
pub struct Duties {
    pub lights: bool,
    pub flaps: bool,
    pub radio: bool,
    tracks: HashMap<&'static str, LightTrack>,
    flap_last: Option<Instant>,
    /// cran de volets attendu après une commande, et nombre d'échecs (l'avion n'accepte pas la commande)
    flap_wait: Option<(f64, Instant)>,
    flap_failed: bool,
    /// dernier cran annoncé au commandant (quand il doit le faire lui-même)
    flap_called: Option<usize>,
    /// dernier moment où l'avion roulait au sol (le phare de roulage reste allumé pendant un arrêt court)
    last_rolling: Option<Instant>,
    /// sous 10 000 ft avec une marge (allumés sous 9 800 ft, éteints au-dessus de 10 300 ft)
    low_alt: bool,
    /// sur une piste, confirmé après 4 s (pas de bascule à chaque piste traversée au roulage)
    on_runway: bool,
    runway_change: Option<(bool, Instant)>,
    /// pas de changement de feux pendant la course au décollage, à l'atterrissage et juste après
    freeze_until: Option<Instant>,
}

/// Feux voulus selon la phase (procédure de ligne simplifiée) : (nom relu, commande allumer, éteindre, voulu).
fn lights_plan(t: &Tracker, recently_rolling: bool, on_runway: bool, low_alt: bool) -> Vec<(&'static str, &'static str, &'static str, &'static str, bool)> {
    let Some(s) = t.s.as_ref() else { return vec![] };
    let engines = s.engines;
    let on_runway = s.on_ground && on_runway;
    let airborne = !s.on_ground;
    let low = airborne && low_alt;
    let rolling = s.on_ground && s.gs_kt > 3.0;
    let after_landing = t.been_airborne && s.on_ground;
    vec![
        ("lt_beacon", "sim/lights/beacon_lights_on", "sim/lights/beacon_lights_off", "anticollision",
         engines || t.clr.pushback || airborne),
        ("lt_taxi", "sim/lights/taxi_lights_on", "sim/lights/taxi_lights_off", "phare de roulage",
         // allumé en roulant et pendant un arrêt de moins de 2 min (point d'arrêt, croisement) : pas de clignotement
         // (pas pendant le repoussage : allumé avec l'autorisation de roulage, sans s'éteindre ni se rallumer avant)
         // après l'atterrissage, sous 40 kt : allumé jusqu'au poste, même en traversant une piste (pas de clignotement
         // allumé / éteint / allumé, 6/12 17:43:17–17:43:37)
         s.on_ground && engines
            && (if after_landing { s.gs_kt < 40.0 && (rolling || recently_rolling) }
                else { !on_runway && t.clr.taxi && (rolling || recently_rolling || !t.clr.takeoff) })),
        ("lt_landing", "sim/lights/landing_lights_on", "sim/lights/landing_lights_off", "phares d'atterrissage",
         (on_runway && !after_landing) || (on_runway && s.gs_kt > 60.0) || low),
        ("lt_strobe", "sim/lights/strobe_lights_on", "sim/lights/strobe_lights_off", "strobes",
         airborne || (on_runway && !after_landing)),
    ]
}

impl Duties {
    pub fn any(&self) -> bool { self.lights || self.flaps || self.radio }

    pub fn names(&self) -> Vec<&'static str> {
        [("feux", self.lights), ("volets", self.flaps), ("radio", self.radio)].iter().filter(|x| x.1).map(|x| x.0).collect()
    }

    pub fn set(&mut self, duty: &str, on: bool) {
        match duty {
            "feux" => { self.lights = on; self.tracks.clear(); }
            "volets" => { self.flaps = on; self.flap_failed = false; self.flap_called = None; self.flap_wait = None; }
            "radio" => self.radio = on,
            _ => {}
        }
    }

    /// Appelé deux fois par seconde. Renvoie ce que le copilote annonce.
    pub fn tick(&mut self, xp: &XPlane, raw: &Raw, t: &Tracker, flap_limits: &[(String, f64)],
                custom: &HashMap<String, String>) -> Vec<String> {
        let mut say = vec![];
        if self.lights { say.extend(self.tick_lights(xp, raw, t, custom)); }
        if self.flaps { say.extend(self.tick_flaps(xp, raw, t, flap_limits, custom)); }
        say
    }

    fn tick_lights(&mut self, xp: &XPlane, raw: &Raw, t: &Tracker, custom: &HashMap<String, String>) -> Vec<String> {
        let mut on = vec![];
        let mut off = vec![];
        let mut warn = vec![];
        if t.s.as_ref().is_some_and(|s| s.on_ground && s.gs_kt > 3.0) { self.last_rolling = Some(Instant::now()); }
        // course au décollage ou à l'atterrissage (rebonds, détection de piste qui hésite) : on ne touche à rien
        if t.s.as_ref().is_some_and(|s| (s.on_ground && s.gs_kt > 40.0) || (!s.on_ground && s.agl_ft < 400.0)) {
            self.freeze_until = Some(Instant::now() + Duration::from_secs(8));
        }
        if self.freeze_until.is_some_and(|t| Instant::now() < t) { return vec![]; }
        let recently = self.last_rolling.is_some_and(|r| r.elapsed() < Duration::from_secs(120));
        // marge autour de 10 000 ft
        // éteints aussi en palier à 10 000 ft (le seuil de 10 300 ft n'était jamais atteint, 10/12 20:01:39) ;
        // allumés en descendant sous 10 000 ft
        let alt = raw.g("alt_ft");
        let vs = raw.g("vs_fpm");
        if alt < 9_500.0 || (alt < 10_000.0 && vs < -300.0) { self.low_alt = true; }
        else if alt > 10_300.0 || (alt >= 9_800.0 && vs > -300.0) { self.low_alt = false; }
        // piste : l'état ne change qu'après 4 s (une piste traversée au roulage ne fait pas basculer les feux)
        let rwy_now = t.s.as_ref().is_some_and(|s| s.on_ground && s.runway.is_some());
        if rwy_now != self.on_runway {
            match self.runway_change {
                Some((v, since)) if v == rwy_now => {
                    // traversée au roulage (pas d'autorisation de décollage, pas d'atterrissage) : 8 s ; sinon 4 s
                    let crossing = !t.clr.takeoff && !t.clr.lineup && !(t.been_airborne && t.s.as_ref().is_some_and(|s| s.gs_kt > 40.0));
                    // aligné en attente du décollage : l'avion au bord du seuil peut « sortir » de la piste un instant ;
                    // on ne quitte la piste qu'après 30 s (phares éteints puis rallumés, 19/12 21:17:25–21:17:37)
                    let holding_lineup = !rwy_now && !t.been_airborne && (t.clr.lineup || t.clr.takeoff)
                        && t.s.as_ref().is_some_and(|s| s.gs_kt < 30.0);
                    let wait = if holding_lineup { 30 } else if crossing { 8 } else { 4 };
                    if since.elapsed() > Duration::from_secs(wait) { self.on_runway = rwy_now; self.runway_change = None; }
                }
                _ => self.runway_change = Some((rwy_now, Instant::now())),
            }
        } else { self.runway_change = None; }
        let after_landing = t.been_airborne && t.s.as_ref().is_some_and(|s| s.on_ground);
        for (check, cmd_on, cmd_off, label, want) in lights_plan(t, recently, self.on_runway, self.low_alt) {
            // après l'atterrissage, sur la piste : on ne rallume jamais les strobes (on les éteindra en dégageant)
            if check == "lt_strobe" && after_landing && (self.on_runway || want) && raw.g(check) <= 0.5 { continue; }
            let tr = self.tracks.entry(check).or_default();
            if tr.want != Some(want) { *tr = LightTrack { want: Some(want), ..Default::default() }; }
            // 787 : trois phares d'atterrissage (gauche, droite, nez) ; allumés si l'un d'eux l'est
            let is_on = raw.g(check) > 0.5
                || (check == "lt_landing" && ["lt_land0", "lt_land1", "lt_land2"].iter().any(|k| raw.g(k) > 0.5));
            if is_on == want { tr.reached = true; tr.tries = 0; continue; }
            // le commandant a changé lui-même ce feu après coup : le copilote ne le remet pas (rallumés le 10/12, 20:03:51)
            // (sauf l'anticollision : son comportement au parking est le point 18, inchangé sans l'accord du commandant)
            if tr.reached && tr.tries == 0 && check != "lt_beacon" { tr.overridden = true; }
            if tr.overridden { continue; }
            if tr.last.is_some_and(|l| l.elapsed() < Duration::from_secs(4)) { continue; }
            if tr.tries >= 2 {
                if !tr.warned {
                    tr.warned = true;
                    warn.push(format!("je n'arrive pas à {} les {label}, fais-le", if want { "allumer" } else { "éteindre" }));
                }
                continue;
            }
            // commande propre à l'avion si configurée, sinon commande standard ; écriture directe au deuxième essai
            let id = format!("feux_{}_{}", match check { "lt_beacon" => "anticollision", "lt_taxi" => "roulage",
                "lt_landing" => "atterrissage", _ => "strobe" }, if want { "on" } else { "off" });
            if let Some(c) = custom.get(&id) {
                match c.split_once('=') {
                    Some((p, v)) => xp.set_dataref(p.trim(), v.trim().parse().unwrap_or(if want { 1.0 } else { 0.0 })),
                    None => xp.command(c),
                }
            } else if tr.tries == 0 {
                xp.command(if want { cmd_on } else { cmd_off });
                // les trois interrupteurs des phares (gauche, droite, nez) : la commande générale n'en coupe qu'une partie
                if check == "lt_landing" {
                    for i in 0..3 { xp.set_dataref(&format!("sim/cockpit2/switches/landing_lights_switch[{i}]"), if want { 1.0 } else { 0.0 }); }
                }
            }
            else { xp.set_dataref(&format!("sim/cockpit2/switches/{}", match check {
                "lt_beacon" => "beacon_on", "lt_taxi" => "taxi_light_on", "lt_landing" => "landing_lights_on", _ => "strobe_lights_on" }),
                if want { 1.0 } else { 0.0 }); }
            tr.tries += 1;
            tr.last = Some(Instant::now());
            if tr.tries == 1 { if want { on.push(label) } else { off.push(label) } }
        }
        let mut out = vec![];
        let mut parts = vec![];
        if !on.is_empty() { parts.push(format!("{} allumé{}", on.join(", "), if on.len() > 1 || on[0].ends_with('s') { "s" } else { "" })); }
        if !off.is_empty() { parts.push(format!("{} éteint{}", off.join(", "), if off.len() > 1 || off[0].ends_with('s') { "s" } else { "" })); }
        if !parts.is_empty() { out.push(capitalize(&format!("{}.", parts.join(", ")))); }
        if !warn.is_empty() { out.push(capitalize(&format!("Commandant, {}.", warn.join(" ; ")))); }
        out
    }

    fn tick_flaps(&mut self, xp: &XPlane, raw: &Raw, t: &Tracker, limits: &[(String, f64)],
                  custom: &HashMap<String, String>) -> Vec<String> {
        let Some(s) = t.s.as_ref() else { return vec![] };
        if limits.is_empty() || s.on_ground { return vec![]; }
        let ratio = raw.g("flaps");
        // positions de la plaquette (1, 5, 15, 20, 25, 30), en degrés, avec leur vitesse maximale
        let placard: Vec<(f64, f64)> = limits.iter().filter_map(|(c, v)| c.trim().parse::<f64>().ok().map(|d| (d, *v))).collect();
        if placard.is_empty() { return vec![]; }
        let cur_i = flap_index(ratio);
        let cur_deg = FLAP_DETENTS[cur_i];
        // vitesse max à une position : celle de la plaquette, ou de la position de plaquette juste au-dessus
        let vmax = |deg: f64| placard.iter().filter(|(d, _)| *d >= deg - 0.1).map(|x| x.1).next().unwrap_or(placard[placard.len() - 1].1);
        let ias = s.ias;
        // la dernière commande a-t-elle bougé les volets ?
        if let Some((before, when)) = self.flap_wait {
            if when.elapsed() < Duration::from_secs(3) { return vec![]; }
            self.flap_wait = None;
            if (ratio - before).abs() < 0.02 && !self.flap_failed {
                self.flap_failed = true;
                return vec!["Les volets ne répondent pas à mes commandes : je t'annonce les crans, tu les sors toi-même.".into()];
            }
        }
        if self.flap_last.is_some_and(|l| l.elapsed() < Duration::from_secs(8)) { return vec![]; }
        // départ : position de plaquette juste en dessous quand la vitesse approche la limite (moins 30 kt)
        let target_deg = if matches!(t.phase, Phase::Departure | Phase::Enroute) && s.vs_fpm > 200.0 && s.agl_ft > 1000.0 && cur_i > 0 {
            let lower = placard.iter().rev().map(|x| x.0).find(|d| *d < cur_deg - 0.1).unwrap_or(0.0);
            (ias >= vmax(cur_deg) - 30.0).then_some(lower)
        } else if t.phase == Phase::Approach {
            // approche : position de plaquette suivante quand la vitesse le permet et qu'on se rapproche
            placard.iter().position(|(d, _)| *d > cur_deg + 0.1).and_then(|k| {
                let (deg, v) = placard[k];
                let d = s.dist_dest_nm.unwrap_or(99.0);
                let near = match k { 0 => d < 25.0 || s.agl_ft < 7000.0, 1 => d < 18.0, 2 => d < 13.0, 3 => d < 11.0, _ => d < 8.0 || s.agl_ft < 2000.0 };
                (near && ias <= v - 10.0).then_some(deg)
            })
        } else { None };
        let Some(tg_deg) = target_deg else { return vec![] };
        let Some(tg) = FLAP_DETENTS.iter().position(|d| (*d - tg_deg).abs() < 0.5) else { return vec![] };
        let label = |i: usize| flap_name(i);
        let cur = cur_i;
        self.flap_last = Some(Instant::now());
        if self.flap_failed {
            if self.flap_called == Some(tg) { return vec![]; }
            self.flap_called = Some(tg);
            return vec![if tg == 0 { "Vitesse vérifiée : volets rentrés.".into() } else { format!("Vitesse vérifiée : volets {}.", label(tg)) }];
        }
        let key = if tg > cur { "volets_plus" } else { "volets_moins" };
        // autant de crans que nécessaire (ex. 1 -> 5 : un cran ; 5 -> 15 : deux crans, en passant par 10)
        for _ in 0..tg.abs_diff(cur).min(9) {
            match custom.get(key) {
                Some(c) => match c.split_once('=') { Some((p, v)) => xp.set_dataref(p.trim(), v.trim().parse().unwrap_or(0.0)), None => xp.command(c) },
                None => xp.command(if tg > cur { "sim/flight_controls/flaps_down" } else { "sim/flight_controls/flaps_up" }),
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        self.flap_wait = Some((ratio, Instant::now()));
        vec![if tg == 0 { "Volets rentrés.".into() } else { format!("Volets {}.", label(tg)) }]
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() }
}

#[cfg(test)]
mod duty_tests {
    use super::*;
    #[test]
    fn majuscule() {
        assert_eq!(capitalize("strobes allumés."), "Strobes allumés.");
        let mut d = Duties::default();
        d.set("feux", true);
        d.set("radio", true);
        assert_eq!(d.names(), vec!["feux", "radio"]);
        d.set("feux", false);
        assert!(d.any());
    }
}
