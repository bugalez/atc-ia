//! Dossier de données, séparé du programme : configuration, voix, reconnaissance vocale,
//! cache des aéroports et historique des vols. Une mise à jour remplace tout le dossier
//! du programme sans jamais toucher à ce dossier.
//!
//! Emplacement, par ordre de priorité :
//! 1. l'option `--donnees <dossier>` ;
//! 2. la variable d'environnement `ATC_IA_DONNEES` ;
//! 3. un dossier `ATC-IA-donnees` à côté du dossier du programme
//!    (ex. `D:\Jeux\x-plane11\atc-ia` → `D:\Jeux\x-plane11\ATC-IA-donnees`).
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static DIR: OnceLock<PathBuf> = OnceLock::new();
pub const NAME: &str = "ATC-IA-donnees";
/// Ce qui est rangé dans le dossier de données (et déplacé depuis l'ancien emplacement).
const ITEMS: [&str; 5] = ["config.yaml", "piper", "whisper", "cache", "vols.json"];

/// Dossier du programme : celui qui contient Cargo.toml ou LISEZMOI.md, en remontant depuis l'exécutable.
pub fn program_root() -> PathBuf {
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let mut cur = exe.clone();
    while let Some(d) = cur {
        if d.join("Cargo.toml").is_file() || d.join("LISEZMOI.md").is_file() { return d; }
        cur = d.parent().map(Path::to_path_buf);
    }
    exe.unwrap_or_else(|| PathBuf::from("."))
}

/// Choisit le dossier de données (à appeler une fois, au démarrage).
pub fn init(args: &[String]) -> PathBuf {
    let chosen = args.iter().position(|a| a == "--donnees").and_then(|i| args.get(i + 1)).map(PathBuf::from)
        .or_else(|| std::env::var_os("ATC_IA_DONNEES").filter(|v| !v.is_empty()).map(PathBuf::from))
        .unwrap_or_else(|| {
            let root = program_root();
            root.parent().map(|p| p.join(NAME)).unwrap_or_else(|| root.join(NAME))
        });
    let _ = std::fs::create_dir_all(&chosen);
    let dir = std::fs::canonicalize(&chosen).map(strip_verbatim).unwrap_or(chosen);
    DIR.get_or_init(|| dir).clone()
}

/// `\\?\D:\…` → `D:\…` (plus lisible, et accepté partout).
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") { Some(r) if !r.starts_with("UNC") => PathBuf::from(r), _ => p }
}

/// Le dossier de données (le dossier courant si `init` n'a pas été appelé, ex. dans les tests).
pub fn dir() -> PathBuf {
    DIR.get().cloned().unwrap_or_else(|| PathBuf::from("."))
}

/// Chemin d'un fichier ou dossier dans le dossier de données.
pub fn path(name: &str) -> PathBuf { dir().join(name) }

/// Déplace dans le dossier de données ce qui se trouve encore à l'ancien emplacement
/// (dossier du programme, ou dossier courant). Ne remplace jamais rien.
pub fn migrate() -> Vec<String> {
    let data = dir();
    let mut moved = vec![];
    let mut sources = vec![program_root()];
    if let Ok(cwd) = std::env::current_dir() { if !sources.contains(&cwd) { sources.push(cwd); } }
    for src in sources {
        if same(&src, &data) { continue; }
        for item in ITEMS {
            let from = src.join(item);
            let to = data.join(item);
            if !from.exists() || to.exists() { continue; }
            if std::fs::rename(&from, &to).is_ok() || (copy_all(&from, &to).is_ok() && remove_all(&from)) {
                moved.push(format!("{item} ({})", src.display()));
            }
        }
    }
    moved
}

fn same(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) { (Ok(x), Ok(y)) => x == y, _ => a == b }
}

/// Copie récursive (quand le déplacement simple échoue, ex. vers un autre disque).
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

fn remove_all(p: &Path) -> bool {
    if p.is_dir() { std::fs::remove_dir_all(p).is_ok() } else { std::fs::remove_file(p).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copie_et_suppression() {
        let base = std::env::temp_dir().join(format!("atcia-data-{}", std::process::id()));
        let src = base.join("src");
        std::fs::create_dir_all(src.join("piper/voices")).unwrap();
        std::fs::write(src.join("piper/voices/a.onnx"), b"x").unwrap();
        copy_all(&src.join("piper"), &base.join("dst/piper")).unwrap();
        assert!(base.join("dst/piper/voices/a.onnx").is_file());
        assert!(remove_all(&src.join("piper")));
        assert!(!src.join("piper").exists());
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(strip_verbatim(PathBuf::from(r"\\?\D:\x")), PathBuf::from(r"D:\x"));
    }
}
