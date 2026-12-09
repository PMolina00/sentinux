//! Acceso al sistema de archivos: confinamiento a raices, listado y conteo de medios.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Video,
}

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp"];

/// Clasifica por extension (sin distinguir mayusculas) respetando la lista permitida.
pub fn classify(name: &str, exts: &[String]) -> Option<Kind> {
    let ext = Path::new(name).extension()?.to_str()?.to_lowercase();
    if !exts.contains(&ext) {
        return None;
    }
    Some(if IMAGE_EXTS.contains(&ext.as_str()) {
        Kind::Image
    } else {
        Kind::Video
    })
}

/// Raices resueltas (canonicalize); las que no existen se descartan.
pub fn canonical_roots(roots: &[String]) -> Vec<PathBuf> {
    roots
        .iter()
        .filter_map(|r| std::fs::canonicalize(r).ok())
        .collect()
}

/// Resuelve `path` (symlinks y `..` incluidos) y devuelve la ruta canonica solo si
/// cae dentro de alguna raiz canonica. `starts_with` compara por componentes,
/// por lo que `/mnt2` no cuenta como dentro de `/mnt`.
pub fn confine(roots: &[PathBuf], path: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    roots.iter().any(|r| real.starts_with(r)).then_some(real)
}

#[derive(Debug, Clone)]
pub struct MediaFile {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mtime: SystemTime,
    pub kind: Kind,
}

#[derive(Debug, Clone)]
pub struct DirEntryInfo {
    pub path: PathBuf,
    pub name: String,
    pub images: usize,
    pub videos: usize,
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Archivos multimedia de `dir` (no recursivo). Descarta los que escapan de las raices.
pub fn list_media(dir: &Path, exts: &[String], hidden: bool, roots: &[PathBuf]) -> Vec<MediaFile> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !hidden && is_hidden(&name) {
            continue;
        }
        let Some(kind) = classify(&name, exts) else {
            continue;
        };
        let Some(real) = confine(roots, &e.path()) else {
            continue;
        };
        let Ok(md) = std::fs::metadata(&real) else {
            continue;
        };
        if !md.is_file() {
            continue;
        }
        out.push(MediaFile {
            path: real,
            name,
            size: md.len(),
            mtime: md.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            kind,
        });
    }
    out
}

/// Cuenta (imagenes, videos) directos en `dir`.
pub fn count_media(dir: &Path, exts: &[String]) -> (usize, usize) {
    let (mut i, mut v) = (0, 0);
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if is_hidden(&n) {
                continue;
            }
            match classify(&n, exts) {
                Some(Kind::Image) => i += 1,
                Some(Kind::Video) => v += 1,
                None => {}
            }
        }
    }
    (i, v)
}

/// Subdirectorios navegables (confinados) con su conteo de medios, ordenados por nombre.
pub fn list_dirs(
    dir: &Path,
    exts: &[String],
    hidden: bool,
    roots: &[PathBuf],
) -> Vec<DirEntryInfo> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !hidden && is_hidden(&name) {
            continue;
        }
        let Some(real) = confine(roots, &e.path()) else {
            continue;
        };
        if !real.is_dir() {
            continue;
        }
        let (images, videos) = count_media(&real, exts);
        out.push(DirEntryInfo {
            path: real,
            name,
            images,
            videos,
        });
    }
    out.sort_by_key(|d| d.name.to_lowercase());
    out
}

pub fn dir_mtime(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir).ok()?.modified().ok()
}

pub fn human_size(b: u64) -> String {
    const U: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("galeria-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(&d).unwrap()
    }

    fn exts() -> Vec<String> {
        crate::config::DEFAULT_EXTS
            .iter()
            .map(std::string::ToString::to_string)
            .collect()
    }

    #[test]
    fn filtrado_de_extensiones() {
        let e = exts();
        assert_eq!(classify("a.JPG", &e), Some(Kind::Image));
        assert_eq!(classify("a.webp", &e), Some(Kind::Image));
        assert_eq!(classify("peli.MKV", &e), Some(Kind::Video));
        assert_eq!(classify("x.m4v", &e), Some(Kind::Video));
        assert_eq!(classify("notas.txt", &e), None);
        assert_eq!(classify("sinext", &e), None);
        assert_eq!(classify("jpg", &e), None);
        assert_eq!(classify("a.mp4", &["png".to_string()]), None);
    }

    #[test]
    fn confinamiento_basico_y_dotdot() {
        let base = tmpdir("conf");
        let root = base.join("root");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::create_dir_all(base.join("fuera")).unwrap();
        let roots = canonical_roots(&[root.to_string_lossy().into_owned()]);
        assert!(confine(&roots, &root.join("sub")).is_some());
        assert!(confine(&roots, &root).is_some());
        // ".." que sale de la raiz
        assert!(confine(
            &roots,
            &root.join("sub").join("..").join("..").join("fuera")
        )
        .is_none());
        // hermano con prefijo de nombre parecido
        std::fs::create_dir_all(base.join("root2")).unwrap();
        assert!(confine(&roots, &base.join("root2")).is_none());
        // inexistente
        assert!(confine(&roots, &root.join("nada")).is_none());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_que_escapa_se_rechaza() {
        let base = tmpdir("symlink");
        let root = base.join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(base.join("secreto")).unwrap();
        std::fs::write(base.join("secreto").join("a.jpg"), b"x").unwrap();
        std::os::unix::fs::symlink(base.join("secreto"), root.join("enlace")).unwrap();
        std::os::unix::fs::symlink(base.join("secreto").join("a.jpg"), root.join("b.jpg")).unwrap();
        let roots = canonical_roots(&[root.to_string_lossy().into_owned()]);
        assert!(confine(&roots, &root.join("enlace")).is_none());
        assert!(confine(&roots, &root.join("enlace").join("a.jpg")).is_none());
        assert!(list_dirs(&root, &exts(), true, &roots).is_empty());
        assert!(list_media(&root, &exts(), true, &roots).is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn listado_y_conteo() {
        let base = tmpdir("lista");
        std::fs::create_dir_all(base.join("fotos")).unwrap();
        std::fs::write(base.join("fotos").join("a.jpg"), b"12345").unwrap();
        std::fs::write(base.join("fotos").join("b.png"), b"1").unwrap();
        std::fs::write(base.join("fotos").join("c.mp4"), b"1").unwrap();
        std::fs::write(base.join("fotos").join(".oculta.jpg"), b"1").unwrap();
        std::fs::write(base.join("fotos").join("t.txt"), b"1").unwrap();
        let roots = vec![base.clone()];
        let dirs = list_dirs(&base, &exts(), false, &roots);
        assert_eq!(dirs.len(), 1);
        assert_eq!((dirs[0].images, dirs[0].videos), (2, 1));
        let m = list_media(&base.join("fotos"), &exts(), false, &roots);
        assert_eq!(m.len(), 3);
        let m2 = list_media(&base.join("fotos"), &exts(), true, &roots);
        assert_eq!(m2.len(), 4);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn tamanos() {
        assert_eq!(human_size(10), "10 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}
