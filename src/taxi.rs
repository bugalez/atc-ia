//! Réseau de roulage d'un aéroport (lignes 1201/1202/1204/1300 d'apt.dat) et itinéraires.
//!
//! X-Plane décrit les taxiways comme un graphe : des nœuds (1201), des segments nommés (1202,
//! « A », « B »...), les zones actives des pistes (1204) et les postes de stationnement (1300).
//! On en tire l'itinéraire jusqu'au point d'arrêt d'une piste (« via A, B ») et la flèche de guidage.
use crate::airport::{bearing_deg, haversine_m};
use serde::{Deserialize, Serialize};
use std::collections::{BinaryHeap, HashMap};

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Edge {
    pub a: usize,
    pub b: usize,
    #[serde(default)]
    pub oneway: bool,
    #[serde(default)]
    pub runway: bool,
    #[serde(default)]
    pub name: String,
    /// pistes dont la zone active couvre ce segment (point d'arrêt à son entrée)
    #[serde(default)]
    pub hot: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Gate {
    pub lat: f64,
    pub lon: f64,
    /// cap de l'avion garé (nez vers le terminal pour un poste au contact)
    #[serde(default)]
    pub hdg: f64,
    pub kind: String,
    /// catégories acceptées (« heavy|jets »)
    #[serde(default)]
    pub types: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TaxiNet {
    pub nodes: Vec<(f64, f64)>,
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub gates: Vec<Gate>,
}

/// Lecture progressive pendant l'analyse d'apt.dat.
#[derive(Default)]
pub struct Builder {
    ids: HashMap<u64, usize>,
    pub net: TaxiNet,
}

impl Builder {
    /// Traite une ligne déjà découpée ; renvoie vrai si elle concernait le réseau de roulage.
    pub fn line(&mut self, t: &[&str]) -> bool {
        let p = |s: &str| s.parse::<f64>().unwrap_or(0.0);
        match t[0] {
            "1201" if t.len() >= 5 => {
                if let Ok(id) = t[4].parse::<u64>() {
                    self.ids.insert(id, self.net.nodes.len());
                    self.net.nodes.push((p(t[1]), p(t[2])));
                }
            }
            "1202" if t.len() >= 3 => {
                let (Some(&a), Some(&b)) = (t[1].parse().ok().and_then(|i: u64| self.ids.get(&i)),
                                            t[2].parse().ok().and_then(|i: u64| self.ids.get(&i))) else { return true };
                let kind = t.get(4).copied().unwrap_or("taxiway");
                self.net.edges.push(Edge { a, b, oneway: t.get(3) == Some(&"oneway"), runway: kind == "runway",
                    name: t.get(5..).map(|n| n.join(" ")).unwrap_or_default(), hot: vec![] });
            }
            "1204" if t.len() >= 3 => {
                // zone active du dernier segment : « 1204 departure 07L,25R »
                if let Some(e) = self.net.edges.last_mut() {
                    if t[1] == "departure" || t[1] == "ils" {
                        for r in t[2].split(',') {
                            let r = r.trim().to_string();
                            if !r.is_empty() && !e.hot.contains(&r) { e.hot.push(r); }
                        }
                    }
                }
            }
            "1300" if t.len() >= 6 => self.net.gates.push(Gate { lat: p(t[1]), lon: p(t[2]), hdg: p(t[3]), kind: t[4].into(),
                                                                 types: t[5].into(),
                                                                 name: t.get(6..).map(|n| n.join(" ")).unwrap_or_default() }),
            _ => return false,
        }
        true
    }
}

/// Itinéraire de roulage calculé.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Route {
    /// points à suivre (lat, lon), du nœud le plus proche de l'avion jusqu'à l'arrivée
    pub points: Vec<(f64, f64)>,
    /// taxiways empruntés, dans l'ordre, sans répétition (« A », « B »)
    pub via: Vec<String>,
    /// pistes traversées en chemin
    pub crossings: Vec<String>,
    pub length_m: f64,
    /// nom du segment entre le point i et le point i+1
    pub names: Vec<String>,
}

#[derive(PartialEq)]
struct Item(f64, usize);
impl Eq for Item {}
impl PartialOrd for Item { fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(o)) } }
impl Ord for Item { fn cmp(&self, o: &Self) -> std::cmp::Ordering { o.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal) } }

impl TaxiNet {
    fn len(&self, e: &Edge) -> f64 {
        let (a, b) = (self.nodes[e.a], self.nodes[e.b]);
        haversine_m(a.0, a.1, b.0, b.1)
    }

    fn nearest(&self, lat: f64, lon: f64, ok: impl Fn(usize) -> bool) -> Option<(usize, f64)> {
        self.nodes.iter().enumerate().filter(|(i, _)| ok(*i))
            .map(|(i, n)| (i, haversine_m(lat, lon, n.0, n.1)))
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
    }

    /// Nœuds hors piste (pour partir d'un taxiway, pas du milieu d'une piste).
    fn taxi_nodes(&self) -> Vec<bool> {
        let mut v = vec![false; self.nodes.len()];
        for e in self.edges.iter().filter(|e| !e.runway) { v[e.a] = true; v[e.b] = true; }
        v
    }

    /// Points d'arrêt d'une piste : nœuds où un taxiway « froid » rejoint un segment de la zone active.
    pub fn holding_points(&self, rwy: &str) -> Vec<usize> {
        let mut cold = vec![false; self.nodes.len()];
        for e in self.edges.iter().filter(|e| !e.runway && e.hot.is_empty()) { cold[e.a] = true; cold[e.b] = true; }
        let mut out = vec![];
        for e in self.edges.iter().filter(|e| e.hot.iter().any(|h| h == rwy) && !e.runway) {
            for n in [e.a, e.b] { if cold[n] && !out.contains(&n) { out.push(n); } }
        }
        out
    }

    /// Plus court chemin entre deux nœuds ; les pistes coûtent cher (on ne roule pas dessus sans raison).
    fn path(&self, from: usize, goals: &[usize]) -> Option<Vec<usize>> {
        let mut adj: Vec<Vec<(usize, f64)>> = vec![vec![]; self.nodes.len()];
        for e in &self.edges {
            let w = self.len(e) * if e.runway { 6.0 } else { 1.0 } + 5.0;
            adj[e.a].push((e.b, w));
            if !e.oneway { adj[e.b].push((e.a, w)); }
        }
        let mut dist = vec![f64::INFINITY; self.nodes.len()];
        let mut prev = vec![usize::MAX; self.nodes.len()];
        let mut heap = BinaryHeap::new();
        dist[from] = 0.0;
        heap.push(Item(0.0, from));
        while let Some(Item(d, n)) = heap.pop() {
            if goals.contains(&n) {
                let mut p = vec![n];
                let mut c = n;
                while prev[c] != usize::MAX { c = prev[c]; p.push(c); }
                p.reverse();
                return Some(p);
            }
            if d > dist[n] { continue; }
            for &(m, w) in &adj[n] {
                if d + w < dist[m] { dist[m] = d + w; prev[m] = n; heap.push(Item(d + w, m)); }
            }
        }
        None
    }

    fn edge_between(&self, a: usize, b: usize) -> Option<&Edge> {
        self.edges.iter().find(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a))
    }

    fn route_from_nodes(&self, nodes: Vec<usize>) -> Route {
        let mut via: Vec<String> = vec![];
        let mut crossings: Vec<String> = vec![];
        let mut length = 0.0;
        let mut names = vec![];
        for w in nodes.windows(2) {
            let e = self.edge_between(w[0], w[1]);
            names.push(e.map(|e| if e.runway { format!("piste {}", e.name) } else { e.name.clone() }).unwrap_or_default());
            if let Some(e) = e {
                length += self.len(e);
                if e.runway {
                    let r = if e.name.is_empty() { e.hot.join("/") } else { e.name.clone() };
                    if !r.is_empty() && crossings.last() != Some(&r) { crossings.push(r); }
                } else if !e.name.is_empty() && via.last() != Some(&e.name) {
                    via.push(e.name.clone());
                }
            }
        }
        // un taxiway repris plus loin (A, B, A) : on garde l'ordre, sans répétition consécutive
        Route { points: nodes.iter().map(|&n| self.nodes[n]).collect(), via, crossings, length_m: length, names }
    }

    /// Itinéraire de la position de l'avion au point d'arrêt de la piste `rwy` (le plus proche du seuil).
    pub fn route_to_runway(&self, lat: f64, lon: f64, rwy: &str, threshold: (f64, f64)) -> Option<Route> {
        let mut holds = self.holding_points(rwy);
        if holds.is_empty() { return None; }
        // départ « pleine longueur » : on garde les points d'arrêt proches du seuil
        holds.sort_by(|&a, &b| {
            let da = haversine_m(self.nodes[a].0, self.nodes[a].1, threshold.0, threshold.1);
            let db = haversine_m(self.nodes[b].0, self.nodes[b].1, threshold.0, threshold.1);
            da.partial_cmp(&db).unwrap()
        });
        let best = haversine_m(self.nodes[holds[0]].0, self.nodes[holds[0]].1, threshold.0, threshold.1);
        holds.retain(|&h| haversine_m(self.nodes[h].0, self.nodes[h].1, threshold.0, threshold.1) <= best + 250.0);
        let taxi = self.taxi_nodes();
        let (start, _) = self.nearest(lat, lon, |i| taxi[i])?;
        Some(self.route_from_nodes(self.path(start, &holds)?))
    }

    /// Itinéraire vers un point (poste de stationnement).
    pub fn route_to_point(&self, lat: f64, lon: f64, to: (f64, f64)) -> Option<Route> {
        let taxi = self.taxi_nodes();
        let (start, _) = self.nearest(lat, lon, |i| taxi[i])?;
        let (goal, _) = self.nearest(to.0, to.1, |i| taxi[i])?;
        let mut r = self.route_from_nodes(self.path(start, &[goal])?);
        r.points.push(to);
        r.names.push(String::new());
        Some(r)
    }

    /// Poste de stationnement où se trouve l'avion (à moins de 40 m).
    pub fn gate_at(&self, lat: f64, lon: f64) -> Option<&Gate> {
        self.gates.iter().map(|g| (g, haversine_m(lat, lon, g.lat, g.lon))).filter(|(_, d)| *d < 40.0)
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|(g, _)| g)
    }

    /// Poste pour un gros porteur à l'arrivée : un poste au contact (« gate ») pour « heavy », le plus proche
    /// du centre de l'aéroport ; à défaut n'importe quel poste.
    pub fn choose_gate(&self, center: (f64, f64)) -> Option<&Gate> {
        let d = |g: &&Gate| haversine_m(center.0, center.1, g.lat, g.lon);
        let pick = |f: &dyn Fn(&&Gate) -> bool| self.gates.iter().filter(|g| f(g)).min_by(|a, b| d(a).partial_cmp(&d(b)).unwrap());
        pick(&|g| g.kind == "gate" && g.types.contains("heavy"))
            .or_else(|| pick(&|g| g.kind == "gate" && g.types.contains("jets")))
            .or_else(|| pick(&|g| g.kind == "gate"))
            .or_else(|| pick(&|_| true))
    }

    /// Itinéraire jusqu'au poste lui-même : réseau jusqu'au point d'entrée dans l'axe du poste (50 m avant),
    /// puis la ligne d'entrée jusqu'à l'arrêt.
    pub fn route_to_gate(&self, lat: f64, lon: f64, g: &Gate) -> Option<Route> {
        let entry = offset(g.lat, g.lon, g.hdg, -50.0);
        let taxi = self.taxi_nodes();
        let (start, _) = self.nearest(lat, lon, |i| taxi[i])?;
        let (goal, _) = self.nearest(entry.0, entry.1, |i| taxi[i])?;
        let mut r = self.route_from_nodes(self.path(start, &[goal])?);
        let label = if g.name.is_empty() { "poste".to_string() } else { format!("poste {}", g.name) };
        r.points.push(entry);
        r.names.push(label.clone());
        r.points.push((g.lat, g.lon));
        r.names.push(label);
        Some(r)
    }

    /// L'avion est-il à un point d'arrêt ? Renvoie les pistes de la zone active (ex. ["07L", "25R"]).
    pub fn holding_at(&self, lat: f64, lon: f64) -> Option<Vec<String>> {
        let mut best: Option<(f64, Vec<String>)> = None;
        let mut rwys: Vec<String> = self.edges.iter().flat_map(|e| e.hot.iter().cloned()).collect();
        rwys.sort();
        rwys.dedup();
        for r in rwys {
            for h in self.holding_points(&r) {
                let d = haversine_m(lat, lon, self.nodes[h].0, self.nodes[h].1);
                if d < 60.0 {
                    match best.as_mut() {
                        Some((bd, v)) if (d - *bd).abs() < 1.0 => { if !v.contains(&r) { v.push(r.clone()); } }
                        Some((bd, _)) if d >= *bd => {}
                        _ => best = Some((d, vec![r.clone()])),
                    }
                }
            }
        }
        best.map(|(_, r)| r)
    }
}

/// Guidage : vers quel point aller maintenant, et à quelle distance est l'arrivée.
#[derive(Serialize, Clone, Debug)]
pub struct Guide {
    /// direction à prendre par rapport au nez de l'avion (-180..180, positif = à droite)
    pub turn_deg: f64,
    /// cap vrai vers le prochain point
    pub bearing: f64,
    /// distance restante jusqu'à l'arrivée (m)
    pub remaining_m: f64,
    /// taxiway en cours / suivant
    pub next: String,
    pub arrived: bool,
    /// prochain virage de l'itinéraire : distance (m), sens (« gauche »/« droite ») et taxiway pris
    pub turn_in_m: Option<f64>,
    pub turn_side: String,
    pub turn_onto: String,
}

// ------------------------------------------------------------------ suivi d'un itinéraire figé

/// Coordonnées locales (m, est/nord) autour de (lat0, lon0).
pub fn local_xy(lat0: f64, lon0: f64, lat: f64, lon: f64) -> (f64, f64) {
    ((lon - lon0) * lat0.to_radians().cos() * 111_320.0, (lat - lat0) * 110_540.0)
}

/// Itinéraire figé au moment de l'autorisation, suivi le long du chemin : la progression ne recule jamais,
/// le point visé dépend de la vitesse et la flèche est lissée.
#[derive(Clone, Debug)]
pub struct Follow {
    pub to: String,
    pub route: Route,
    /// distance cumulée à chaque point
    cum: Vec<f64>,
    /// progression le long de l'itinéraire (m)
    pub s: f64,
    /// segment en cours
    seg: usize,
    /// distance de l'avion à l'itinéraire (m)
    pub off_m: f64,
    smooth: Option<f64>,
    last_pos: Option<(f64, f64)>,
    /// l'avion recule (repoussage)
    pub reversing: bool,
    /// annonces déjà faites (virages, piste à traverser, point d'arrêt)
    pub said: std::collections::HashSet<String>,
    /// après l'atterrissage (vers le parking)
    pub inbound: bool,
}

impl Follow {
    pub fn new(to: String, route: Route, inbound: bool) -> Self {
        let mut cum = vec![0.0];
        for w in route.points.windows(2) { cum.push(cum.last().unwrap() + haversine_m(w[0].0, w[0].1, w[1].0, w[1].1)); }
        Follow { to, route, cum, s: 0.0, seg: 0, off_m: 0.0, smooth: None, last_pos: None, reversing: false,
                 said: Default::default(), inbound }
    }

    pub fn length(&self) -> f64 { *self.cum.last().unwrap_or(&0.0) }
    pub fn remaining(&self) -> f64 { (self.length() - self.s).max(0.0) }

    /// Projette l'avion sur l'itinéraire (segments à venir, jusqu'à 400 m devant) et avance la progression.
    pub fn update(&mut self, lat: f64, lon: f64) {
        let pts = &self.route.points;
        if pts.len() < 2 { self.off_m = haversine_m(lat, lon, pts[0].0, pts[0].1); return; }
        // l'avion recule-t-il ? (déplacement opposé au sens de l'itinéraire)
        if let Some((plat, plon)) = self.last_pos {
            let moved = haversine_m(plat, plon, lat, lon);
            if moved > 1.0 {
                let i = self.seg.min(pts.len() - 2);
                let along = bearing_deg(pts[i].0, pts[i].1, pts[i + 1].0, pts[i + 1].1);
                let mv = bearing_deg(plat, plon, lat, lon);
                self.reversing = ((mv - along + 540.0) % 360.0 - 180.0).abs() > 120.0;
                self.last_pos = Some((lat, lon));
            }
        } else { self.last_pos = Some((lat, lon)); }
        let mut best: Option<(f64, f64, usize)> = None; // (distance, progression, segment)
        let start = self.seg.saturating_sub(1);
        for i in start..pts.len() - 1 {
            if self.cum[i] > self.s + 400.0 { break; }
            let (ax, ay) = local_xy(lat, lon, pts[i].0, pts[i].1);
            let (bx, by) = local_xy(lat, lon, pts[i + 1].0, pts[i + 1].1);
            let (dx, dy) = (bx - ax, by - ay);
            let l2 = dx * dx + dy * dy;
            let t = if l2 < 1e-6 { 0.0 } else { (-(ax * dx + ay * dy) / l2).clamp(0.0, 1.0) };
            let (px, py) = (ax + t * dx, ay + t * dy);
            let d = (px * px + py * py).sqrt();
            let prog = self.cum[i] + t * l2.sqrt();
            if prog < self.s - 15.0 { continue; } // jamais en arrière
            if best.is_none_or(|(bd, _, _)| d < bd - 0.5) { best = Some((d, prog, i)); }
        }
        if let Some((d, prog, i)) = best {
            self.off_m = d;
            // on n'avance que si l'avion est vraiment sur ce segment (pas un saut vers un segment lointain)
            if prog > self.s && d < 60.0 { self.s = prog; self.seg = i; }
        }
    }

    /// Point de l'itinéraire à la distance `d` du départ.
    pub fn point_at(&self, d: f64) -> (f64, f64) {
        let pts = &self.route.points;
        let d = d.clamp(0.0, self.length());
        let i = self.cum.windows(2).position(|w| d <= w[1]).unwrap_or(pts.len().saturating_sub(2));
        let seg = (self.cum[i + 1] - self.cum[i]).max(1e-6);
        let t = ((d - self.cum[i]) / seg).clamp(0.0, 1.0);
        (pts[i].0 + t * (pts[i + 1].0 - pts[i].0), pts[i].1 + t * (pts[i + 1].1 - pts[i].1))
    }

    /// Taxiway en cours (le premier nom connu à partir du segment en cours).
    pub fn current_name(&self) -> String {
        self.route.names.iter().skip(self.seg).find(|n| !n.is_empty()).cloned().unwrap_or_default()
    }

    /// Prochain virage marqué (> 35°) : (distance depuis l'avion, côté, taxiway pris, numéro du point).
    pub fn next_turn(&self) -> Option<(f64, String, String, usize)> {
        let pts = &self.route.points;
        for i in 1..pts.len().saturating_sub(1) {
            if self.cum[i] <= self.s + 5.0 { continue; }
            if self.cum[i] - self.cum[i - 1] < 8.0 { continue; }
            let b1 = bearing_deg(pts[i - 1].0, pts[i - 1].1, pts[i].0, pts[i].1);
            let b2 = bearing_deg(pts[i].0, pts[i].1, pts[i + 1].0, pts[i + 1].1);
            let d = ((b2 - b1 + 540.0) % 360.0) - 180.0;
            if d.abs() > 35.0 {
                let onto = self.route.names.get(i).cloned().unwrap_or_default();
                return Some((self.cum[i] - self.s, if d > 0.0 { "droite".into() } else { "gauche".into() }, onto, i));
            }
        }
        None
    }

    /// Prochaine piste à traverser : (distance, nom).
    pub fn next_crossing(&self) -> Option<(f64, String)> {
        self.route.names.iter().enumerate().skip(self.seg)
            .find(|(i, n)| n.starts_with("piste") && self.cum[*i] > self.s - 5.0)
            .map(|(i, n)| ((self.cum[i] - self.s).max(0.0), n.trim_start_matches("piste ").to_string()))
    }

    /// Flèche : direction du point visé (30 m + 3 s de roulage devant), lissée, figée à l'arrêt.
    pub fn guide(&mut self, lat: f64, lon: f64, hdg_true: f64, gs_kt: f64) -> Guide {
        let look = 30.0 + 3.0 * gs_kt * 0.514;
        let t = self.point_at(self.s + look);
        let brg = bearing_deg(lat, lon, t.0, t.1);
        let raw = ((brg - hdg_true + 540.0) % 360.0) - 180.0;
        let turn = match self.smooth {
            Some(prev) if gs_kt < 2.0 => prev,
            Some(prev) => { let d = ((raw - prev + 540.0) % 360.0) - 180.0; prev + 0.35 * d }
            None => raw,
        };
        self.smooth = Some(turn);
        let (turn_in, side, onto) = match self.next_turn() {
            Some((d, side, onto, _)) => (Some(d.round()), side, onto),
            None => (None, String::new(), String::new()),
        };
        let end = self.route.points.last().copied().unwrap_or((lat, lon));
        Guide { turn_deg: turn.round(), bearing: brg.round(), remaining_m: self.remaining().round(), next: self.current_name(),
                arrived: self.remaining() < 25.0 || haversine_m(lat, lon, end.0, end.1) < 25.0,
                turn_in_m: turn_in, turn_side: side, turn_onto: onto }
    }

    /// Consigne en clair : « Continue sur E pendant 300 m, puis à gauche sur DD ».
    pub fn instruction(&self) -> String {
        let r50 = |d: f64| ((d / 50.0).round() * 50.0).max(10.0) as i64;
        let cur = self.current_name();
        let on = if cur.is_empty() { String::new() } else if cur.starts_with("piste") { format!(" sur la {cur}") } else { format!(" sur {cur}") };
        let rem = self.remaining();
        if rem < 30.0 { return format!("Arrivé : {}", self.to); }
        if let Some((d, rwy)) = self.next_crossing().filter(|(d, _)| *d < 200.0) {
            return if d < 20.0 { format!("Traverse la piste {rwy} (autorisation reçue ?)") }
                   else { format!("Piste {rwy} à traverser dans {} m : maintiens avant si non autorisé", r50(d)) };
        }
        match self.next_turn() {
            Some((d, side, onto, _)) if d < rem - 20.0 => {
                let onto = if onto.is_empty() { String::new() } else { format!(" sur {onto}") };
                if d < 40.0 { format!("Tourne à {side}{onto}") }
                else { format!("Continue{on} pendant {} m, puis à {side}{onto}", r50(d)) }
            }
            _ => format!("Continue{on} jusqu'à : {} ({} m)", self.to, r50(rem)),
        }
    }

    /// Plan autour de l'avion (m, est/nord) : segments du réseau (0 taxiway, 2 piste), noms, itinéraire.
    pub fn map(&self, net: &TaxiNet, lat: f64, lon: f64, radius: f64) -> serde_json::Value {
        let mut edges = vec![];
        let mut labels: Vec<(f64, f64, String)> = vec![];
        for e in &net.edges {
            let (a, b) = (net.nodes[e.a], net.nodes[e.b]);
            let (x1, y1) = local_xy(lat, lon, a.0, a.1);
            let (x2, y2) = local_xy(lat, lon, b.0, b.1);
            let near = |x: f64, y: f64| x.abs() < radius && y.abs() < radius;
            if !near(x1, y1) && !near(x2, y2) { continue; }
            let k = if e.runway { 2 } else if !e.hot.is_empty() { 3 } else { 0 };
            edges.push([x1.round(), y1.round(), x2.round(), y2.round(), k as f64]);
            if !e.name.is_empty() && !e.runway {
                let (mx, my) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
                if near(mx, my) && !labels.iter().any(|(lx, ly, n)| *n == e.name && (lx - mx).hypot(ly - my) < 150.0) {
                    labels.push((mx.round(), my.round(), e.name.clone()));
                }
            }
        }
        let route: Vec<[f64; 2]> = self.route.points.iter().enumerate()
            .filter(|(i, _)| self.cum.get(i + 1).is_none_or(|c| *c >= self.s - 5.0))
            .map(|(_, p)| { let (x, y) = local_xy(lat, lon, p.0, p.1); [x.round(), y.round()] }).collect();
        let end = self.route.points.last().map(|p| { let (x, y) = local_xy(lat, lon, p.0, p.1); [x.round(), y.round()] });
        // noms des taxiways de l'itinéraire (mis en valeur sur le plan) et prochain virage (flèche en haut du plan)
        let on_route: Vec<&String> = self.route.via.iter().chain(self.route.names.iter()).collect();
        let labels: Vec<serde_json::Value> = labels.into_iter()
            .map(|(x, y, n)| { let r = on_route.contains(&&n); serde_json::json!([x, y, n, r]) }).collect();
        let turn = self.next_turn().filter(|(d, ..)| *d < self.remaining() - 20.0)
            .map(|(d, side, onto, _)| serde_json::json!([side, onto, d.round()]));
        serde_json::json!({ "r": radius, "aretes": edges, "noms": labels, "route": route, "fin": end, "virage": turn,
                            "reste": self.remaining().round(), "but": self.to })
    }
}

/// Distance du train avant devant la position de l'avion (point de référence X-Plane), en mètres.
/// `z` : dataref acf_gear_znodef[0] (négatif devant, en mètres ; en pieds sur certains avions). Défaut : 25 m (gros porteur).
pub fn nose_ahead_m(z: f64) -> f64 {
    let v = z.abs();
    let m = if v > 50.0 { v * 0.3048 } else { v };
    if (2.0..=45.0).contains(&m) { m } else { 25.0 }
}

/// Point à `d` mètres de (lat, lon) dans la direction `hdg` (négatif : derrière).
pub fn offset(lat: f64, lon: f64, hdg: f64, d: f64) -> (f64, f64) {
    let h = hdg.to_radians();
    (lat + d * h.cos() / 110_540.0, lon + d * h.sin() / (111_320.0 * lat.to_radians().cos()))
}

/// Accostage : (distance restante jusqu'à l'arrêt le long de l'axe du poste, écart latéral, positif = avion à
/// droite de l'axe). Négatif : point d'arrêt dépassé.
pub fn docking(g: &Gate, lat: f64, lon: f64) -> (f64, f64) {
    let (x, y) = local_xy(g.lat, g.lon, lat, lon);
    let h = g.hdg.to_radians();
    let (dx, dy) = (h.sin(), h.cos());
    let along = x * dx + y * dy;
    let lateral = x * dy - y * dx;
    (-along, lateral)
}

#[cfg(test)]
mod tests {
    use super::*;
    // petit aéroport : parking (1) - taxiway A (2,3) - point d'arrêt (3) - zone active (4) sur la piste 09/27
    fn net() -> TaxiNet {
        let mut b = Builder::default();
        for l in ["1201 48.0000 2.0000 both 1 parking", "1201 48.0010 2.0000 both 2 a", "1201 48.0020 2.0000 both 3 hold",
                  "1201 48.0025 2.0000 both 4 rwy", "1201 48.0025 2.0100 both 5 rwyend",
                  "1201 48.0010 2.0100 both 6 b", "1201 48.0020 2.0100 both 7 holdB",
                  "1202 1 2 twoway taxiway A", "1202 2 3 twoway taxiway A", "1202 3 4 twoway taxiway_E A", "1204 departure 09,27",
                  "1202 4 5 twoway runway 09/27", "1204 departure 09,27", "1202 2 6 twoway taxiway B", "1202 6 7 twoway taxiway C",
                  "1202 7 5 twoway taxiway C", "1204 departure 27,09", "1300 48.0000 2.0001 90 gate jets Porte 1"] {
            let t: Vec<&str> = l.split_whitespace().collect();
            assert!(b.line(&t));
        }
        b.net
    }
    #[test]
    fn itineraire() {
        let n = net();
        assert_eq!(n.gates.len(), 1);
        let mut h = n.holding_points("27"); h.sort();
        assert_eq!(h, vec![2, 6]);
        // seuil de la 27 à l'est (lon 2.01) : point d'arrêt C
        let r = n.route_to_runway(48.0, 2.0, "27", (48.0025, 2.0100)).unwrap();
        assert_eq!(r.via, vec!["A", "B", "C"]);
        assert!(r.crossings.is_empty());
        // seuil de la 09 à l'ouest : point d'arrêt sur A, tout droit
        let r = n.route_to_runway(48.0, 2.0, "09", (48.0025, 2.0)).unwrap();
        assert_eq!(r.via, vec!["A"]);
        assert_eq!(n.holding_at(48.0020, 2.0001), Some(vec!["09".to_string(), "27".to_string()]));
        assert_eq!(n.holding_at(48.0010, 2.0050), None);
        let g = Follow::new("point d'arrêt".into(), r.clone(), false).guide(48.0, 2.0, 0.0, 10.0);
        assert!(g.turn_deg.abs() < 5.0 && g.remaining_m > 200.0 && !g.arrived && g.next == "A");
        let g = Follow::new("point d'arrêt".into(), r.clone(), false).guide(48.0, 2.0, 90.0, 10.0);
        assert!((g.turn_deg + 90.0).abs() < 5.0);
        // A puis B (vers l'est) puis C (vers le nord) : virage à gauche au bout de B
        let r27 = n.route_to_runway(48.0, 2.0, "27", (48.0025, 2.0100)).unwrap();
        let mut f = Follow::new("point d'arrêt piste 27".into(), r27, false);
        f.update(48.0, 2.0);
        let g = f.guide(48.0, 2.0, 0.0, 10.0);
        assert!(g.turn_in_m.is_some(), "{g:?}");
        assert!(f.instruction().starts_with("Continue sur A pendant"), "{}", f.instruction());
        // on roule sur B vers l'est : la progression avance et ne recule pas quand on repasse près d'un point déjà vu
        f.update(48.0010, 2.0050);
        let s1 = f.s;
        assert!(s1 > 300.0, "{s1}");
        f.update(48.0010, 2.0001);
        assert!(f.s >= s1 - 0.1);
        assert_eq!(f.current_name(), "B");
        assert!(f.instruction().contains("à gauche sur C"), "{}", f.instruction());
        // écart à l'itinéraire mesuré
        f.update(48.0040, 2.0050);
        assert!(f.off_m > 200.0);
        // plan : segments, noms et itinéraire autour de l'avion
        let m = f.map(&n, 48.0010, 2.0050, 450.0);
        assert!(m["aretes"].as_array().unwrap().len() >= 4 && m["noms"].as_array().unwrap().iter().any(|l| l[2] == "B"));
        let back = n.route_to_point(48.0020, 2.0100, (48.0, 2.0001)).unwrap();
        assert_eq!(back.via, vec!["C", "B", "A"]);
    }
}

#[cfg(test)]
mod postes {
    use super::*;
    #[test]
    fn accostage() {
        let g = Gate { lat: 33.94, lon: -118.40, hdg: 0.0, kind: "gate".into(), types: "heavy|jets".into(), name: "52A".into() };
        // 20 m avant le poste, 3 m à l'est (à droite de l'axe, cap nord)
        let (rem, lat) = docking(&g, 33.94 - 20.0 / 110_540.0, -118.40 + 3.0 / (111_320.0 * 33.94f64.to_radians().cos()));
        assert!((rem - 20.0).abs() < 0.2 && (lat - 3.0).abs() < 0.2, "{rem} {lat}");
        // point d'entrée : 50 m derrière le poste
        let e = offset(g.lat, g.lon, g.hdg, -50.0);
        assert!((docking(&g, e.0, e.1).0 - 50.0).abs() < 0.2);
        let g2 = Gate { hdg: 90.0, ..g.clone() };
        let (rem, lat) = docking(&g2, 33.94, -118.40 - 10.0 / (111_320.0 * 33.94f64.to_radians().cos()));
        assert!((rem - 10.0).abs() < 0.2 && lat.abs() < 0.2);
    }
}
