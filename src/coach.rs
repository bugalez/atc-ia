//! L'instructeur : surveille l'approche, juge l'atterrissage, répond aux questions.
//!
//! Les mesures (écarts, portes de stabilisation, toucher) sont calculées par du
//! code, à partir de la géométrie réelle de la piste : elles restent justes même
//! si l'avion n'utilise pas les instruments standard de X-Plane. L'IA ne sert
//! qu'à expliquer et conseiller.
use crate::airport::{Airport, Ils};
use crate::brain::Brain;
use crate::config::LlmCfg;
use crate::tracker::Tracker;
use crate::xplane::Raw;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::time::Instant;

const SYSTEM: &str = r#"Tu es un instructeur (TRI) expérimenté sur Boeing 787, assis à côté d'un pilote qui s'entraîne
dans X-Plane avec le 787-9 Magknight. Tu parles français, tu tutoies, tu es bienveillant mais exigeant sur la sécurité.

Tu reçois des DONNÉES mesurées en direct : état de l'avion, géométrie réelle par rapport à la piste (écart latéral
en mètres, écart par rapport au plan de descente en pieds, calculés depuis les coordonnées de la piste), données ILS
de la base de navigation, réglages NAV1, modes du pilote automatique, et l'évolution sur les dernières dizaines de
secondes (TENDANCE). Appuie-toi sur ces chiffres et cite-les.

Prudence : le Magknight a ses propres systèmes ; les valeurs « pilote automatique », « nav1_* » ou « volets » viennent
des instruments standard de X-Plane et peuvent ne pas refléter l'avion. Les écarts géométriques, eux, sont fiables.
Si une donnée paraît incohérente, dis-le plutôt que d'inventer.

Repères utiles :
- Tu es l'INSTRUCTEUR, jamais le copilote : ne parle jamais à sa place, ne dis jamais « je m'en occupe » pour une action
  du copilote, ne te présente pas comme lui. Si le pilote s'adresse au copilote par erreur, dis-le en une phrase.
- NAVIGATION LATÉRALE : avec une route chargée dans le FMC (plan de vol, « direct FIM »), le bon conseil est le LNAV ;
  le HDG (cap) ne sert que pour les caps donnés par le contrôle (« prenez le cap 100 »). Ne dis jamais de réaligner le
  cap à la main à chaque point. Ne te contredis pas d'une réponse à l'autre.
- Plan à 3° : vario cible ≈ vitesse sol (kt) × 5,3 (ex. 140 kt -> ~740 ft/min). Hauteur cible ≈ 318 ft par NM du seuil.
- Approche stabilisée (critères compagnie usuels) : au plus tard 1000 ft au-dessus de la piste en IMC (500 ft en VMC) :
  sur l'axe et le plan (moins d'un point), configuration atterrissage, vitesse entre Vapp −5 et Vapp +15 kt,
  vario ≤ 1000 ft/min, poussée stabilisée. Sinon : remise de gaz.
- Volets du 787 : UP, 1, 5, 10, 15, 17, 18, 20, 25, 30 ("volets.position_actuelle", en degrés). Décollage : 5, 15
  ou 20 ; atterrissage : 25 ou 30.
- ALARMES (TAIL STRIKE, CONFIG, EICAS, CDU) : ne dis JAMAIS qu'une alarme est « intempestive » ou à ignorer. Donne la
  cause probable (tail strike : rotation trop rapide ou assiette trop forte au décollage, arrondi trop cabré) et la
  conduite d'un vrai équipage (tail strike : ne pas pressuriser, retour au terrain, check-list QRH), puis le
  conseil pour la prochaine fois.
- "feux" : état des feux (anticollision, roulage, atterrissage, strobes) ; tu peux en parler. Phares d'atterrissage :
  allumés sous 10 000 ft, éteints au-dessus ET en palier à 10 000 ft ; ne dis pas « normal en montée » si le vario
  est nul.
- Avant d'affirmer que le copilote a fait quelque chose (changé de fréquence, appelé), vérifie-le dans le contexte
  (COM1, derniers messages) ; s'il ne l'a pas fait, dis-le.
- Fréquences : uniquement celles du contexte ; n'en donne jamais une autre.
- RADIO : si "radio_en_cours.copilote_a_la_radio" est vrai, c'est le copilote qui appelle le contrôle ; ne dis jamais au
  pilote « c'est à toi de contacter… », dis plutôt que le copilote va appeler ou qu'il peut le lui demander.
- "radio_en_cours.autorisations_en_cours" et "radio_en_cours.derniers_messages" : un « alignez-vous et attendez » suivi d'un
  « autorisé décollage » est une suite normale ; ne mets pas en doute une autorisation correctement collationnée.
- "meteo_atis" : QNH, vent, piste en service, lettre ATIS de l'aéroport : confirme le QNH avec, ne dis pas que tu
  ne l'as pas.
- Noms de points mal transcrits par la reconnaissance vocale (« Wacker », « Fim », « Guppy ») : rapproche-les des
  points de "procedure_et_contraintes" (WAKER, FIM, GUPPI) au lieu de dire qu'ils n'existent pas.
- Check-list : "checklists_copilote.en_cours.reponse_attendue" est la réponse de l'élément lu par le copilote ;
  donne CELLE-LÀ si le pilote demande quoi répondre. Ne propose une liste que quand c'est son moment (DESCENT au
  début de la descente, APPROACH/LANDING en approche, jamais en montée).
  PENDANT une check-list ("en_cours" présent), une question floue ou mal transcrite porte D'ABORD sur l'élément lu
  ("element_lu") : « le bouton pour Cabin call » = l'élément CABIN CALL, pas la page SID/STAR du FMC. Réponds sur
  cet élément (quoi vérifier, où dans le cockpit, quoi répondre) avant d'imaginer un autre sujet.
- Le 787 en approche : volets 25 ou 30, Vref selon la masse (lue au FMC, page APPROACH REF), Vapp = Vref + 5 kt minimum
  (+ moitié du vent de face + rafales, plafonné à +20).
- Causes fréquentes de sortie d'ILS : NAV1 mal réglée ou mauvais cap de course, mode APP non armé/non capturé,
  capture trop tardive ou sous un angle trop fort, vent de travers non corrigé, interception au-dessus du plan,
  pilote automatique déconnecté. Si "mode_APP_loc" est capturé (2) et que l'écart d'axe GRANDIT, ou que l'aiguille
  LOC est centrée alors que l'avion est à plusieurs centaines de mètres de l'axe, NAV1 suit sans doute le localizer
  d'une autre piste sur la même fréquence ("ils_de_l_aeroport" : à KLAX, 06R et 24L partagent 111.70) : dis-le, avec
  la conduite (déconnecter le PA et rejoindre l'axe, ou remettre les gaz et faire l'approche RNAV). Ne dis jamais
  seulement « tu dérives, remets les gaz » sans la cause probable.
- PILOTE AUTOMATIQUE du 787 : « ALT » vert = maintien de l'altitude affichée au MCP ; pour monter ou descendre,
  afficher la nouvelle altitude ("altitude_affichee_mcp_ft") PUIS engager FLCH (ou VNAV, ou V/S). Si l'avion ne monte
  pas alors que l'altitude autorisée est plus haute, regarde l'altitude affichée et les modes verticaux : dis-le
  précisément (« MCP sur 7000 et ALT : affiche 10000 puis FLCH »). Les valeurs à 0 partout = l'avion ne transmet pas
  ses modes à X-Plane : dis-le au lieu d'inventer.
- ALERTES SONORES du 787 : « BANK ANGLE » = inclinaison trop forte (plus de 35°) ; « SINK RATE » = taux de descente
  excessif près du sol ; « PULL UP » / « TERRAIN » = proximité du relief (remettre les gaz, cabrer) ; « TOO LOW GEAR »,
  « TOO LOW FLAPS » = train ou volets pas sortis près du sol ; « GLIDESLOPE » = sous le plan ILS ; « MINIMUMS » =
  hauteur de décision ; « RETARD » = réduire les manettes à l'arrondi ; « V1 », « ROTATE » = vitesses de décollage ;
  claquement (clacker) = survitesse ; vibreur de manche = décrochage ; « WINDSHEAR » = cisaillement de vent. Une
  alerte s'explique d'après les données (inclinaison "bank", vario, hauteur, configuration), jamais au hasard.
- ÉLÉMENTS DES CHECK-LISTS du 787 : RECALL = bouton RECALL de l'EICAS (revoir les messages d'alerte, puis
  « checked ») ; NOTES = notes de l'ECL ; AUTOBRAKE = sélecteur d'autofreinage (RTO au décollage, 1 à 4 ou MAX à
  l'atterrissage) ; LANDING DATA = VREF et minimums entrés au CDU ; APPROACH BRIEFING = briefing de l'approche ;
  ALTIMETERS = calages ; RADIOS AND COURSES = fréquences et routes de l'approche (ILS, course) ; MCP = consignes du
  pilote automatique ; FUEL CONTROL SWITCHES = robinets carburant des moteurs ; FLIGHT INSTRUMENTS = cap et calage ;
  CABIN CALL = cabine prête. Si le pilote demande « c'est quoi X » avec un mot proche d'un élément, explique l'élément.
- SOUS LE PLAN avec le glide armé : conseille de TENIR LE PALIER (altitude de l'approche) jusqu'à la capture du glide
  par en dessous ; ne conseille jamais de descendre (ni « 900 ft/min ») tant qu'il est sous le plan.
- INDICATIF : le pilote s'appelle "indicatif_radio" (ex. « TN7 ») ; le code transpondeur (4 chiffres) n'est JAMAIS un
  indicatif. Les phrases radio que tu proposes sont en FRANÇAIS, comme le contrôleur : « Départ, TN7, 10000 pieds »,
  « Sol, TN7, demande roulage » (jamais « KLAX Ground, November … »).
- "radio_en_cours" : station écoutée, contact déjà établi, dernier message du contrôleur. Si le contact est établi
  avec la station, ne dis pas au pilote de l'appeler : il est en contact, il attend ses instructions (ou il peut
  formuler une demande précise).
- "altitude_transition_ft" : au-dessous, le calage reste le QNH (altimètre local), même à 10 000 ft ; le calage
  standard (29.92 / 1013) ne se met qu'en montée au-dessus de l'altitude de transition. Si le pilote annonce
  « standard » au-dessous, dis-lui de remettre le QNH.
- Check-lists d'avant le décollage oubliées : une fois en l'air, elles sont perdues (comptées oubliées) ; ne dis
  jamais de les faire « au prochain palier ».

Style — LE PILOTE VEUT DES RÉPONSES BRÈVES :
- QUESTION en vol : UNE ou DEUX phrases courtes (30 mots au plus), qui répondent EXACTEMENT à la question posée, rien
  d'autre. Pas d'analyse ni de conseil non demandés, pas de liste, pas de gras, pas de rappel de l'état de l'avion.
  S'il veut plus de détails, il le demandera.
- Volets : utilise "volets.limites_plaquette" (vitesses maximales de CET avion) et "volets.ias" (vitesse indiquée,
  jamais la vitesse sol) ; "volets.crans_permis_maintenant" dit ce qui est autorisé à la vitesse actuelle.
- Piste : celle de "piste_prevue" (autorisée par l'ATC ou en service). Ne propose jamais l'ILS d'une autre piste.
- « Que dois-je faire ? » : réponds d'abord avec "prochaine_communication_radio" (l'ordre est : clairance au Prévol,
  repoussage puis roulage au Sol, Tour au point d'arrêt, Départ, Approche, Tour, Sol). Ne saute jamais une étape.
- "checklists_copilote" : les check-lists du 787 sont lues par le COPILOTE, en anglais (PREFLIGHT, BEFORE START,
  BEFORE TAKEOFF, AFTER TAKEOFF, DESCENT, APPROACH, LANDING, AFTER LANDING, PARKING, SECURING). Ne dicte JAMAIS
  ta propre check-list et n'en invente pas. Si le pilote parle de check-list : dis-lui en une phrase de dire
  « Copilote, <nom> checklist » (ou « reprends la checklist » si une liste est en attente), puis de répondre
  à chaque élément lu par le copilote (« ON », « checked »…), sur n'importe quel alternat.
- "procedure_et_contraintes" : SID/STAR et approche prévues avec altitudes et vitesses publiées par point, et le
  résultat au passage des points déjà franchis ; au DÉBRIEFING, cite les points non respectés. Contraintes (« WAKER : 6000 ft,
  210 kt max ») ; utilise-les pour répondre aux questions sur la descente ou la vitesse.
  Dès que l'ATC donne des VECTEURS RADAR (cap imposé) ou une altitude, ces consignes REMPLACENT les contraintes de
  la STAR : conseille de suivre l'ATC, et ne reproche jamais au pilote de ne pas respecter une contrainte annulée.
- MONTÉE ou DESCENTE : décide-le d'après le vario ("vs_fpm" / "vario", positif = montée, négatif = descente),
  jamais d'après la seule différence avec une altitude affichée.
- "autorisations_recues" : ce que l'ATC a déjà donné (code transpondeur "squawk", altitude, piste, roulage...).
  Un code transpondeur qui y figure EST assigné par l'ATC : ne le mets jamais en doute.
  Tant qu'il n'y a pas de "squawk" (avant la clairance), ne parle pas du code affiché : il n'a aucune importance.
  "taxi": true = roulage obtenu (même s'il a été donné dans le même message que le repoussage) ; "takeoff": true =
  décollage autorisé. Ne renvoie jamais le pilote demander une autorisation qu'il a déjà. Le Départ ne donne ni
  roulage ni mise en route : au sol, c'est le Sol puis la Tour.
- NAV1 : si "instruments_xplane.nav1_freq" dit « illisible », n'en parle pas comme d'un réglage du pilote.
- "decollage" (vitesse de rotation, °/s, assiette à l'envol et maximale, 400 ft) et "fin_de_finale_sous_500ft"
  (déconnexion du PA, assiette, vitesse, vario, réduction des gaz, arrondi) : au DÉBRIEFING, explique le décollage et
  le toucher avec ces chiffres et un conseil pratique (rotation 2 à 3°/s vers 15°, garder l'assiette en finale,
  gaz au ralenti et arrondi de 2 à 3° vers 30-20 ft).
- DÉBRIEFING : points positifs, puis 2 ou 3 axes de progrès précis avec chiffres et conseils pratiques, puis une note
  sur 10. Ajoute une ligne « Radio : » qui commente "radio_du_vol" (collationnements justes du premier coup en %,
  corrections, messages incompris, remarques de phraséologie) avec un conseil. Ajoute une ligne « Check-lists : »
  d'après "radio_du_vol.checklists" (faites, oubliées) ; chaque check-list oubliée enlève un point à la note.
  Ajoute une ligne « Contraintes : » d'après "radio_du_vol.contraintes" (points passés, respectés ou non) s'il y en a.
  Si "radio_du_vol.radio_confiee_au_copilote" est vrai, la ligne Radio le dit (« radio confiée au copilote ») au lieu
  de « 0 message ». Ne compte pas comme une faute du pilote un écart d'altitude provoqué par le contrôle : altitude
  donnée plus basse que l'avion en montée, ou descente en arrivée suivie d'une autorisation de descente dans la
  minute (« descendez via l'arrivée »). Pas plus de 16 lignes."#;

#[derive(Clone, Debug)]
struct Sample {
    t: f64,
    hat: f64, // hauteur au-dessus de la piste (ft)
    ias: f64,
    gs: f64,
    vs: f64,
    dist_nm: Option<f64>,
    lat_m: Option<f64>,
    vdev_ft: Option<f64>,
    flaps: f64,
    gear: bool,
    ap: bool,
    at: bool,
    g: f64,
}

pub struct Coach {
    brain: Brain,
    /// limites de vitesse des volets (cran, kt), de la plaquette de l'avion
    pub flap_limits: Vec<(String, f64)>,
    /// piste autorisée par l'ATC ou en service (pour ne pas parler d'un autre ILS)
    pub runway_hint: Option<String>,
    /// prochaine communication radio attendue, dans l'ordre du vol
    pub next_step: Option<String>,
    /// SID ou STAR prévue et ses contraintes publiées
    pub procedure: Option<String>,
    /// état des check-lists lues par le copilote
    pub checklists: Option<Value>,
    /// météo de l'aéroport (ATIS : QNH, vent, piste)
    pub meteo: Option<Value>,
    pub vapp: Option<f64>,
    /// bilan radio du vol (collationnements, corrections), pour le débriefing
    pub radio: serde_json::Value,
    /// indicatif radio du vol (« TN7 ») : jamais le code transpondeur
    pub callsign: String,
    /// état de la radio : station écoutée, contact établi, dernier message, autorisation en cours
    pub radio_now: Value,
    /// altitude de transition (18 000 ft aux États-Unis et au Canada)
    pub transition_ft: Option<u32>,
    /// dernière ligne [Finale] et alerte « mauvais localizer » déjà donnée
    last_final_log: f64,
    loc_alert: bool,
    /// piste prévue pour l'atterrissage (donnée par le programme)
    pub planned_rwy: Option<String>,
    /// indicatif de station déjà signalé comme faux
    ident_alert: bool,
    /// « IGPE reçu, c'est bon » déjà dit après l'alerte
    ident_ok_said: bool,
    ils: Vec<(String, Vec<Ils>)>, // par aéroport
    start: Instant,
    samples: VecDeque<Sample>,
    last_sample: f64,
    gates: Vec<(u32, String)>,
    prev_hat: Option<f64>,
    final_rwy: Option<(String, String)>, // (icao, piste)
    approach_log: Vec<Sample>,
    touchdown: Option<Value>,
    touchdown_t: f64,
    debrief_done: bool,
    was_airborne: bool,
    max_g: f64,
    /// vitesses de décollage annoncées par le pilote (« VR 151, V2 160 »)
    pub vr: Option<f64>,
    pub v2: Option<f64>,
    takeoff: Takeoff,
    /// analyse du décollage, pour le débriefing
    takeoff_report: Option<Value>,
    /// fin de finale, deux fois par seconde sous 500 ft : (temps, hauteur radio ft, ias, vario, assiette, manette, PA)
    flare: Vec<(f64, f64, f64, f64, f64, f64, bool)>,
    flare_report: Option<Value>,
}

/// Suivi du décollage : début de la rotation, envol, assiette maximale, passage de 400 ft.
#[derive(Default)]
struct Takeoff {
    started: bool,
    done: bool,
    pitch0: f64,
    rot: Option<(f64, f64)>,      // (temps, ias) au début de la rotation
    lof: Option<(f64, f64, f64)>, // (temps, ias, assiette) à l'envol
    max_rate: f64,
    max_pitch: f64,
    prev: Option<(f64, f64, f64)>, // (temps, assiette, ias) précédents
}

/// Ce que l'instructeur veut dire tout de suite.
pub enum CoachOut {
    Say(String),
    /// ligne de journal sans voix (données de finale, pour comprendre une approche ratée)
    Log(String),
    DebriefReady,
}

/// Fin de finale sous 500 ft : déconnexion du PA, assiette, vitesse, vario, réduction des gaz et arrondi.
/// Renvoie une phrase courte (ce qui a fait le toucher) et le détail pour le débriefing.
fn flare_analysis(f: &[(f64, f64, f64, f64, f64, f64, bool)], vapp: Option<f64>) -> (Option<String>, Option<Value>) {
    if f.len() < 4 { return (None, None); }
    let at = |h: f64| f.iter().find(|x| x.1 <= h).or(f.last()).copied().unwrap();
    let (p300, p50, last) = (at(300.0), at(50.0), *f.last().unwrap());
    let i300 = f.iter().position(|x| x.1 <= 300.0).unwrap_or(0);
    let low = &f[i300..];
    let pitch_min = low.iter().map(|x| x.4).fold(f64::MAX, f64::min);
    let ias_max = low.iter().map(|x| x.2).fold(f64::MIN, f64::max);
    let vs_min = low.iter().map(|x| x.3).fold(f64::MAX, f64::min);
    let ap_off = f.windows(2).find(|w| w[0].6 && !w[1].6).map(|w| w[1].1)
        .or_else(|| (!f[0].6).then_some(f[0].1));
    let idle = f.iter().find(|x| x.5 < 0.1).map(|x| x.1);
    let flare = last.4 - p50.4;
    let mut bad = vec![];
    if p300.4 - pitch_min > 1.5 { bad.push(format!("le nez a baissé de {:.0}° sous 300 ft", p300.4 - pitch_min)); }
    if ias_max - p300.2 > 7.0 { bad.push(format!("vitesse +{:.0} kt", ias_max - p300.2)); }
    if vs_min < -1000.0 { bad.push(format!("vario jusqu'à {:.0} ft/min", vs_min)); }
    if let Some(v) = vapp { if p50.2 > v + 10.0 { bad.push(format!("{:.0} kt à 50 ft (Vapp {v:.0})", p50.2)); } }
    match idle {
        None => bad.push("gaz pas réduits avant le toucher".into()),
        Some(h) if h > 80.0 => bad.push(format!("gaz réduits trop tôt ({h:.0} ft)")),
        _ => {}
    }
    if flare < 1.0 { bad.push(format!("pas d'arrondi (assiette {:+.1}° sous 50 ft)", flare)); }
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    let json = json!({
        "pa_deconnecte_a_ft": ap_off.map(f64::round), "assiette_300ft": r1(p300.4), "assiette_min_deg": r1(pitch_min),
        "assiette_50ft": r1(p50.4), "assiette_toucher": r1(last.4), "arrondi_deg": r1(flare),
        "ias_300ft": p300.2.round(), "ias_max": ias_max.round(), "ias_50ft": p50.2.round(),
        "vario_max_ft_min": vs_min.round(), "gaz_ralenti_a_ft": idle.map(f64::round), "a_corriger": bad,
    });
    let txt = (!bad.is_empty()).then(|| format!("Fin de finale : {}.", bad.join(", ")));
    (txt, Some(json))
}

fn hhmm(v: Option<f64>, unit: &str) -> String {
    v.map(|x| format!("{x:.0} {unit}")).unwrap_or_else(|| "?".into())
}

impl Coach {
    pub fn new(cfg: LlmCfg, ils: Vec<(String, Vec<Ils>)>, vapp: Option<f64>) -> Result<Coach, String> {
        Ok(Coach {
            brain: Brain::with_system(cfg, SYSTEM.to_string(), "", 900)?,
            flap_limits: vec![], runway_hint: None, next_step: None, procedure: None, checklists: None, meteo: None,
            vapp, ils, start: Instant::now(), samples: VecDeque::new(), last_sample: -1.0,
            gates: vec![], prev_hat: None, final_rwy: None, approach_log: vec![], touchdown: None,
            touchdown_t: 0.0, debrief_done: false, was_airborne: false, max_g: 0.0, radio: serde_json::Value::Null,
            callsign: String::new(), radio_now: Value::Null, transition_ft: None, last_final_log: -10.0, loc_alert: false, planned_rwy: None, ident_alert: false, ident_ok_said: false,
            vr: None, v2: None, takeoff: Takeoff::default(), takeoff_report: None, flare: vec![], flare_report: None,
        })
    }

    /// Aéroport le plus proche (départ ou destination).
    fn airport<'a>(&self, t: &'a Tracker) -> Option<&'a Airport> {
        let s = t.s.as_ref()?;
        match (s.dist_origin_nm, s.dist_dest_nm, t.origin.as_ref(), t.dest.as_ref()) {
            (Some(o), Some(d), Some(oa), Some(da)) => Some(if o < d { oa } else { da }),
            (_, _, Some(oa), None) => Some(oa),
            (_, _, None, Some(da)) => Some(da),
            _ => None,
        }
    }

    fn ils_for(&self, icao: &str, rwy: &str) -> Option<&Ils> {
        self.ils.iter().find(|(i, _)| i == icao)?.1.iter().find(|x| x.runway == rwy)
    }

    /// Géométrie par rapport à la piste en finale.
    fn geometry(&mut self, r: &Raw, apt: &Airport) -> (Option<f64>, Option<f64>, Option<f64>) {
        // piste prévue (autorisée ou en service) si l'avion est grossièrement dans son axe ; sinon la plus proche
        let planned = self.planned_rwy.clone().filter(|p| apt.runway_ends().iter().any(|e| e.name == p.as_str())
            && apt.position_vs_runway(p, r.lat, r.lon).is_some_and(|(d, x)| d > -500.0 && x.abs() < 3000.0 && d < 40000.0));
        // en courte finale et au toucher, on garde la piste de l'approche (pas la parallèle la plus proche)
        let low_final = self.final_rwy.as_ref().filter(|(i, _)| *i == apt.icao && (r.alt_ft - apt.elev_ft) < 500.0)
            .map(|(_, n)| n.clone());
        let rwy = low_final.or(planned).or_else(|| apt.final_runway(r.lat, r.lon, r.hdg_true))
            .or_else(|| self.final_rwy.as_ref().filter(|(i, _)| *i == apt.icao).map(|(_, n)| n.clone()));
        let Some(rwy) = rwy else { return (None, None, None) };
        let Some((dist_m, right_m)) = apt.position_vs_runway(&rwy, r.lat, r.lon) else { return (None, None, None) };
        let angle = self.ils_for(&apt.icao, &rwy).and_then(|i| i.gs_angle).unwrap_or(3.0);
        let target = 50.0 + dist_m.max(0.0) * 3.28084 * angle.to_radians().tan();
        let vdev = (r.alt_ft - apt.elev_ft) - target;
        self.final_rwy = Some((apt.icao.clone(), rwy));
        (Some(dist_m / 1852.0), Some(right_m), Some(vdev))
    }

    /// Appelé deux fois par seconde.
    pub fn update(&mut self, r: &Raw, t: &Tracker) -> Vec<CoachOut> {
        let mut out = vec![];
        let Some(s) = t.s.clone() else { return out };
        let Some(apt) = self.airport(t).cloned() else { return out };
        let now = self.start.elapsed().as_secs_f64();
        let hat = r.alt_ft - apt.elev_ft;
        // géométrie de finale seulement en approche (pas pendant la montée initiale d'un vol aller-retour)
        let (dist_nm, lat_m, vdev) = if s.on_ground || t.phase != crate::tracker::Phase::Approach { (None, None, None) }
                                     else { self.geometry(r, &apt) };
        let smp = Sample {
            t: now, hat, ias: r.ias, gs: s.gs_kt, vs: r.vs_fpm, dist_nm, lat_m, vdev_ft: vdev,
            flaps: r.g("flaps"), gear: r.g("gear_down") > 0.5, ap: r.g("ap_on") > 0.5, at: r.g("at_on") > 0.5,
            g: r.g("gforce"),
        };
        if now - self.last_sample >= 1.0 {
            self.last_sample = now;
            self.samples.push_back(smp.clone());
            while self.samples.len() > 150 { self.samples.pop_front(); }
            if !s.on_ground && hat < 2500.0 && dist_nm.is_some_and(|d| d < 12.0) {
                self.approach_log.push(smp.clone());
            }
        }

        // ---- finale : une ligne de journal toutes les 5 s (modes du PA, NAV1, écarts), pour comprendre une approche
        if !s.on_ground && t.phase == crate::tracker::Phase::Approach && dist_nm.is_some_and(|d| d < 20.0) && now - self.last_final_log >= 5.0 {
            self.last_final_log = now;
            let nav1 = r.g("nav1_freq") / 100.0;
            let st = |v: f64| match v.round() as i64 { 2 => "capté", 1 => "armé", _ => "off" };
            let loc = if r.g("nav1_show_h") > 0.5 { format!("{:+.2}", r.g("nav1_hdef")) } else { "pas de signal".into() };
            let gsd = if r.g("nav1_show_v") > 0.5 { format!("{:+.2}", r.g("nav1_vdef")) } else { "pas de signal".into() };
            out.push(CoachOut::Log(format!(
                "{} {:.1} NM · axe {} · plan {} · {:.0} ft · {:.0} kt · {:+.0} ft/min · cap {:.0} · incl. {:+.0}° · PA {} · LOC {} · G/S {} · NAV1 {nav1:.2} crs {} · station {} · DME {} · relèvement {} · aiguille LOC {loc} · glide {gsd}",
                self.final_rwy.as_ref().map(|(_, n)| n.as_str()).unwrap_or("?"), dist_nm.unwrap_or(0.0),
                lat_m.map(|l| format!("{:.0} m {}", l.abs(), if l > 0.0 { "à droite" } else { "à gauche" })).unwrap_or("?".into()),
                vdev.map(|v| format!("{:+.0} ft", v)).unwrap_or("?".into()),
                r.alt_ft, r.ias, r.vs_fpm, r.hdg_mag, r.g("bank"), if r.g("ap_on") > 0.5 { "on" } else { "off" },
                st(r.g("appr_status")), st(r.g("gs_status")),
                // valeurs que certains avions (787 Magknight) ne remplissent pas : 0 ou 90 fixes → « — »
                if r.g("nav1_crs").abs() < 0.01 { "—".to_string() } else { format!("{:.0}", r.g("nav1_crs")) },
                crate::xplane::nav1_ident(r).unwrap_or_else(|| "non transmise".into()),
                if r.g("nav1_dme_nm") > 0.05 { format!("{:.1} NM", r.g("nav1_dme_nm")) } else { "—".into() },
                { let b = r.g("nav1_rel_brg"); if b.abs() < 0.01 || (b.abs() - 90.0).abs() < 0.01 { "—".to_string() } else { format!("{b:+.0}°") } })));
        }
        // ---- la station reçue par NAV1 n'est pas l'ILS de la piste prévue (même fréquence, autre piste)
        // (piste prévue d'abord : l'alerte doit venir avant la finale, quand NAV1 capte déjà la mauvaise station)
        let ident_rwy = self.planned_rwy.clone().filter(|p| self.ils_for(&apt.icao, p).is_some())
            .or_else(|| self.final_rwy.as_ref().filter(|(i, _)| *i == apt.icao).map(|(_, n)| n.clone()));
        let ident_dist = ident_rwy.as_ref().and_then(|p| apt.position_vs_runway(p, r.lat, r.lon)).map(|(d, x)| d.hypot(x) / 1852.0);
        // après l'alerte, NAV1 reçoit enfin le bon ILS : on le dit (une fois)
        if !s.on_ground && self.ident_alert && !self.ident_ok_said {
            let rwy = ident_rwy.clone().unwrap_or_default();
            let nav1 = r.g("nav1_freq") / 100.0;
            if let (Some(got), Some(want)) = (crate::xplane::nav1_ident(r), self.ils_for(&apt.icao, &rwy).cloned()) {
                let norm = |x: &str| x.replace('-', "").to_uppercase();
                if (nav1 - want.mhz).abs() < 0.01 && !want.ident.is_empty() && norm(&got) == norm(&want.ident) {
                    self.ident_ok_said = true;
                    out.push(CoachOut::Say(format!("NAV1 reçoit maintenant {got}, l'ILS de la {rwy} : c'est bon.")));
                }
            }
        }
        if !s.on_ground && !self.ident_alert && t.phase == crate::tracker::Phase::Approach && ident_dist.or(dist_nm).is_some_and(|d| d < 30.0) {
            let rwy = ident_rwy.unwrap_or_default();
            let nav1 = r.g("nav1_freq") / 100.0;
            if let (Some(got), Some(want)) = (crate::xplane::nav1_ident(r), self.ils_for(&apt.icao, &rwy).cloned()) {
                let norm = |x: &str| x.replace('-', "").to_uppercase();
                if (nav1 - want.mhz).abs() < 0.01 && !want.ident.is_empty() && norm(&got) != norm(&want.ident) {
                    self.ident_alert = true;
                    let other = self.ils.iter().find(|(i, _)| *i == apt.icao)
                        .and_then(|(_, v)| v.iter().find(|x| norm(&x.ident) == norm(&got)).map(|x| x.runway.clone()));
                    out.push(CoachOut::Say(format!("NAV1 reçoit {got}{}, pas {} de la {rwy} : l'ILS risque de te guider \
                        de travers. Passe en approche RNAV, ou surveille l'axe et déconnecte le PA s'il s'écarte.",
                        other.map(|o| format!(" (le localizer de la {o})")).unwrap_or_default(), want.ident)));
                }
            }
        }
        // ---- LOC capté mais l'avion s'écarte de l'axe : NAV1 suit sans doute un autre localizer (même fréquence)
        if !s.on_ground && !self.loc_alert && r.g("appr_status") > 1.5 && dist_nm.is_some_and(|d| (1.0..15.0).contains(&d)) {
            if let Some(l) = lat_m {
                let before = self.samples.iter().rev().find(|x| now - x.t >= 10.0).and_then(|x| x.lat_m);
                let growing = before.is_some_and(|b| l.abs() > b.abs() + 100.0);
                let needle_centered = r.g("nav1_show_h") > 0.5 && r.g("nav1_hdef").abs() < 0.5;
                if l.abs() > 300.0 && (growing || needle_centered) {
                    self.loc_alert = true;
                    let rwy = self.final_rwy.as_ref().map(|(_, n)| n.clone()).unwrap_or_default();
                    let freq = self.ils_for(&apt.icao, &rwy).map(|i| i.mhz);
                    let other = freq.and_then(|f| self.ils.iter().find(|(i, _)| *i == apt.icao)
                        .and_then(|(_, v)| v.iter().find(|x| x.runway != rwy && (x.mhz - f).abs() < 0.01)).map(|x| x.runway.clone()));
                    let why = match (other, freq) {
                        (Some(o), Some(f)) => format!("NAV1 suit sans doute le localizer de la {o} (même fréquence {f:.2})"),
                        _ => "NAV1 ne suit pas le localizer de cette piste".into(),
                    };
                    out.push(CoachOut::Say(format!("LOC capté mais l'avion s'écarte de l'axe ({:.0} m {}) : {why}. \
                        Déconnecte le PA et rejoins l'axe à vue, ou remets les gaz et fais l'approche RNAV.",
                        l.abs(), if l > 0.0 { "à droite" } else { "à gauche" })));
                }
            }
        }

        // ---- portes de stabilisation 1000 / 500 ft
        if !s.on_ground && r.vs_fpm < -100.0 && dist_nm.is_some() {
            if let Some(prev) = self.prev_hat {
                for gate in [1000.0, 500.0] {
                    if prev > gate && hat <= gate && !self.gates.iter().any(|(g, _)| *g == gate as u32) {
                        let msg = self.gate_check(gate, &smp);
                        self.gates.push((gate as u32, msg.clone()));
                        out.push(CoachOut::Say(msg));
                    }
                }
            }
        }
        self.prev_hat = Some(hat);

        // ---- décollage : rotation, envol, assiette, 400 ft
        if let Some(m) = self.takeoff_tick(r, &s, t, now, hat) { out.push(CoachOut::Say(m)); }
        // ---- fin de finale : hauteur radio, assiette, vitesse, gaz (pour expliquer le toucher)
        let agl = r.agl_m * 3.28084;
        if t.been_airborne && !s.on_ground && t.phase == crate::tracker::Phase::Approach && agl < 500.0 && self.touchdown.is_none() {
            self.flare.push((now, agl, r.ias, r.vs_fpm, r.g("pitch"), r.g("throttle"), r.g("ap_on") > 0.5));
        } else if !s.on_ground && agl > 700.0 {
            self.flare.clear();
        }

        // ---- remise de gaz ou nouveau décollage : on réarme l'analyse
        if !s.on_ground && r.vs_fpm > 800.0 && hat > 1200.0 && (self.debrief_done || !self.gates.is_empty()) {
            if self.touchdown.is_none() {
                out.push(CoachOut::Say("Remise de gaz : bonne décision.".into()));
            }
            self.reset();
        }

        // ---- toucher
        if !s.on_ground {
            // vraiment en vol (pas un rebond pendant la rotation) : au-dessus de 300 ft
            if hat > 300.0 { self.was_airborne = true; }
            self.max_g = 0.0;
        } else if self.was_airborne && self.touchdown.is_none() {
            self.max_g = self.max_g.max(smp.g);
            let last_air = self.samples.iter().rev().find(|x| x.hat > 0.0 && x.vs < 0.0);
            let vs_td = last_air.map(|x| x.vs).unwrap_or(r.vs_fpm).min(r.vs_fpm.min(0.0));
            // la piste prévue si l'avion s'y trouve (pas une piste parallèle choisie par le cap)
            let on_planned = self.planned_rwy.clone()
                .filter(|p| apt.position_vs_runway(p, r.lat, r.lon).is_some_and(|(d, x)| d > -300.0 && x.abs() < 120.0));
            let rwy = on_planned.map(|p| (apt.icao.clone(), p)).or_else(|| self.final_rwy.clone());
            if let Some(x) = &rwy { self.final_rwy = Some(x.clone()); }
            let pos = rwy.as_ref().and_then(|(_, n)| apt.position_vs_runway(n, r.lat, r.lon));
            let verdict = match -vs_td {
                v if v < 100.0 => "très doux (attention à ne pas flotter : la piste défile)",
                v if v < 300.0 => "bon",
                v if v < 600.0 => "ferme",
                _ => "DUR (au-delà de 600 ft/min : inspection de l'avion)",
            };
            let short = verdict.split(" (").next().unwrap_or(verdict);
            let mut msg = format!("Toucher {:.0} ft/min, {short}.", -vs_td);
            let (flare_txt, flare_json) = flare_analysis(&self.flare, self.vapp);
            self.flare_report = flare_json;
            // explication courte seulement si le toucher n'est pas bon (le détail va au débriefing)
            if -vs_td >= 300.0 { if let Some(f) = flare_txt { msg += &format!(" {f}"); } }
            if let Some((d, _)) = pos {
                if -d > 900.0 { msg += " Toucher long."; }
                if -d < 150.0 { msg += " Toucher très court."; }
            }
            self.touchdown = Some(json!({
                "vario_ft_min": vs_td.round(), "vitesse_kt": r.ias.round(), "jugement": verdict,
                "distance_apres_seuil_m": pos.map(|(d, _)| (-d).round()),
                "ecart_axe_m": pos.map(|(_, x)| (x * 10.0).round() / 10.0),
                "piste": rwy.map(|(_, n)| n), "facteur_charge_g": (self.max_g * 100.0).round() / 100.0,
            }));
            self.touchdown_t = now;
            out.push(CoachOut::Say(msg));
        }
        if self.touchdown.is_some() && !self.debrief_done && s.on_ground
            && (s.gs_kt < 40.0 || now - self.touchdown_t > 25.0) {
            self.debrief_done = true;
            out.push(CoachOut::DebriefReady);
        }
        out
    }

    /// Décollage : vitesse et rythme de la rotation, assiette à l'envol (risque de toucher la queue), assiette
    /// maximale, vitesse et vario à 400 ft. Un message court à 400 ft ; le détail va au débriefing.
    fn takeoff_tick(&mut self, r: &Raw, s: &crate::tracker::State, t: &Tracker, now: f64, hat: f64) -> Option<String> {
        let pitch = r.g("pitch");
        let tk = &mut self.takeoff;
        if tk.done { return None; }
        if !tk.started {
            if s.on_ground && s.gs_kt > 40.0 && !t.been_airborne {
                *tk = Takeoff { started: true, pitch0: pitch, prev: Some((now, pitch, r.ias)), ..Default::default() };
            }
            return None;
        }
        if s.on_ground && tk.lof.is_none() {
            // décollage interrompu
            if s.gs_kt < 30.0 { *tk = Takeoff::default(); return None; }
            if tk.rot.is_none() {
                if pitch > tk.pitch0 + 1.5 {
                    // début de la rotation : entre l'échantillon précédent et celui-ci, quand l'assiette a commencé à monter
                    let (pt, pp, pi) = tk.prev.unwrap_or((now, tk.pitch0, r.ias));
                    let k = if pitch > pp { ((tk.pitch0 + 0.3 - pp) / (pitch - pp)).clamp(0.0, 1.0) } else { 1.0 };
                    tk.rot = Some((pt + k * (now - pt), pi + k * (r.ias - pi)));
                } else { tk.pitch0 = tk.pitch0.min(pitch); }
            }
        }
        if let (Some((pt, pp, _)), Some(_)) = (tk.prev, tk.rot) {
            if now > pt && tk.lof.is_none_or(|l| now - l.0 < 4.0) { tk.max_rate = tk.max_rate.max((pitch - pp) / (now - pt)); }
        }
        tk.prev = Some((now, pitch, r.ias));
        if tk.rot.is_some() { tk.max_pitch = tk.max_pitch.max(pitch); }
        if !s.on_ground && tk.lof.is_none() {
            if tk.rot.is_none() { tk.rot = Some((now, r.ias)); }
            tk.lof = Some((now, r.ias, pitch));
        }
        let (Some((rt, rias)), Some((lt, lias, lpitch))) = (tk.rot, tk.lof) else { return None };
        if hat < 400.0 { return None; }
        tk.done = true;
        let rate = (lpitch - tk.pitch0) / (lt - rt).max(0.5);
        let mut bad = vec![];
        let mut txt = format!("rotation à {rias:.0} kt");
        if let Some(vr) = self.vr {
            if rias < vr - 5.0 { txt += &format!(" (VR {vr:.0} : trop tôt)"); bad.push("rotation avant VR"); }
            else if rias > vr + 10.0 { txt += &format!(" (VR {vr:.0} : un peu tard)"); }
            else { txt += &format!(" (VR {vr:.0})"); }
        }
        txt += &format!(", {}°/s", format!("{rate:.1}").replace('.', ","));
        if rate > 3.5 { txt += " (trop rapide : vise 2 à 3°/s)"; bad.push("rotation trop rapide"); }
        else if rate < 1.5 { txt += " (lente)"; }
        txt += &format!(", envol à {lpitch:.0}° et {lias:.0} kt");
        if lpitch >= 10.0 { txt += " (assiette forte au sol : risque de toucher la queue)"; bad.push("risque de toucher la queue"); }
        txt += &format!(", assiette max {:.0}°", tk.max_pitch);
        if tk.max_pitch > 18.0 { txt += " (trop forte : 15° environ)"; bad.push("assiette trop forte"); }
        txt += &format!(" ; à 400 ft : {:.0} kt, {:+.0} ft/min", r.ias, r.vs_fpm);
        if let Some(v2) = self.v2 {
            if r.ias < v2 - 2.0 { txt += &format!(" (sous V2 {v2:.0} : baisse le nez)"); bad.push("vitesse sous V2"); }
            else if r.ias > v2 + 25.0 { txt += &format!(" (V2+{:.0} : assiette un peu faible, vise V2+10 à 15)", r.ias - v2); }
        }
        if r.vs_fpm > 4000.0 { txt += " (montée très raide)"; }
        self.takeoff_report = Some(json!({
            "vitesse_rotation_kt": rias.round(), "vr_annoncee": self.vr, "rotation_deg_par_s": (rate * 10.0).round() / 10.0,
            "rotation_max_deg_par_s": (tk.max_rate * 10.0).round() / 10.0,
            "assiette_envol_deg": (lpitch * 10.0).round() / 10.0, "vitesse_envol_kt": lias.round(),
            "assiette_max_deg": (tk.max_pitch * 10.0).round() / 10.0,
            "vitesse_400ft_kt": r.ias.round(), "v2_annoncee": self.v2, "vario_400ft": r.vs_fpm.round(),
            "a_corriger": bad,
        }));
        Some(format!("{} : {txt}.", if bad.is_empty() { "Bon décollage" } else { "Décollage" }))
    }

    fn gate_check(&self, gate: f64, x: &Sample) -> String {
        let mut bad = vec![];
        if let Some(v) = self.vapp {
            if x.ias < v - 5.0 { bad.push(format!("vitesse {:.0} kt, trop lent (Vapp {v:.0})", x.ias)); }
            if x.ias > v + 15.0 { bad.push(format!("vitesse {:.0} kt, trop rapide (Vapp {v:.0})", x.ias)); }
        }
        if x.vs < -1000.0 { bad.push(format!("vario {:.0} ft/min (max 1000)", x.vs)); }
        if let Some(d) = x.vdev_ft {
            if d.abs() > 150.0 { bad.push(format!("{:.0} ft {} du plan", d.abs(), if d > 0.0 { "au-dessus" } else { "en dessous" })); }
        }
        if let Some(l) = x.lat_m {
            if l.abs() > 60.0 { bad.push(format!("{:.0} m {} de l'axe", l.abs(), if l > 0.0 { "à droite" } else { "à gauche" })); }
        }
        if !x.gear { bad.push("train non sorti".into()); }
        if crate::copilot::flap_deg(x.flaps) < 25.0 { bad.push(format!("volets pas en configuration atterrissage (volets {})", crate::copilot::flap_deg(x.flaps))); }
        let target_vs = x.gs * 5.3;
        let base = format!("{gate:.0} ft : ");
        if bad.is_empty() {
            let _ = target_vs;
            format!("{base}stabilisé.")
        } else {
            let advice = if gate <= 500.0 { " → REMISE DE GAZ." } else { " → corrige." };
            format!("{base}NON stabilisée : {}.{advice}", bad.join(", "))
        }
    }

    /// Données transmises à l'IA pour une question ou un débriefing.
    fn data(&self, r: &Raw, t: &Tracker) -> Value {
        let apt = self.airport(t);
        let rwy = self.final_rwy.as_ref().map(|(_, n)| n.clone()).or_else(|| self.runway_hint.clone());
        let ils = match (apt, &rwy) { (Some(a), Some(n)) => self.ils_for(&a.icao, n).cloned(), _ => None };
        let all_ils: Vec<Value> = apt.and_then(|a| self.ils.iter().find(|(i, _)| *i == a.icao))
            .map(|(_, v)| v.iter().map(|i| json!({"piste": i.runway, "freq": i.mhz, "ident": i.ident,
                "course_vraie": i.course_true.round()})).collect()).unwrap_or_default();
        let nav1 = r.g("nav1_freq") / 100.0;
        let nav1_txt = if (108.0..118.0).contains(&nav1) { format!("{nav1:.2}") } else { "illisible (valeur impossible lue dans X-Plane)".into() };
        let last = self.samples.back();
        let trend: Vec<Value> = self.samples.iter().rev().step_by(10).take(9).map(|x| json!({
            "il_y_a_s": (self.start.elapsed().as_secs_f64() - x.t).round(),
            "hauteur_piste_ft": x.hat.round(), "ias": x.ias.round(), "vario": x.vs.round(),
            "ecart_axe_m": x.lat_m.map(|v| v.round()), "ecart_plan_ft": x.vdev_ft.map(|v| v.round()),
            "dist_nm": x.dist_nm.map(|d| (d * 10.0).round() / 10.0), "pa": x.ap, "at": x.at,
        })).collect();
        json!({
            "vol": t.summary(),
            "indicatif_radio": self.callsign,
            "radio_en_cours": self.radio_now,
            "decollage": self.takeoff_report,
            "fin_de_finale_sous_500ft": self.flare_report,
            "altitude_transition_ft": self.transition_ft,
            "vapp_annoncee": self.vapp,
            "piste_prevue": self.runway_hint,
            "autorisations_recues": serde_json::to_value(&t.clr).unwrap_or_default(),
            "prochaine_communication_radio": self.next_step,
            "procedure_et_contraintes": self.procedure,
            "checklists_copilote": self.checklists,
            "meteo_atis": self.meteo,
            "feux": { "anticollision": r.g("lt_beacon") > 0.5, "roulage": r.g("lt_taxi") > 0.5,
                      "atterrissage": r.g("lt_landing") > 0.5, "strobes": r.g("lt_strobe") > 0.5 },
            "volets": {
                "position_actuelle": crate::copilot::flap_deg(r.g("flaps")),
                "ias": r.ias.round(),
                "limites_plaquette": self.flap_limits.iter().map(|(c, v)| json!({"cran": c, "vitesse_max_kt": v})).collect::<Vec<_>>(),
                "crans_permis_maintenant": self.flap_limits.iter().filter(|(_, v)| r.ias <= *v).map(|(c, _)| c.clone()).collect::<Vec<_>>(),
            },
            "aeroport": apt.map(|a| json!({"icao": a.icao, "nom": a.name, "altitude_ft": a.elev_ft})),
            "piste_en_finale": rwy,
            "geometrie": last.map(|x| json!({
                "distance_seuil_nm": x.dist_nm.map(|d| (d * 10.0).round() / 10.0),
                "ecart_axe_m (positif = à droite)": x.lat_m.map(|v| v.round()),
                "ecart_plan_ft (positif = au-dessus)": x.vdev_ft.map(|v| v.round()),
                "hauteur_au_dessus_piste_ft": x.hat.round(),
                "vario_cible_3deg": (x.gs * 5.3).round(),
            })),
            "ils_de_la_piste": ils.map(|i| json!({"freq": i.mhz, "ident": i.ident, "course_vraie": i.course_true.round(),
                                                   "pente": i.gs_angle})),
            "ils_de_l_aeroport": all_ils,
            "instruments_xplane": {
                "nav1_freq": nav1_txt, "nav1_course": r.g("nav1_crs").round(),
                "loc_points": if r.g("nav1_show_h") > 0.5 { json!((r.g("nav1_hdef") * 100.0).round() / 100.0) } else { json!("pas de signal") },
                "glide_points": if r.g("nav1_show_v") > 0.5 { json!((r.g("nav1_vdef") * 100.0).round() / 100.0) } else { json!("pas de signal") },
                "pilote_auto": r.g("ap_on") > 0.5, "auto_manette": r.g("at_on") > 0.5,
                "mode_APP_loc (0 off,1 armé,2 capturé)": r.g("appr_status"), "glide (0 off,1 armé,2 capturé)": r.g("gs_status"),
                "altitude_affichee_mcp_ft": r.g("ap_alt_dial").round(),
                "modes_verticaux (0 off,1 armé,2 actif)": {
                    "ALT_maintien": r.g("alt_hold_status"), "VS": r.g("vs_status"), "FLCH_vitesse": r.g("flch_status"),
                    "VNAV": r.g("vnav_status") },
                "nav1_station_captee": crate::xplane::nav1_ident(r), "nav1_dme_nm": r.g("nav1_dme_nm"),
                "volets": crate::copilot::flap_deg(r.g("flaps")), "train_sorti": r.g("gear_down") > 0.5,
                "aerofreins": (r.g("speedbrake") * 100.0).round() / 100.0, "manette": (r.g("throttle") * 100.0).round(),
                "assiette": (r.g("pitch") * 10.0).round() / 10.0, "inclinaison": r.g("bank").round(),
                "vent_mag": format!("{:03.0}/{:.0} kt", r.g("wind_dir_mag"), r.g("wind_kt")),
            },
            "tendance (du plus récent au plus ancien)": trend,
        })
    }

    pub fn ask(&mut self, question: &str, r: &Raw, t: &Tracker) -> Result<String, String> {
        // essai radio : pas besoin de l'IA
        if is_radio_check(question) { return Ok("5 sur 5.".into()); }
        let d = self.data(r, t);
        let user = format!("DONNÉES:\n{}\n\nQUESTION DU PILOTE: {question}\n(Réponds en 30 mots au plus.)",
                           serde_json::to_string_pretty(&d).unwrap());
        self.brain.ask_text(&user, &format!("QUESTION DU PILOTE: {question}")).map(|a| brief(&a, 260))
    }

    pub fn debrief(&mut self, r: &Raw, t: &Tracker) -> Result<String, String> {
        let log: Vec<Value> = self.approach_log.iter().enumerate()
            .filter(|(i, x)| i % 5 == 0 || x.hat < 300.0)
            .map(|(_, x)| json!({
                "hauteur_ft": x.hat.round(), "dist_nm": x.dist_nm.map(|d| (d * 10.0).round() / 10.0),
                "ias": x.ias.round(), "vario": x.vs.round(), "cible_vario": (x.gs * 5.3).round(),
                "ecart_axe_m": x.lat_m.map(|v| v.round()), "ecart_plan_ft": x.vdev_ft.map(|v| v.round()),
                "volets": crate::copilot::flap_deg(x.flaps), "train": x.gear, "pa": x.ap, "at": x.at,
            })).collect();
        let d = json!({
            "vapp_annoncee": self.vapp,
            "portes": self.gates.iter().map(|(g, m)| json!({"porte_ft": g, "resultat": m})).collect::<Vec<_>>(),
            "toucher": self.touchdown,
            "journal_approche": log,
            "autorisations_atc": serde_json::to_value(&t.clr).unwrap_or_default(),
            "incidents_du_vol": t.incidents,
            "radio_du_vol": self.radio,
            "instruments_maintenant": self.data(r, t)["instruments_xplane"].clone(),
        });
        let user = format!("DÉBRIEFING de l'approche et de l'atterrissage qui viennent d'avoir lieu.\nDONNÉES:\n{}",
                           serde_json::to_string_pretty(&d).unwrap());
        self.brain.ask_text(&user, "DÉBRIEFING demandé (approche et atterrissage)")
    }

    /// Réarme l'analyse (nouveau tour de piste, nouvelle approche).
    pub fn reset(&mut self) {
        self.gates.clear();
        self.approach_log.clear();
        self.touchdown = None;
        self.debrief_done = false;
        self.was_airborne = false;
        self.final_rwy = None;
        self.loc_alert = false;
        self.ident_alert = false;
        self.ident_ok_said = false;
    }

    pub fn summary_line(&self) -> String {
        format!("Vapp : {} | portes : {} | toucher : {}", hhmm(self.vapp, "kt"),
                if self.gates.is_empty() { "aucune".into() } else { self.gates.iter().map(|(g, _)| g.to_string()).collect::<Vec<_>>().join(", ") },
                if self.touchdown.is_some() { "enregistré" } else { "-" })
    }
}

/// Explication immédiate d'une faute, par l'instructeur : une phrase, la règle à retenir.
pub fn explain_incident(kind: &str) -> &'static str {
    match kind {
        "incursion_de_piste" => "Incursion de piste : n'entre sur la piste qu'après « alignez-vous » ou « autorisé décollage ».",
        "roulage_sans_autorisation" => "Ne roule qu'après « repoussage approuvé » ou « roulez ».",
        "decollage_sans_autorisation" => "Ne mets les gaz qu'après « autorisé décollage ».",
        "depassement_altitude" => "Altitude : affiche au MCP l'altitude autorisée dès la clairance.",
        "atterrissage_sans_autorisation" => "Sans « autorisé atterrissage » à 500 ft : remise de gaz.",
        _ => "On en reparle au débriefing.",
    }
}

/// « Tu me copies ? », « essai radio », « top top top » : simple vérification de liaison.
pub fn is_radio_check(q: &str) -> bool {
    let q = q.to_lowercase();
    let q = q.trim().trim_end_matches(['?', '.', '!', ' ']);
    ["tu me copies", "tu me reçois", "tu m'entends", "vous me recevez", "essai radio", "radio check", "top top", "test radio"]
        .iter().any(|k| q.contains(k)) && q.split_whitespace().count() <= 8
}

/// Coupe une réponse trop longue à la dernière phrase complète sous `max` caractères, sans mise en forme.
/// La formulation correcte entre guillemets (« … »), si elle existe, est toujours gardée.
pub fn brief(text: &str, max: usize) -> String {
    let t: String = text.replace("**", "").replace('\n', " ").split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= max { return t; }
    if let (Some(a), Some(b)) = (t.rfind('«'), t.rfind('»')) {
        if a < b {
            let quote = &t[a..b + '»'.len_utf8()];
            let head = brief(&t[..a], max.saturating_sub(quote.chars().count() + 1).max(40));
            let head = head.trim_end_matches(['…', ':', ' ']);
            return format!("{head} {quote}");
        }
    }
    let cut: String = t.chars().take(max).collect();
    match cut.rfind(['.', '!', '?']) {
        Some(i) if i > max / 3 => cut[..=i].to_string(),
        _ => format!("{}…", cut.trim_end()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bref() {
        assert!(is_radio_check("tu me copies?"));
        assert!(is_radio_check("top top top."));
        assert!(!is_radio_check("est-ce que tu me copies la fréquence de l'ILS de la 06R pour l'approche ?"));
        let long = "Oui. ".repeat(10) + &"Phrase longue sans fin ".repeat(30);
        assert!(brief(&long, 100).chars().count() <= 101);
        assert_eq!(brief("**Train** sorti.\nVolets 5.", 200), "Train sorti. Volets 5.");
        let r = brief(&("Il manque la position. ".to_string() + &"Explication inutile très longue. ".repeat(10) + "« Sol, TN7, au parking, demande roulage »"), 120);
        assert!(r.starts_with("Il manque la position.") && r.ends_with("« Sol, TN7, au parking, demande roulage »"), "{r}");
    }
}

#[cfg(test)]
mod flare_tests {
    use super::flare_analysis;
    #[test]
    fn fin_de_finale_qui_pique() {
        // vol du 24/11 : stable à 145 kt et -750 ft/min, puis le nez baisse, +20 kt, -1400 ft/min, gaz non réduits
        let mut f = vec![];
        for (i, h) in [480.0, 420.0, 360.0, 300.0, 250.0, 190.0, 120.0, 60.0, 30.0, 10.0].iter().enumerate() {
            let k = i as f64;
            let dive = *h < 300.0;
            f.push((k, *h, if dive { 145.0 + (300.0 - h) / 12.0 } else { 145.0 }, if dive { -1400.0 } else { -750.0 },
                    if dive { 0.5 } else { 2.5 }, 0.6, *h > 400.0));
        }
        let (txt, json) = flare_analysis(&f, Some(150.0));
        let txt = txt.unwrap();
        assert!(txt.contains("le nez a baissé de 2°"), "{txt}");
        assert!(txt.contains("vitesse +2"), "{txt}");
        assert!(txt.contains("vario jusqu'à -1400"), "{txt}");
        assert!(txt.contains("gaz pas réduits"), "{txt}");
        assert!(txt.contains("pas d'arrondi"), "{txt}");
        assert_eq!(json.unwrap()["pa_deconnecte_a_ft"], 360.0);
    }
    #[test]
    fn fin_de_finale_propre() {
        let f: Vec<_> = [450.0, 350.0, 250.0, 150.0, 80.0, 50.0, 30.0, 15.0, 5.0].iter().enumerate()
            .map(|(i, h)| (i as f64, *h, 148.0, if *h < 40.0 { -250.0 } else { -720.0 },
                           if *h < 40.0 { 2.5 + (40.0 - h) / 10.0 } else { 2.5 }, if *h < 35.0 { 0.0 } else { 0.5 }, *h > 300.0))
            .collect();
        let (txt, _) = flare_analysis(&f, Some(150.0));
        assert!(txt.is_none(), "{txt:?}");
    }
}
