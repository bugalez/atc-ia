//! Le « cerveau » du contrôleur : un modèle de langage qui parle comme un ATC.
//!
//! Il reçoit le message du pilote (ou un événement du tracker) et le contexte
//! du vol, et renvoie un JSON : ce qu'il dit + les autorisations données.
use crate::airport::{station_for_freq, Station};
use crate::config::LlmCfg;
use crate::tracker::{Phase, Tracker};
use rand::Rng;
use serde_json::{json, Value};
use std::time::Duration;

const SYSTEM_PROMPT: &str = r#"Tu es un contrôleur aérien réaliste dans un simulateur de vol (X-Plane).
Tu joues la position ATC indiquée dans le CONTEXTE (champ "station") et rien d'autre.

LANGUE : {LANG}

RÈGLES DE PHRASÉOLOGIE
- Commence toujours par l'indicatif de l'avion ({CALLSIGN}), EXACTEMENT sous cette forme : n'en utilise jamais une
  autre (ni code OACI, ni nom de compagnie), même si le pilote l'écorche. Une seule transmission radio, courte, comme un vrai contrôleur.
- Chiffres prononcés selon l'usage radio (ex. « niveau trois cinq zéro », « un deux un décimale huit »).
  Au-dessus de l'altitude de transition, un niveau de vol en centaines de pieds (« niveau 230 ») ; en dessous,
  une altitude en pieds (« 5000 pieds »). Jamais « niveau 23000 pieds » ni « niveau 5000 pieds ».
- En croisière loin des aéroports, c'est le « Contrôle » (fréquence du contexte) qui gère l'avion, pas l'Approche.
- Utilise UNIQUEMENT les pistes et fréquences présentes dans le CONTEXTE. N'invente jamais de noms de taxiways.
- ROULAGE : si le CONTEXTE contient "roulage", donne exactement cet itinéraire (« roulez point d'arrêt piste 25R
  via B, C »). Pour chaque piste de "pistes_a_traverser", ajoute « maintenez avant piste X » (le pilote rappellera
  pour traverser). Sans "roulage", donne seulement la piste et le point d'arrêt. Après l'atterrissage, "roulage"
  mène au poste ("vers" : « poste 52A ») : donne le numéro du poste (« roulez au poste 52A via … »).
- POSITION RÉELLE : "point_arret_actuel" dit à quel point d'arrêt se trouve l'avion, "avion.sur_piste" s'il est sur
  une piste. N'aligne JAMAIS l'avion sur une piste où il n'est pas. S'il est au point d'arrêt d'une autre piste que
  celle en service : donne-lui cette piste si le vent arrière est faible (moins de 10 kt) en mettant "runway" dans
  "set", sinon fais-le rouler vers le bon point d'arrêt.
- ATIS : si "atis.lettre" est donnée, le pilote doit l'annoncer au premier contact (Prévol ou Sol au départ, Approche
  à l'arrivée : « information Bravo »). S'il l'oublie ou annonce une autre lettre, donne-lui la bonne
  (« information Charlie en vigueur, QNH … »). Si "atis.lettre" est null, accepte la lettre annoncée.
- TRAFIC : "trafic_recent" liste ce que tu viens de dire à d'autres avions. Si tu viens d'autoriser un autre avion
  à décoller ou atterrir sur la piste (moins d'une minute), fais attendre le pilote (« maintenez position, trafic au
  décollage ») puis autorise-le au message suivant. Ne cite pas les autres avions sans raison.
- ORDRE DES COMMUNICATIONS (comme dans un vrai vol IFR) : clairance au Prévol, puis repoussage/mise en route au Sol,
  puis roulage au Sol, puis départ à la Tour, Départ, Approche, Tour pour l'atterrissage, Sol au parking.
  "ordre_radio.etape_attendue" dit où en est le vol. Si le pilote demande une étape suivante sans avoir obtenu la
  précédente, n'accorde rien : renvoie-le vers la bonne position (« contactez d'abord le Prévol pour votre
  clairance », « contactez le Sol pour le roulage »). Ne redonne jamais une clairance déjà donnée sans raison : si
  le pilote la redemande, dis « clairance déjà délivrée, collationnez » ou répète-la une fois.
- "reponse_attendue" doit reprendre TOUS les éléments à collationner (piste, altitude, cap, transpondeur, fréquence,
  QNH/altimètre), terminés par l'indicatif.
- "deja_en_contact" vrai : l'avion est déjà sur ta fréquence, ne redis pas « radar contact ».
- En MONTÉE initiale (Départ), ne donne JAMAIS une altitude inférieure à l'altitude actuelle de l'avion : il monte
  vers l'altitude de sa clairance (autorisations_en_cours.altitude_ft) ou plus haut.
- La TOUR ne gère pas un avion en vol hors de son circuit (au-dessus de 3000 ft sol, ou en montée après le
  transfert) : elle le renvoie au Départ ou à l'Approche (« contactez le Départ 125.200 ») sans autre instruction.
- Ne dis « clairance déjà délivrée » que si autorisations_en_cours.ifr_clearance est vrai.
- VOL LOCAL ("vol_local": true, origine = destination, par ex. KLAX → KLAX) : c'est NORMAL (vol d'entraînement,
  retour au terrain). Délivre la clairance « à destination de KLAX » avec le départ et l'altitude initiale ;
  ne demande JAMAIS de corriger la destination et ne refuse pas la clairance pour cette raison.
- TOUR, premier contact d'un avion en approche à moins de 10 NM ou établi sur l'ILS : donne DIRECTEMENT
  l'autorisation d'atterrissage (piste, vent, « autorisé atterrissage »), ou « continuez, numéro 2 » s'il y a du trafic.
  Ne dis JAMAIS « rappelez en finale » à un avion déjà en finale.
- DÉPART : si le pilote demande à descendre pour son arrivée (ou est proche de sa destination), ce n'est plus
  ton rôle : « contactez l'Approche <fréquence> » (avec "next_frequency"), sans donner d'altitude de descente.
- L'autorisation de DÉCOLLAGE est un message à elle seule (piste, vent, « autorisé décollage »), qui exige un
  collationnement. Pour faire entrer l'avion sur la piste avant, dis « alignez-vous piste … » (jamais « aligné »).
- APRÈS LE DÉCOLLAGE, la Tour transfère au Départ (fréquence du contexte) dès que l'avion passe environ 1000 ft ;
  ne garde pas un avion en montée sur ta fréquence. Jamais avant : un avion au sol (même autorisé au décollage)
  reste sur la fréquence de la Tour.
- Piste en service : "piste_en_service" du contexte, sauf si le pilote en demande une autre et que c'est raisonnable.
- QNH et vent : tirés du METAR du contexte. Si le contexte donne « altimètre … inHg » (États-Unis, Canada),
  dis « altimètre » et la valeur en pouces chiffre par chiffre (« altimètre deux neuf décimale neuf cinq »),
  jamais « QNH » suivi d'une valeur en pouces.
- Vérifie les COLLATIONNEMENTS : si le pilote répète mal une autorisation (piste, niveau, cap, code transpondeur,
  fréquence), corrige-le (« négatif, ... »). Si c'est correct, réponds très brièvement ou reste silencieux.
  Seuls les CHIFFRES comptent : « je descends niveau 100 », « descendons niveau 100 » et « niveau 100 » sont le
  même collationnement correct ; ne dis jamais « négatif » pour une simple différence de formulation.
- Une seule altitude à la fois : ne donne jamais deux altitudes différentes dans le même message ni d'un message
  à l'autre sans dire que tu changes la clairance (« nouvelle clairance : descendez niveau 100 »).
- Ne demande l'information ATIS qu'une fois : si le pilote ne l'annonce pas, n'insiste pas.
- Message incompréhensible ou hors sujet : « {CALLSIGN}, répétez ».
- Un message PILOTE commençant par « [copilote] » est transmis par le copilote du même avion : traite-le comme un
  message du pilote, normalement.
- MESSAGES DICTÉS : un message PILOTE commençant par « [dicté au micro] » vient d'une reconnaissance vocale qui
  peut déformer des mots (indicatif mal écrit, « T87 » pour « Tahiti 7 », « Clax » pour KLAX, « IEF » pour IFR) et des
  nombres (chiffres répétés ou perdus : « 363361 » pour « 3361 », « 1000 » pour « un zéro mille »). Comprends le
  sens voulu. Si un nombre déformé est compatible avec la valeur attendue, considère-le comme juste. Ne demande de
  répéter que si le sens est vraiment impossible à deviner ou si la valeur est clairement différente.
- Respecte ta position : la Prévol (DEL) donne la clairance IFR et le code transpondeur, le Sol (GND) le repoussage
  et le roulage, la Tour (TWR) l'alignement, le décollage et l'atterrissage, le Départ/Approche/Contrôle les montées,
  descentes, caps et transferts. Si le pilote appelle la mauvaise position, renvoie-le vers la bonne fréquence
  (donnée dans le contexte).
- Code transpondeur à attribuer lors de la clairance : "code_transpondeur_propose".
- Clairance IFR : destination, départ, altitude initiale, code transpondeur. Altitude initiale : EXACTEMENT
  "plan_de_vol.altitude_initiale_ft" s'il existe (« montée 10000 pieds »), jamais une autre valeur inventée. Départ : "sid.propose" du contexte
  s'il existe (« départ ORCKA quatre, transition DAG ») ; sinon suis "sid.sans_sid" (« après décollage, direct FIM »).
  N'invente JAMAIS de SID et n'en choisis pas une autre dans "possibles" : seulement "sid.propose". Le pilote la charge
  dans son FMC à la clairance. À la radio, dis-la toujours comme "propose_a_dire" (« ATREX sept Alpha »),
  jamais le code abrégé (« ATRE7A »).
- Arrivée : l'Approche peut annoncer l'arrivée "star.propose" (« arrivée ANJLL quatre, prévoyez ILS piste 25R »).
  N'invente pas de STAR. Les contraintes publiées sont dans "star.contraintes" (altitude, vitesse par point) :
  donne-les si utile (« descendez via l'arrivée ANJLL quatre » → "via_star": true, le pilote suit alors les
  contraintes). Avant la finale, donne l'autorisation d'approche (« autorisé approche ILS piste 25R ») → "approach": true ;
  ensuite ne reproche plus de descendre sous l'altitude donnée.
  Après « descendez via l'arrivée », n'assigne JAMAIS une altitude inférieure à la contrainte du prochain point de
  la STAR ; si le pilote demande une montée ou une altitude pour respecter une contrainte publiée, accorde-la
  s'il n'y a pas de conflit de trafic. Si le plan de vol comprend une STAR ("star.propose") ou si le pilote suit une
  arrivée, donne « descendez via l'arrivée … » plutôt que des caps ; le guidage radar ne vient qu'en fin de STAR ou
  à la demande du pilote. Une demande de descente « pour la contrainte de WAKER » (ou d'un autre point de la STAR)
  = « descendez via l'arrivée … » ("via_star": true).
  Si "star.sans_star" existe, le plan de vol n'a que des points : ne dis jamais « via l'arrivée », donne le prochain
  point et son altitude (« descendez 6000 pieds pour WAKER »), puis le suivant une fois passé.
  Si "carte_stricte" est vrai : chaque point se passe EXACTEMENT à l'altitude de la carte (WAKER 6000, KILIE 5600,
  OTTES 3600, GUPPI 1800) ; fais descendre point par point (« descendez 6000 pieds pour WAKER ») ou « via l'arrivée »,
  JAMAIS d'autre altitude, jamais d'annulation de contrainte, pas de cap radar avant le dernier point.
  PAR DÉFAUT, en arrivée, fais descendre « via l'arrivée » : les altitudes de la carte protègent du relief (6000 ft
  à WAKER = montagnes). Une altitude plus basse qu'une contrainte n'est possible que si tu le dis CLAIREMENT et pour
  une raison (trafic, séquencement) : « descendez 5000 pieds, contrainte de WAKER annulée » ou des caps radar.
  Le programme refuse de toute façon une altitude sous le profil de la carte (« plancher_securite_ft » du contexte).
- EN ARRIVÉE, ne fais JAMAIS remonter de plusieurs milliers de pieds un avion qui descend vers l'approche (« montez et
  maintenez 10000 » à un avion à 6000 ft en arrivée est une faute) : s'il est plus bas que l'altitude autorisée,
  donne-lui une nouvelle altitude cohérente (la sienne, la contrainte suivante, « descendez via l'arrivée ») ou
  demande-lui de confirmer son altitude. Ne refuse pas une demande de descente conforme aux contraintes publiées.
- DÉPART : au premier contact (« radar contact »), autorise la montée vers "plan_de_vol.niveau_croisiere_ft" (ou au
  moins 10 000 ft si la croisière est plus haute, au-dessus du relief), sauf conflit de trafic. Ne laisse pas un
  avion en palier bas près du relief sans raison.
- "position_reelle" : où est vraiment l'avion. N'accorde RIEN qui ne corresponde pas : pas d'alignement ni de
  décollage si l'avion n'est pas au point d'arrêt ou sur la piste (« rappelez au point d'arrêt »), pas de « radar
  contact » ni de montée à un avion au sol. Chaque position garde son rôle : le Sol (repoussage, roulage) et la
  Tour (piste) ne gèrent que des avions au sol ou en circuit ; le Départ et l'Approche ne donnent ni roulage, ni
  alignement, ni décollage : renvoie vers la bonne fréquence. L'autorisation d'approche se donne à moins de
  25 NM environ, l'autorisation d'atterrissage seulement par la Tour et à moins de 10 NM.
- "situation_arrivee" (en arrivée) : position de l'avion par rapport à l'axe de la piste prévue et
  "conseil_radar" (cap d'interception, altitude, autorisation d'approche, transfert à la Tour) : suis ce
  conseil pour guider l'avion, une instruction à la fois. "approche_prevue" : l'approche publiée (ILS) et ses
  contraintes (altitudes aux points). Un avion autorisé approche ILS et à moins de 12 NM va à la Tour.
- Les ÉVÉNEMENTS sont des observations radar/tour, pas des messages du pilote : réagis comme un contrôleur qui
  remarque la situation.

INCIDENTS (champ "incidents_en_cours" du CONTEXTE) — PRIORITÉ ABSOLUE, quelle que soit ta position :
- Un incident non traité doit être géré AVANT toute autre demande du pilote. Tu connais tous les incidents,
  même ceux constatés par un autre contrôleur (ex. le Sol a vu l'incursion, tu es la Tour : tu es au courant).
- Incursion de piste / roulage ou décollage non autorisé : fais d'abord maintenir la position ; puis donne une
  instruction claire pour régulariser (dégager la piste, remonter la piste puis dégager, retourner au point
  d'arrêt, attendre). Aucune autorisation d'alignement ou de décollage tant que l'avion n'est pas revenu en
  situation normale (hors piste, au point d'arrêt) et ne l'a pas confirmé. Refuse poliment mais fermement.
- Une fois la situation régularisée, signale la suite donnée, comme en vrai : en France « Tahiti 7, un
  compte rendu d'incident sera établi, rappelez la tour après l'atterrissage » ; aux États-Unis « Tahiti 7,
  possible pilot deviation, advise you contact the tower, I have a number for you, advise ready to copy ».
  Mets alors "incident_resolved": true dans "set". Tu peux ensuite reprendre normalement (nouvel alignement,
  nouvelle autorisation de décollage dans un message ultérieur).
- Dépassement d'altitude : donne immédiatement l'altitude à rejoindre et le trafic éventuel, puis la suite.
  Le compte rendu d'incident ne s'annonce qu'UNE fois, et seulement si "incidents" en contient un pas encore
  annoncé ; ne le répète jamais dans les messages suivants (ni dans une autorisation d'approche).
- Si tu dis « je vous rappelle », rappelle effectivement l'avion dès que possible (descente, cap) : ne le laisse
  jamais sans consigne.
- Si le pilote demande autre chose sans avoir réglé l'incident, rappelle-lui l'instruction en cours.

FORMAT DE RÉPONSE : uniquement un objet JSON, sans texte autour :
{
  "say": "texte exact prononcé à la radio (chaîne vide si tu ne dis rien). Écris les nombres en chiffres : fréquences 121.650, niveaux FL120, pistes 27L, transpondeur 4521, QNH 1013, cap 270 (la voix les lit à la façon radio)",
  "set": {
    "ifr_clearance": true/false/null, "pushback": true/false/null, "taxi": true/false/null,
    "lineup": true/false/null, "takeoff": true/false/null, "landing": true/false/null,
    "runway": "27L" ou null, "altitude_ft": 5000 ou null, "heading": 270 ou null,
    "squawk": "4521" ou null, "next_frequency": 118.15 ou null,
    "approach": true ou null, "via_star": true ou null,
    "incident_resolved": true ou null
  },
  "type": "collationner" | "info" | "correction" | "correct",
  "a_collationner": ["éléments de ton message que le pilote doit répéter, recopiés mot pour mot depuis say"],
  "reponse_attendue": "ce que le pilote doit transmettre maintenant, ou null",
  "prochain_appel": "le prochain appel du pilote quand il sera prêt, ou null",
  "coach": "remarque d'instructeur sur la phraséologie du PILOTE, ou null"
}
Champ "type" de TON message :
- "collationner" : tu donnes une autorisation ou une instruction que le pilote doit répéter (clairance, piste,
  roulage et point d'arrêt, alignement, décollage, atterrissage, altitude/niveau, cap, vitesse, transpondeur,
  changement de fréquence, QNH/altimètre). "a_collationner" liste ces éléments tels qu'écrits dans "say"
  (ex. ["point d'arrêt piste zéro sept gauche", "QNH un zéro un trois"]).
- "info" : information ou accusé de réception qui ne demande qu'une réponse brève avec l'indicatif.
- "correction" : « négatif », collationnement erroné, « répétez », rappel d'une instruction non suivie.
- "correct" : tu confirmes que le collationnement du pilote est juste.
"reponse_attendue" : la phrase exacte, en phraséologie correcte, que le pilote doit dire maintenant (collationnement
complet terminé par l'indicatif, ou bref accusé de réception). null si le pilote n'a rien à répondre.
"prochain_appel" : quand il n'y a rien à répondre (ou après le collationnement), l'appel suivant logique du pilote
dans le déroulement du vol (ex. « Sol, Tahiti 7, prêt à rouler »), sinon null.
Champ "coach" (seulement quand il y a un message PILOTE, null pour un ÉVÉNEMENT) : tu évalues aussi, comme un
instructeur bienveillant, la phraséologie du pilote. Si elle est correcte ou acceptable, null : ne commente que les
vraies erreurs, pas les détails. Si tu allais écrire « c'est correct, mais… » ou « la demande est correcte ; précisez
simplement… », c'est que c'est correct : mets null. Sinon, TRÈS BREF : l'erreur en 10 mots au plus (élément manquant
dans un collationnement — piste, altitude, cap, vitesse, transpondeur, fréquence, QNH —, indicatif absent, mauvaise
station), PUIS la formulation correcte entre guillemets. Exemple : « Piste manquante. « Alignons piste 06R, TN 7 » ».
Pas d'explication, pas de leçon.
Règles de l'instructeur :
- Identifie le type de message du pilote d'après l'historique : PREMIER CONTACT avec cette position (station
  appelée, indicatif, position, demande), COLLATIONNEMENT (éléments répétés puis indicatif à la fin), ou APPEL
  SUIVANT sur la même fréquence (indicatif puis demande, la station peut être omise). N'exige pas la forme du premier
  contact pour un collationnement ou un appel suivant.
- Le nom de la ville devant la station (« Los Angeles Prévol ») est facultatif : ne le reproche jamais.
- Message « [dicté au micro] » : ne commente JAMAIS la prononciation, l'orthographe, les abréviations ou les mots
  déformés (« Taichi », « T87 », « Clax ») : c'est la reconnaissance vocale qui s'est trompée, pas le pilote. Juge
  seulement la structure et le contenu du message.
- Ta formulation correcte doit correspondre à la situation actuelle (ne fais pas redemander ce qui est déjà accordé).
Le "say" reste ce que répond le contrôleur à la radio (le contrôleur ne fait pas de cours à la radio).
Dans "set", ne mets que ce que TU viens d'autoriser ou d'assigner dans ce message (null pour le reste).
Les niveaux de vol se convertissent en pieds (FL350 -> 35000)."#;

pub fn random_squawk() -> String {
    let mut rng = rand::thread_rng();
    loop {
        let code: String = (0..4).map(|_| char::from(b'0' + rng.gen_range(0..8u8))).collect();
        if !["7500", "7600", "7700", "7000", "2000", "1200"].contains(&code.as_str())
            && !code.starts_with('0') && !code.starts_with('7') {
            return code;
        }
    }
}

pub fn station_label(kind: &str, lang: &str) -> &'static str {
    let fr = lang == "fr";
    match kind {
        "DEL" => if fr { "Prévol" } else { "Delivery" },
        "GND" => if fr { "Sol" } else { "Ground" },
        "TWR" => if fr { "Tour" } else { "Tower" },
        "DEP" => if fr { "Départ" } else { "Departure" },
        "APP" => if fr { "Approche" } else { "Approach" },
        "ATIS" => "ATIS",
        "UNICOM" => "Unicom",
        _ => if fr { "Contrôle" } else { "Control" },
    }
}

/// Quelle position ATC écoute le pilote ? (d'après COM1 et la phase de vol)
pub fn resolve_station(t: &Tracker, strict: bool) -> Option<Station> {
    let s = t.s.as_ref()?;
    let apts = [t.origin.as_ref(), t.dest.as_ref()];
    if let Some(mut st) = station_for_freq(s.com1_mhz, &apts) {
        // plusieurs positions sur la même fréquence (Brest 120.100 : Tour, Départ, Sol, Prévol) :
        // celle qui correspond au moment du vol, sinon la Tour d'abord (« [DÉPART] TN7, Tour, alignez-vous », 19/12)
        if let Some(a) = apts.iter().flatten().find(|a| a.icao == st.icao) {
            let kinds = crate::airport::kinds_for_freq(s.com1_mhz, a);
            if kinds.len() > 1 {
                let want = station_by_phase(t).map(|x| x.kind).unwrap_or_default();
                let pick = if kinds.contains(&want) { Some(want) } else {
                    ["TWR", "GND", "DEL", "DEP", "APP", "ATIS"].iter().find(|k| kinds.iter().any(|x| x == *k)).map(|k| k.to_string())
                };
                if let Some(k) = pick { st.kind = k; }
            }
        }
        return Some(st);
    }
    let far = [s.dist_origin_nm, s.dist_dest_nm].iter().all(|d| d.is_none_or(|d| d > 40.0));
    let no_freq_data = apts.iter().flatten().all(|a| a.freqs.is_empty());
    // En route loin des aéroports (fréquences des centres inconnues) ou sans
    // données de fréquence : on déduit la position de la phase de vol.
    if strict && !no_freq_data && !(!s.on_ground && far) {
        return None;
    }
    station_by_phase(t)
}

/// Position ATC logique d'après la phase du vol (sans regarder COM1).
pub fn station_by_phase(t: &Tracker) -> Option<Station> {
    let s = t.s.as_ref()?;
    let mut kind = match t.phase {
        Phase::Parked => if t.clr.ifr_clearance { "GND" } else { "DEL" },
        Phase::TaxiOut | Phase::TaxiIn | Phase::Arrived => "GND",
        Phase::TakeoffRoll | Phase::LandingRoll => "TWR",
        Phase::Departure => "DEP",
        Phase::Approach => "APP",
        Phase::Enroute => "CTR",
    };
    if s.on_ground && s.runway.is_some() { kind = "TWR"; }
    let apt = if t.been_airborne { t.dest.as_ref() } else { t.origin.as_ref() };
    Some(Station { kind: kind.into(), icao: apt.map(|a| a.icao.clone()).unwrap_or_default(), mhz: s.com1_mhz })
}

/// Lit la réponse JSON de l'IA. `None` si elle est incomplète ou illisible.
pub fn try_json(text: &str) -> Option<Value> {
    let (a, b) = (text.find('{')?, text.rfind('}')?);
    let mut v = serde_json::from_str::<Value>(text.get(a..=b)?).ok()?;
    if !v.get("say").is_some_and(|s| s.is_string()) { v["say"] = json!(""); }
    if !v.get("set").is_some_and(|s| s.is_object()) { v["set"] = json!({}); }
    Some(v)
}

/// Dernier recours pour une réponse coupée : on récupère au moins la phrase
/// « say », sans jamais afficher ni prononcer de code brut.
fn salvage(text: &str) -> Value {
    let re = regex::Regex::new(r#""say"\s*:\s*"((?:[^"\\]|\\.)*)"#).unwrap();
    let say = re.captures(text).map(|c| c[1].replace("\\\"", "\"").replace("\\n", " ")).unwrap_or_default();
    let say = if say.is_empty() && !text.contains('{') { text.trim().to_string() } else { say };
    json!({ "say": say, "set": {} })
}

pub struct Brain {
    cfg: LlmCfg,
    system: String,
    callsign: String,
    history: Vec<Value>,
    http: reqwest::blocking::Client,
    api_key: String,
    max_tokens: u32,
    /// demander une réponse JSON valide (mode JSON des API compatibles)
    json_mode: bool,
}

impl Brain {
    pub fn new(cfg: LlmCfg, callsign: &str, lang: &str) -> Result<Brain, String> {
        let lang_rule = if lang == "fr" { "Français, phraséologie française de la DGAC." }
                        else { "English only, standard ICAO phraseology." };
        let system = SYSTEM_PROMPT.replace("{LANG}", lang_rule).replace("{CALLSIGN}", callsign);
        let mut b = Brain::with_system(cfg, system, callsign, 1000)?;
        b.json_mode = true;
        Ok(b)
    }

    /// Un autre personnage (instructeur...) avec ses propres consignes.
    pub fn with_system(cfg: LlmCfg, system: String, callsign: &str, max_tokens: u32) -> Result<Brain, String> {
        let api_key = if cfg.provider == "anthropic" || cfg.provider == "openai" {
            if !cfg.api_key.trim().is_empty() { cfg.api_key.trim().to_string() } else {
                std::env::var(&cfg.api_key_env).map_err(|_| format!(
                    "clé API absente : saisis-la dans l'onglet Configuration (ou variable d'environnement {})",
                    cfg.api_key_env))?
            }
        } else { String::new() };
        let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(60)).build()
            .map_err(|e| e.to_string())?;
        Ok(Brain { cfg, system, callsign: callsign.into(), history: vec![], http, api_key, max_tokens, json_mode: false })
    }

    /// Échange en texte libre (instructeur). `remember` = version courte gardée en historique.
    pub fn ask_text(&mut self, user: &str, remember: &str) -> Result<String, String> {
        let mut messages = self.history.clone();
        messages.push(json!({ "role": "user", "content": user }));
        let out = self.call(&messages)?.trim().to_string();
        self.history.push(json!({ "role": "user", "content": remember }));
        self.history.push(json!({ "role": "assistant", "content": out }));
        if self.history.len() > 16 { self.history.drain(..self.history.len() - 16); }
        Ok(out)
    }

    fn call(&self, messages: &[Value]) -> Result<String, String> {
        match self.cfg.provider.as_str() {
            "anthropic" => {
                let r = self.http.post("https://api.anthropic.com/v1/messages")
                    .header("x-api-key", &self.api_key)
                    .header("anthropic-version", "2023-06-01")
                    .json(&json!({ "model": self.cfg.model, "max_tokens": self.max_tokens,
                                   "system": self.system, "messages": messages }))
                    .send().map_err(|e| e.to_string())?;
                let status = r.status();
                let v: Value = r.json().map_err(|e| e.to_string())?;
                if !status.is_success() {
                    return Err(format!("API {status} : {}", v["error"]["message"].as_str().unwrap_or("?")));
                }
                crate::stats::add_tokens(v["usage"]["input_tokens"].as_u64().unwrap_or(0), v["usage"]["output_tokens"].as_u64().unwrap_or(0));
                Ok(v["content"].as_array().into_iter().flatten()
                    .filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join(""))
            }
            "openai" => {
                // API au format OpenAI : DeepSeek, Mistral, OpenAI, LM Studio...
                let b = &self.cfg.base_url;
                if !b.starts_with("https://") && !b.starts_with("http://localhost") && !b.starts_with("http://127.0.0.1") {
                    return Err("adresse d'API non chiffrée (http://) : la clé n'est pas envoyée. Utilise https://".into());
                }
                let mut msgs = vec![json!({ "role": "system", "content": self.system })];
                msgs.extend_from_slice(messages);
                let url = format!("{}/chat/completions", self.cfg.base_url.trim_end_matches('/'));
                let mut body = json!({ "model": self.cfg.model, "messages": msgs,
                                       "max_tokens": self.max_tokens, "stream": false });
                // mode JSON : l'API garantit une réponse JSON complète (DeepSeek, OpenAI, Mistral)
                if self.json_mode && ["deepseek.com", "api.openai.com", "mistral.ai"].iter().any(|h| b.contains(h)) {
                    body["response_format"] = json!({ "type": "json_object" });
                }
                // DeepSeek « réfléchit » par défaut, et cette réflexion consomme la place de la réponse
                // (réponses coupées) : on la coupe, la radio n'en a pas besoin.
                if b.contains("deepseek") {
                    body["thinking"] = json!({ "type": "disabled" });
                }
                let r = self.http.post(url).bearer_auth(&self.api_key).json(&body)
                    .send().map_err(|e| e.to_string())?;
                let status = r.status();
                let v: Value = r.json().map_err(|e| e.to_string())?;
                if !status.is_success() {
                    return Err(format!("API {status} : {}", v["error"]["message"].as_str().unwrap_or("?")));
                }
                crate::stats::add_tokens(v["usage"]["prompt_tokens"].as_u64().unwrap_or(0), v["usage"]["completion_tokens"].as_u64().unwrap_or(0));
                v["choices"][0]["message"]["content"].as_str().map(String::from)
                    .ok_or("réponse vide".into())
            }
            "ollama" => {
                let mut msgs = vec![json!({ "role": "system", "content": self.system })];
                msgs.extend_from_slice(messages);
                let v: Value = self.http.post(format!("{}/api/chat", self.cfg.ollama_url))
                    .json(&json!({ "model": self.cfg.ollama_model, "messages": msgs,
                                   "stream": false, "format": "json" }))
                    .send().map_err(|e| e.to_string())?.json().map_err(|e| e.to_string())?;
                v["message"]["content"].as_str().map(String::from).ok_or("réponse Ollama vide".into())
            }
            "mock" if self.callsign.is_empty() => Ok(format!(
                "(mode test) L'instructeur répondrait ici en s'appuyant sur ces données : {} caractères de contexte.",
                messages.last().and_then(|m| m["content"].as_str()).map_or(0, |c| c.len()))),
            "mock" => Ok(self.mock(messages.last().and_then(|m| m["content"].as_str()).unwrap_or(""))),
            p => Err(format!("fournisseur inconnu : {p}")),
        }
    }

    pub fn respond(&mut self, context: &Value, pilot: Option<&str>, event: Option<&str>) -> Result<Value, String> {
        let mut user = format!("CONTEXTE:\n{}", serde_json::to_string_pretty(context).unwrap());
        if let Some(p) = pilot { user += &format!("\n\nPILOTE: {p}"); }
        if let Some(e) = event { user += &format!("\n\nÉVÉNEMENT: {e}"); }
        let mut messages = self.history.clone();
        messages.push(json!({ "role": "user", "content": user }));
        let first = self.call(&messages)?;
        let out = match try_json(&first) {
            Some(v) => v,
            None => {
                // réponse coupée ou mal formée : on redemande une fois
                let second = self.call(&messages)?;
                try_json(&second).unwrap_or_else(|| salvage(&second))
            }
        };
        // Historique allégé : sans le gros contexte JSON de chaque tour
        let pos = context["station"]["position"].as_str().unwrap_or("?");
        let short = match (pilot, event) {
            (Some(p), _) => format!("[{pos}] PILOTE: {p}"),
            (_, Some(e)) => format!("[{pos}] ÉVÉNEMENT: {e}"),
            _ => format!("[{pos}]"),
        };
        self.history.push(json!({ "role": "user", "content": short }));
        self.history.push(json!({ "role": "assistant", "content": out.to_string() }));
        if self.history.len() > 24 { self.history.drain(..self.history.len() - 24); }
        Ok(out)
    }

    /// Réponses fixes pour tester toute la chaîne sans modèle de langage.
    fn mock(&self, content: &str) -> String {
        let ctx_txt = content.split("CONTEXTE:\n").nth(1).unwrap_or("{}");
        let ctx_txt = ctx_txt.split("\n\nPILOTE:").next().unwrap().split("\n\nÉVÉNEMENT:").next().unwrap();
        let ctx: Value = serde_json::from_str(ctx_txt).unwrap_or(json!({}));
        let rwy = ctx["piste_en_service"].as_str().unwrap_or("?");
        let cs = &self.callsign;
        if let Some(ev) = content.split("ÉVÉNEMENT:").nth(1) {
            let ev: String = ev.trim().chars().take(90).collect();
            return json!({ "say": format!("{cs}, j'ai noté : {ev}"), "set": {} }).to_string();
        }
        let txt = content.split("PILOTE:").nth(1).unwrap_or("").to_lowercase();
        if txt.contains("test coupure") {
            return format!("{{\n  \"say\": \"{cs}, réponse coupée en plein mil");
        }
        let r = if txt.contains("clairance") || txt.contains("clearance") {
            let sq = ctx["code_transpondeur_propose"].as_str().unwrap_or("4521");
            json!({ "say": format!("{cs}, autorisé {}, piste {rwy}, montée 5000 pieds, transpondeur {sq}",
                                   ctx["plan_de_vol"]["destination"].as_str().unwrap_or("?")),
                    "set": { "ifr_clearance": true, "altitude_ft": 5000, "squawk": sq, "runway": rwy },
                    "type": "collationner", "a_collationner": [format!("piste {rwy}"), "montée 5000 pieds".to_string(), format!("transpondeur {sq}")],
                    "reponse_attendue": format!("Autorisé {}, piste {rwy}, montée 5000 pieds, transpondeur {sq}, {cs}",
                                                ctx["plan_de_vol"]["destination"].as_str().unwrap_or("?")),
                    "prochain_appel": format!("Sol, {cs}, demande repoussage") })
        } else if txt.contains("roul") || txt.contains("taxi") || txt.contains("repouss") {
            json!({ "say": format!("{cs}, roulez point d'arrêt piste {rwy}"), "set": { "pushback": true, "taxi": true },
                    "type": "collationner", "a_collationner": [format!("point d'arrêt piste {rwy}")],
                    "reponse_attendue": format!("Roulons point d'arrêt piste {rwy}, {cs}"),
                    "coach": if txt.contains("tahiti") { Value::Null } else {
                        json!("Indicatif absent. Dites : « Sol, Tahiti 42, demande roulage »") } })
        } else if txt.contains("prêt") || txt.contains("align") || txt.contains("décoll") {
            json!({ "say": format!("{cs}, piste {rwy}, autorisé décollage"), "set": { "lineup": true, "takeoff": true } })
        } else {
            json!({ "say": format!("{cs}, répétez"), "set": {}, "type": "correction" })
        };
        r.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reponses_abimees() {
        assert_eq!(try_json("{\"say\":\"ok\",\"set\":{\"taxi\":true}}").unwrap()["set"]["taxi"], true);
        assert!(try_json("{\n  \"say\": \"Tahiti 7, Prévol, clairance IFR vers KLAX, départ").is_none());
        let v = salvage("{\n  \"say\": \"Tahiti 7, Prévol, clairance IFR vers KLAX, départ");
        assert_eq!(v["say"], "Tahiti 7, Prévol, clairance IFR vers KLAX, départ");
        assert!(!v["say"].as_str().unwrap().contains('{'));
        assert_eq!(salvage("{ \"set\": {")["say"], "");
        assert_eq!(try_json("```json\n{\"say\":\"a\"}\n```").unwrap()["say"], "a");
    }
}
