//! Dateiaktionen über das Übertragen hinaus, für beide Seiten des Dateifensters:
//! Archive erstellen, entpacken und ansehen (ZIP, TAR, TAR.GZ/XZ/BZ2/ZST, 7Z, RAR), Kopieren und Verschieben auf
//! derselben Seite, Duplizieren, Verknüpfungen, Eigenschaften mit Prüfsummen, freier Platz und Suche im Inhalt.
//!
//! Server: kleine Shell-Skripte über SSH (alle Pfade mit `scp::quote`), die die Werkzeuge des Servers nehmen und
//! der Reihe nach ausweichen (zip → 7z → bsdtar → python3). Lokal: in Rust (zip, tar, flate2); was Rust nicht
//! schreibt oder liest (xz, bzip2, zstd, 7z, rar), auf dem Desktop über `tar` des Systems (bsdtar auf macOS und
//! Windows liest fast alles). Nichts wird still überschrieben: belegte Ziele geben `EXISTS:` zurück.

use crate::scp::quote;
use crate::sftp::{rjoin, valid_name, Entry, EXISTS};
use serde::Serialize;
use std::path::Path;

// ---------- Formate ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fmt {
    Zip,
    Tar,
    TarGz,
    TarXz,
    TarBz2,
    TarZst,
    SevenZ,
    Rar,
    /// Einzelne gepackte Datei (.gz, .xz, .bz2, .zst): `(Endung, Programm)`.
    Single(&'static str, &'static str),
}

/// Format an der Endung erkennen (gross/klein egal).
pub fn fmt_of(name: &str) -> Option<Fmt> {
    let n = name.to_lowercase();
    let ends = |e: &[&str]| e.iter().any(|x| n.ends_with(x));
    Some(if ends(&[".zip", ".jar", ".war", ".apk", ".epub", ".docx", ".xlsx", ".pptx", ".odt", ".nupkg", ".vsix"]) {
        Fmt::Zip
    } else if ends(&[".tar.gz", ".tgz"]) {
        Fmt::TarGz
    } else if ends(&[".tar.xz", ".txz"]) {
        Fmt::TarXz
    } else if ends(&[".tar.bz2", ".tbz2", ".tbz"]) {
        Fmt::TarBz2
    } else if ends(&[".tar.zst", ".tzst"]) {
        Fmt::TarZst
    } else if ends(&[".tar"]) {
        Fmt::Tar
    } else if ends(&[".7z"]) {
        Fmt::SevenZ
    } else if ends(&[".rar"]) {
        Fmt::Rar
    } else if ends(&[".gz"]) {
        Fmt::Single(".gz", "gzip")
    } else if ends(&[".xz"]) {
        Fmt::Single(".xz", "xz")
    } else if ends(&[".bz2"]) {
        Fmt::Single(".bz2", "bzip2")
    } else if ends(&[".zst"]) {
        Fmt::Single(".zst", "zstd")
    } else {
        return None;
    })
}

/// Format zum Erstellen aus der Wahl in der Oberfläche.
pub fn fmt_for_create(f: &str) -> Result<Fmt, String> {
    Ok(match f {
        "zip" => Fmt::Zip,
        "tar" => Fmt::Tar,
        "tar.gz" => Fmt::TarGz,
        "tar.xz" => Fmt::TarXz,
        "tar.bz2" => Fmt::TarBz2,
        "tar.zst" => Fmt::TarZst,
        "7z" => Fmt::SevenZ,
        _ => return Err(format!("Unbekanntes Archivformat: {f}")),
    })
}

/// Name ohne Archiv-Endung («site.tar.gz» → «site»), für den Ordner beim Entpacken.
pub fn stem(name: &str) -> String {
    let n = name.to_lowercase();
    for e in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tgz", ".txz", ".tbz2", ".tbz", ".tzst", ".tar", ".zip", ".7z", ".rar", ".gz", ".xz", ".bz2", ".zst", ".jar", ".war", ".apk", ".epub", ".nupkg", ".vsix"] {
        if n.ends_with(e) && name.len() > e.len() {
            return name[..name.len() - e.len()].to_string();
        }
    }
    match name.rsplit_once('.') {
        Some((s, _)) if !s.is_empty() => s.to_string(),
        _ => format!("{name} entpackt"),
    }
}

/// Stufe «fast», «normal», «best» → 1, 6, 9.
fn level(l: &str) -> u32 {
    match l {
        "fast" => 1,
        "best" => 9,
        _ => 6,
    }
}

// ---------- Server: Skripte ----------

/// Fehlertext-Anfang: auf dem Server fehlt ein Werkzeug (die Oberfläche erklärt, was zu installieren ist).
pub const NOTOOL: &str = "NOTOOL:";
/// Fehlertext-Anfang: Archiv braucht ein Passwort.
pub const PASSWORD: &str = "PASSWORD:";

/// Erstes vorhandene 7-Zip auf dem Server in `$Z` (leer, wenn keins).
const FIND_7Z: &str = "Z=; for z in 7zz 7z 7za; do command -v $z >/dev/null 2>&1 && Z=$z && break; done; ";

/// Archiv `out` in `dir` aus den Einträgen `names` (Namen in `dir`) erstellen.
pub fn create_script(dir: &str, names: &[String], out: &str, fmt: Fmt, lvl: &str) -> Result<String, String> {
    valid_name(out)?;
    if names.is_empty() {
        return Err("Nichts ausgewählt".into());
    }
    for n in names {
        valid_name(n)?;
    }
    let d = quote(dir)?;
    let o = quote(out)?;
    // «./name»: Namen mit «-» am Anfang sind so nie Optionen, bei jedem Werkzeug.
    let files = names.iter().map(|n| quote(&format!("./{n}"))).collect::<Result<Vec<_>, _>>()?.join(" ");
    let l = level(lvl);
    let msg = quote(&format!("{EXISTS}«{out}» gibt es dort schon"))?;
    let gnu = "tar --version 2>/dev/null | grep -q GNU";
    let tool = |t: &str| quote(&format!("{NOTOOL}{t}")).unwrap_or_default();
    let body = match fmt {
        Fmt::Zip => format!(
            "{FIND_7Z}if command -v zip >/dev/null 2>&1; then zip -r -q -y -{l} {o} {files}; \
             elif [ -n \"$Z\" ]; then $Z a -tzip -mx={l} -bd -y {o} {files} >/dev/null; \
             elif command -v bsdtar >/dev/null 2>&1; then bsdtar -a -cf {o} {files}; \
             elif command -v python3 >/dev/null 2>&1; then python3 -m zipfile -c {o} {files}; \
             else printf '%s\\n' {} >&2; exit 127; fi",
            tool("zip")
        ),
        Fmt::Tar => format!("tar -cf {o} -- {files}"),
        Fmt::TarGz => format!("if {gnu}; then tar -I 'gzip -{l}' -cf {o} -- {files}; else tar -czf {o} -- {files}; fi"),
        Fmt::TarXz => format!("command -v xz >/dev/null 2>&1 || {{ printf '%s\\n' {} >&2; exit 127; }}; if {gnu}; then tar -I 'xz -T0 -{l}' -cf {o} -- {files}; else tar -cJf {o} -- {files}; fi", tool("xz")),
        Fmt::TarBz2 => format!("command -v bzip2 >/dev/null 2>&1 || {{ printf '%s\\n' {} >&2; exit 127; }}; if {gnu}; then tar -I 'bzip2 -{l}' -cf {o} -- {files}; else tar -cjf {o} -- {files}; fi", tool("bzip2")),
        Fmt::TarZst => format!("command -v zstd >/dev/null 2>&1 || {{ printf '%s\\n' {} >&2; exit 127; }}; if {gnu}; then tar -I 'zstd -q -T0 -{}' -cf {o} -- {files}; else tar --zstd -cf {o} -- {files}; fi", tool("zstd"), l * 2),
        Fmt::SevenZ => format!("{FIND_7Z}[ -n \"$Z\" ] || {{ printf '%s\\n' {} >&2; exit 127; }}; $Z a -t7z -mx={l} -bd -y {o} {files} >/dev/null", tool("7z")),
        Fmt::Rar | Fmt::Single(..) => return Err("In diesem Format erstellt Sesam keine Archive".into()),
    };
    // Bei Fehler kein halbes Archiv liegen lassen.
    Ok(format!("cd -- {d} || exit 1; if [ -e {o} ]; then printf '%s\\n' {msg} >&2; exit 3; fi; {{ {body}; }} || {{ rc=$?; rm -f -- {o}; exit $rc; }}"))
}

/// Befehl, der `$A` (Archiv, absolut) in den aktuellen Ordner entpackt, ohne Vorhandenes zu überschreiben.
fn unpack_cmd(fmt: Fmt, out_name: &str) -> Result<String, String> {
    let tool = |t: &str| quote(&format!("{NOTOOL}{t}")).unwrap_or_default();
    let pw = quote(&format!("{PASSWORD}passwortgeschützt"))?;
    Ok(match fmt {
        // unzip -P '' : bei Passwort kein Warten auf die Tastatur, sondern ein Fehler, den wir erkennen.
        Fmt::Zip => format!(
            "{FIND_7Z}if command -v unzip >/dev/null 2>&1; then unzip -q -n -P '' \"$A\" 2>\"$E\" || {{ grep -qi 'password\\|passwort' \"$E\" && {{ printf '%s\\n' {pw} >&2; exit 4; }}; cat \"$E\" >&2; exit 1; }}; \
             elif [ -n \"$Z\" ]; then $Z x -aos -bd -p -y \"$A\" >/dev/null 2>\"$E\" || {{ grep -qi 'password\\|passwort' \"$E\" && {{ printf '%s\\n' {pw} >&2; exit 4; }}; cat \"$E\" >&2; exit 1; }}; \
             elif command -v bsdtar >/dev/null 2>&1; then bsdtar -xkf \"$A\"; \
             elif command -v python3 >/dev/null 2>&1; then python3 -c 'import os,sys,zipfile\nz=zipfile.ZipFile(sys.argv[1])\nfor m in z.infolist():\n  if not os.path.exists(m.filename): z.extract(m)' \"$A\"; \
             else printf '%s\\n' {} >&2; exit 127; fi",
            tool("unzip")
        ),
        Fmt::Tar | Fmt::TarGz => "tar -xkf \"$A\"".into(),
        Fmt::TarXz => format!("command -v xz >/dev/null 2>&1 || {{ printf '%s\\n' {} >&2; exit 127; }}; tar -xkf \"$A\"", tool("xz")),
        Fmt::TarBz2 => format!("command -v bzip2 >/dev/null 2>&1 || {{ printf '%s\\n' {} >&2; exit 127; }}; tar -xkf \"$A\"", tool("bzip2")),
        Fmt::TarZst => format!("command -v zstd >/dev/null 2>&1 || {{ printf '%s\\n' {} >&2; exit 127; }}; tar -xkf \"$A\"", tool("zstd")),
        Fmt::SevenZ => format!(
            "{FIND_7Z}if [ -n \"$Z\" ]; then $Z x -aos -bd -p -y \"$A\" >/dev/null 2>\"$E\" || {{ grep -qi 'password\\|passwort' \"$E\" && {{ printf '%s\\n' {pw} >&2; exit 4; }}; cat \"$E\" >&2; exit 1; }}; \
             elif command -v bsdtar >/dev/null 2>&1; then bsdtar -xkf \"$A\"; else printf '%s\\n' {} >&2; exit 127; fi",
            tool("7z")
        ),
        Fmt::Rar => format!(
            "{FIND_7Z}if command -v unrar >/dev/null 2>&1; then unrar x -o- -p- -idq \"$A\"; elif [ -n \"$Z\" ]; then $Z x -aos -bd -p -y \"$A\" >/dev/null; \
             elif command -v bsdtar >/dev/null 2>&1; then bsdtar -xkf \"$A\"; else printf '%s\\n' {} >&2; exit 127; fi",
            tool("unrar")
        ),
        Fmt::Single(_, prog) => {
            let o = quote(out_name)?;
            format!("command -v {prog} >/dev/null 2>&1 || {{ printf '%s\\n' {} >&2; exit 127; }}; [ -e {o} ] || {prog} -dc \"$A\" > {o}", tool(prog))
        }
    })
}

/// Entpacken. `mode`: «here» = direkt in `dest_dir` (Vorhandenes bleibt), «folder» = in einen neuen Ordner
/// «Name» (bzw. «Name (2)»), «auto» = wie der Finder: liegt im Archiv genau ein Eintrag oben, kommt er direkt
/// nach `dest_dir` (wenn der Name frei ist), sonst in den neuen Ordner. Ausgabe: der neue Name in `dest_dir`.
pub fn extract_script(archive: &str, dest_dir: &str, mode: &str) -> Result<String, String> {
    let name = archive.rsplit('/').next().unwrap_or(archive);
    let fmt = fmt_of(name).ok_or_else(|| format!("«{name}» ist kein bekanntes Archiv"))?;
    let base = stem(name);
    valid_name(&base)?;
    let (a, d) = (quote(archive)?, quote(dest_dir)?);
    let b = quote(&base)?;
    let head = format!("A={a}; cd -- {d} || exit 1; E=$(mktemp) || exit 1; trap 'rm -f \"$E\"' EXIT; ");
    if mode == "here" {
        return Ok(format!("{head}{}; printf '%s\\n' {b}", unpack_cmd(fmt, &base)?));
    }
    // In einen versteckten Ordner daneben entpacken, dann umziehen: so bleibt bei Fehlern nichts Halbes sichtbar.
    let unique = "d=\"$B\"; i=2; while [ -e \"$d\" ] || [ -L \"$d\" ]; do d=\"$B ($i)\"; i=$((i+1)); done";
    let auto = if mode == "auto" {
        "n=$(ls -A \"$T\" | wc -l); if [ \"$n\" -eq 1 ]; then one=$(ls -A \"$T\"); if [ ! -e \"./$one\" ] && [ ! -L \"./$one\" ]; then mv -- \"$T/$one\" \"./$one\" && rmdir -- \"$T\" && printf '%s\\n' \"$one\"; exit $?; fi; fi; "
    } else {
        ""
    };
    Ok(format!(
        "{head}B={b}; T=$(mktemp -d ./.sesam-entpacken.XXXXXX) || exit 1; \
         ( cd -- \"$T\" && {} ) || {{ rc=$?; rm -rf -- \"$T\"; exit $rc; }}; {auto}{unique}; mv -- \"$T\" \"$d\" && printf '%s\\n' \"$d\"",
        unpack_cmd(fmt, &base)?
    ))
}

/// Inhalt eines Archivs auflisten: eine Zeile je Eintrag «Grösse<TAB>Name» (Grösse leer, wenn unbekannt).
pub fn list_script(archive: &str) -> Result<String, String> {
    let name = archive.rsplit('/').next().unwrap_or(archive);
    let fmt = fmt_of(name).ok_or_else(|| format!("«{name}» ist kein bekanntes Archiv"))?;
    let a = quote(archive)?;
    let tool = |t: &str| quote(&format!("{NOTOOL}{t}")).unwrap_or_default();
    // tar -tv: Spalte 3 (GNU) bzw. 5 (BSD) ist die Grösse; der Name ist der Rest der Zeile.
    let tar = format!(
        "tar -tvf {a} | awk '{{ if ($2 ~ /\\//) {{ s=$3; f=6 }} else {{ s=$5; f=9 }} n=\"\"; for(i=f;i<=NF;i++) n=n (i>f?\" \":\"\") $i; sub(/ -> .*/, \"\", n); print s \"\\t\" n }}'"
    );
    Ok(match fmt {
        Fmt::Zip => format!(
            "{FIND_7Z}if command -v unzip >/dev/null 2>&1; then unzip -Z -l {a} | awk 'NF>=10 && $1 ~ /^[-dlrwxs]/ {{ n=\"\"; for(i=10;i<=NF;i++) n=n (i>10?\" \":\"\") $i; print $4 \"\\t\" n }}'; \
             elif command -v python3 >/dev/null 2>&1; then python3 -c 'import sys,zipfile\nfor m in zipfile.ZipFile(sys.argv[1]).infolist(): print(\"%d\\t%s\" % (m.file_size, m.filename))' {a}; \
             elif command -v bsdtar >/dev/null 2>&1; then bsdtar -tf {a} | sed 's/^/\\t/'; \
             elif [ -n \"$Z\" ]; then $Z l -slt -ba {a} | awk -F' = ' '/^Path = /{{p=$2}} /^Size = /{{print $2 \"\\t\" p}}'; \
             else printf '%s\\n' {} >&2; exit 127; fi",
            tool("unzip")
        ),
        Fmt::Tar | Fmt::TarGz | Fmt::TarXz | Fmt::TarBz2 | Fmt::TarZst => tar,
        Fmt::SevenZ | Fmt::Rar => format!(
            "{FIND_7Z}if [ -n \"$Z\" ]; then $Z l -slt -ba {a} | awk -F' = ' '/^Path = /{{p=$2}} /^Size = /{{print $2 \"\\t\" p}}'; \
             elif command -v bsdtar >/dev/null 2>&1; then bsdtar -tf {a} | sed 's/^/\\t/'; else printf '%s\\n' {} >&2; exit 127; fi",
            tool("7z")
        ),
        Fmt::Single(ext, _) => format!("printf '\\t%s\\n' {}", quote(name.strip_suffix(ext).unwrap_or(name))?),
    })
}

/// Kopieren («copy») oder verschieben («move») nach `dest_dir/name`; nie über Vorhandenes.
pub fn copy_script(op: &str, src: &str, dest_dir: &str, name: &str) -> Result<String, String> {
    valid_name(name)?;
    if crate::sftp::rparent(src).is_none() {
        return Err("Das Wurzelverzeichnis lässt sich nicht kopieren oder verschieben".into());
    }
    let t = rjoin(dest_dir, name);
    if t == src || t.starts_with(&format!("{}/", src.trim_end_matches('/'))) {
        return Err("Ein Ordner lässt sich nicht in sich selbst kopieren oder verschieben".into());
    }
    let (s, tq) = (quote(src)?, quote(&t)?);
    let msg = quote(&format!("{EXISTS}«{name}» gibt es dort schon"))?;
    let cmd = match op {
        "copy" => format!("cp -pPR -- {s} {tq}"),
        "move" => format!("mv -- {s} {tq}"),
        "link" => format!("ln -s -- {s} {tq}"),
        _ => return Err("Unbekannte Aktion".into()),
    };
    Ok(format!("if [ -e {tq} ] || [ -L {tq} ]; then printf '%s\\n' {msg} >&2; exit 3; fi; {cmd}"))
}

/// Eigenschaften: eine Zeile «Art|Grösse|Besitzer|Gruppe|Rechte|Geändert|Zugriff|Erstellt|Verknüpfung|Links|Inode»,
/// danach (wenn vorhanden) die Beschreibung von `file`. Linux `stat -c`, BSD/macOS `stat -f`.
pub fn props_script(path: &str) -> Result<String, String> {
    let p = quote(path)?;
    Ok(format!(
        "stat -c '%F|%s|%U|%G|%a|%Y|%X|%W|%N|%h|%i' -- {p} 2>/dev/null || stat -f '%HT|%z|%Su|%Sg|%Lp|%m|%a|%B|%Y|%l|%i' -- {p} || exit 1; \
         if command -v file >/dev/null 2>&1; then file -b -- {p} 2>/dev/null | head -n 1; fi"
    ))
}

/// Ordnerinhalt zählen und Grösse: «Dateien Ordner KiB».
pub fn count_script(path: &str) -> Result<String, String> {
    let p = quote(path)?;
    Ok(format!("printf '%s %s %s\\n' \"$(find {p} -type f 2>/dev/null | wc -l)\" \"$(find {p} -mindepth 1 -type d 2>/dev/null | wc -l)\" \"$(du -sk -- {p} 2>/dev/null | cut -f1)\""))
}

/// Prüfsumme («md5», «sha1», «sha256», «sha512»); GNU-Werkzeuge, sonst shasum/md5 (macOS, BSD).
pub fn hash_script(path: &str, algo: &str) -> Result<String, String> {
    let p = quote(path)?;
    Ok(match algo {
        "md5" => format!("if command -v md5sum >/dev/null 2>&1; then md5sum -- {p} | cut -d' ' -f1; else md5 -q {p}; fi"),
        "sha1" => format!("if command -v sha1sum >/dev/null 2>&1; then sha1sum -- {p}; else shasum -a 1 -- {p}; fi | cut -d' ' -f1"),
        "sha256" => format!("if command -v sha256sum >/dev/null 2>&1; then sha256sum -- {p}; else shasum -a 256 -- {p}; fi | cut -d' ' -f1"),
        "sha512" => format!("if command -v sha512sum >/dev/null 2>&1; then sha512sum -- {p}; else shasum -a 512 -- {p}; fi | cut -d' ' -f1"),
        _ => return Err("Unbekannte Prüfsumme".into()),
    })
}

/// Freier Platz am Ort: «gesamt frei» in Byte (POSIX-Ausgabe von df in KiB).
pub fn free_script(path: &str) -> Result<String, String> {
    let p = quote(path)?;
    Ok(format!("df -Pk -- {p} | awk 'NR==2 {{ printf \"%.0f %.0f\\n\", $2*1024, $4*1024 }}'"))
}

/// Text in Dateien unter `dir` suchen (ohne Binärdateien, ohne Papierkorb von Sesam); höchstens 500 Treffer.
pub fn grep_script(dir: &str, text: &str, case: bool, hidden: bool) -> Result<String, String> {
    if text.is_empty() {
        return Err("Suchtext fehlt".into());
    }
    let (d, t) = (quote(dir)?, quote(text)?);
    let i = if case { "" } else { "i" };
    // find statt grep -r: BSD-grep (macOS) vergleicht --exclude-dir mit dem ganzen Pfad «./…» und fände nichts.
    let skip = if hidden { crate::sftp::TRASH } else { ".?*" };
    // Ausgabe relativ zum Ordner («./a/b» → «a/b»), Code 1 (keine Treffer) ist kein Fehler.
    Ok(format!("cd -- {d} || exit 1; find . -name '{skip}' -prune -o -type f -exec grep -Il{i}F -e {t} {{}} + 2>/dev/null | head -n 500 | sed 's|^\\./||'; exit 0"))
}

/// Benutzer und Gruppen auf dem Server (für den Rechte-Dialog): Benutzer, eine Zeile «--», Gruppen.
pub const OWNERS_SCRIPT: &str = "{ getent passwd 2>/dev/null || cat /etc/passwd; } | cut -d: -f1 | sort -u; echo --; { getent group 2>/dev/null || cat /etc/group; } | cut -d: -f1 | sort -u";

/// Getrennte Rechte für Ordner und Dateien darin (z. B. 755/644), rekursiv mit find.
pub fn split_perms_script(path: &str, dir_mode: u32, file_mode: u32) -> Result<String, String> {
    if dir_mode > 0o7777 || file_mode > 0o7777 {
        return Err("Ungültige Rechte".into());
    }
    let p = quote(path)?;
    Ok(format!("find {p} -type d -exec chmod {dir_mode:o} {{}} + && find {p} -type f -exec chmod {file_mode:o} {{}} +"))
}

// ---------- Lokal ----------

fn io(p: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", p.display())
}

fn exists(p: &Path) -> bool {
    p.symlink_metadata().is_ok()
}

/// Rekursiv kopieren, Verknüpfungen als Verknüpfungen (wo das System das kann).
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    let m = from.symlink_metadata().map_err(|e| io(from, e))?;
    if m.file_type().is_symlink() {
        #[cfg(unix)]
        return std::os::unix::fs::symlink(std::fs::read_link(from).map_err(|e| io(from, e))?, to).map_err(|e| io(to, e));
        #[cfg(not(unix))]
        return std::fs::copy(from, to).map(|_| ()).map_err(|e| io(from, e));
    }
    if m.is_dir() {
        std::fs::create_dir(to).map_err(|e| io(to, e))?;
        for e in std::fs::read_dir(from).map_err(|e| io(from, e))? {
            let e = e.map_err(|e| io(from, e))?;
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
        let _ = std::fs::set_permissions(to, m.permissions());
        return Ok(());
    }
    std::fs::copy(from, to).map(|_| ()).map_err(|e| io(from, e))
}

/// Lokal kopieren, verschieben oder verknüpfen nach `dest_dir/name`; nie über Vorhandenes. Gibt den neuen Pfad zurück.
pub fn local_copy(op: &str, src: &str, dest_dir: &str, name: &str) -> Result<String, String> {
    valid_name(name)?;
    let (from, to) = (Path::new(src), Path::new(dest_dir).join(name));
    if exists(&to) {
        return Err(format!("{EXISTS}«{name}» gibt es dort schon"));
    }
    if to.starts_with(from) {
        return Err("Ein Ordner lässt sich nicht in sich selbst kopieren oder verschieben".into());
    }
    match op {
        "copy" => {
            if let Err(e) = copy_tree(from, &to) {
                let _ = if to.is_dir() { std::fs::remove_dir_all(&to) } else { std::fs::remove_file(&to) };
                return Err(e);
            }
        }
        "move" => {
            if std::fs::rename(from, &to).is_err() {
                // Anderes Laufwerk: kopieren, dann das Original entfernen.
                copy_tree(from, &to)?;
                let r = if from.is_dir() { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) };
                r.map_err(|e| io(from, e))?;
            }
        }
        "link" => {
            #[cfg(unix)]
            std::os::unix::fs::symlink(from, &to).map_err(|e| io(&to, e))?;
            #[cfg(windows)]
            {
                let r = if from.is_dir() { std::os::windows::fs::symlink_dir(from, &to) } else { std::os::windows::fs::symlink_file(from, &to) };
                r.map_err(|e| format!("{}: {e}. Windows erlaubt Verknüpfungen nur mit Entwicklermodus oder als Administrator.", to.display()))?;
            }
        }
        _ => return Err("Unbekannte Aktion".into()),
    }
    Ok(to.to_string_lossy().into_owned())
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Props {
    pub kind: String,
    pub size: u64,
    pub modified: Option<u64>,
    pub accessed: Option<u64>,
    pub created: Option<u64>,
    pub perm: Option<u32>,
    pub owner: String,
    pub group: String,
    pub link: Option<String>,
    pub links: Option<u64>,
    pub describe: String,
}

fn secs(t: std::io::Result<std::time::SystemTime>) -> Option<u64> {
    t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs())
}

pub fn local_props(path: &str) -> Result<Props, String> {
    let p = Path::new(path);
    let lm = p.symlink_metadata().map_err(|e| io(p, e))?;
    let link = lm.file_type().is_symlink().then(|| std::fs::read_link(p).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default());
    let m = std::fs::metadata(p).unwrap_or(lm);
    let mut out = Props {
        kind: if m.is_dir() { "Ordner".into() } else { "Datei".into() },
        size: if m.is_dir() { 0 } else { m.len() },
        modified: secs(m.modified()),
        accessed: secs(m.accessed()),
        created: secs(m.created()),
        link,
        ..Default::default()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        out.perm = Some(m.mode() & 0o7777);
        out.owner = m.uid().to_string();
        out.group = m.gid().to_string();
        out.links = Some(m.nlink());
    }
    Ok(out)
}

/// Ordner zählen: (Dateien, Ordner, Byte); höchstens 200 000 Einträge.
pub fn local_count(path: &str) -> Result<(u64, u64, u64), String> {
    let (mut f, mut d, mut b) = (0, 0, 0);
    for e in walkdir::WalkDir::new(path).min_depth(1).into_iter().filter_map(Result::ok).take(200_000) {
        if e.file_type().is_dir() {
            d += 1;
        } else {
            f += 1;
            b += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    Ok((f, d, b))
}

pub fn local_hash(path: &str, algo: &str) -> Result<String, String> {
    use sha2::Digest;
    fn run<D: sha2::Digest + std::io::Write>(path: &str, mut h: D) -> Result<String, String> {
        let mut f = std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?;
        std::io::copy(&mut f, &mut h).map_err(|e| format!("{path}: {e}"))?;
        Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }
    match algo {
        "md5" => run(path, md5_10::Md5::new()),
        "sha1" => run(path, sha1::Sha1::new()),
        "sha256" => run(path, sha2::Sha256::new()),
        "sha512" => run(path, sha2::Sha512::new()),
        _ => Err("Unbekannte Prüfsumme".into()),
    }
}

/// (gesamt, frei) in Byte für das Laufwerk von `path`.
pub fn local_free(path: &str) -> Result<(u64, u64), String> {
    #[cfg(unix)]
    {
        let c = std::ffi::CString::new(path).map_err(|e| e.to_string())?;
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: gültiger C-String, `s` ist beschreibbar.
        if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let f = s.f_frsize as u64;
        Ok((s.f_blocks as u64 * f, s.f_bavail as u64 * f))
    }
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let (mut free, mut total) = (0u64, 0u64);
        // SAFETY: Zeiger auf lokale Variablen.
        unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path), Some(&mut free), Some(&mut total), None) }.map_err(|e| e.to_string())?;
        Ok((total, free))
    }
    #[cfg(not(any(unix, windows)))]
    Err("Nicht verfügbar".into())
}

/// Rechte lokal (macOS, Linux); `file_mode`: rekursiv getrennt für Dateien.
pub fn local_chmod(path: &str, mode: u32, recursive: bool, file_mode: Option<u32>) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if mode > 0o7777 || file_mode.is_some_and(|m| m > 0o7777) {
            return Err("Ungültige Rechte".into());
        }
        let set = |p: &Path, m: u32| std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).map_err(|e| io(p, e));
        set(Path::new(path), mode)?;
        if recursive {
            for e in walkdir::WalkDir::new(path).min_depth(1).follow_links(false).into_iter().filter_map(Result::ok) {
                if e.path_is_symlink() {
                    continue;
                }
                set(e.path(), if e.file_type().is_dir() { mode } else { file_mode.unwrap_or(mode) })?;
            }
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode, recursive, file_mode);
        Err("Unter Windows regeln Freigaben und Sicherheit im Explorer die Rechte (Eigenschaften › Sicherheit).".into())
    }
}

/// Text in Dateien suchen (Gross/klein egal, ohne Binärdateien, Dateien bis 20 MB); relative Pfade, höchstens 500.
pub fn local_grep(dir: &str, text: &str, case: bool, hidden: bool) -> Result<Vec<Entry>, String> {
    if text.is_empty() {
        return Err("Suchtext fehlt".into());
    }
    let needle: Vec<u8> = if case { text.as_bytes().to_vec() } else { text.to_lowercase().into_bytes() };
    let root = Path::new(dir);
    let mut out = Vec::new();
    let walk = walkdir::WalkDir::new(root).min_depth(1).into_iter().filter_entry(|e| hidden || !e.file_name().to_string_lossy().starts_with('.'));
    for e in walk.filter_map(Result::ok).take(100_000) {
        if !e.file_type().is_file() {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if m.len() > 20_000_000 {
            continue;
        }
        let Ok(mut data) = std::fs::read(e.path()) else { continue };
        if data.iter().take(8000).any(|b| *b == 0) {
            continue;
        }
        if !case {
            data = String::from_utf8_lossy(&data).to_lowercase().into_bytes();
        }
        if data.windows(needle.len()).any(|w| w == needle.as_slice()) {
            let rel = e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().into_owned();
            out.push(Entry { name: rel, dir: false, size: m.len(), modified: secs(m.modified()), perm: None });
            if out.len() >= 500 {
                break;
            }
        }
    }
    Ok(out)
}

fn zip_time(t: Option<std::time::SystemTime>) -> zip::DateTime {
    use chrono::{Datelike, Timelike};
    let d: chrono::DateTime<chrono::Local> = t.unwrap_or_else(std::time::SystemTime::now).into();
    zip::DateTime::from_date_and_time(d.year().clamp(1980, 2107) as u16, d.month() as u8, d.day() as u8, d.hour() as u8, d.minute() as u8, d.second().min(59) as u8).unwrap_or_default()
}

/// Lokales Archiv aus `names` in `dir` erstellen. ZIP (auf Wunsch mit AES-256-Passwort), TAR und TAR.GZ in Rust;
/// die übrigen Formate auf dem Desktop über `tar` des Systems. Gibt den Pfad zurück.
pub fn local_create(dir: &str, names: &[String], out: &str, format: &str, lvl: &str, password: Option<&str>) -> Result<String, String> {
    valid_name(out)?;
    let base = Path::new(dir);
    let target = base.join(out);
    if exists(&target) {
        return Err(format!("{EXISTS}«{out}» gibt es dort schon"));
    }
    for n in names {
        valid_name(n)?;
    }
    let r = (|| -> Result<(), String> {
        match fmt_for_create(format)? {
            Fmt::Zip => {
                let f = std::fs::File::create(&target).map_err(|e| io(&target, e))?;
                let mut z = zip::ZipWriter::new(std::io::BufWriter::new(f));
                for n in names {
                    for e in walkdir::WalkDir::new(base.join(n)).follow_links(false).sort_by_file_name() {
                        let e = e.map_err(|e| e.to_string())?;
                        let rel = e.path().strip_prefix(base).unwrap_or(e.path()).to_string_lossy().replace('\\', "/");
                        let m = e.metadata().map_err(|err| io(e.path(), err))?;
                        let mut o = zip::write::SimpleFileOptions::default()
                            .compression_method(zip::CompressionMethod::Deflated)
                            .compression_level(Some(level(lvl) as i64))
                            .last_modified_time(zip_time(m.modified().ok()))
                            .large_file(m.len() > u32::MAX as u64);
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            o = o.unix_permissions(m.permissions().mode() & 0o7777);
                        }
                        if e.file_type().is_dir() {
                            z.add_directory(format!("{rel}/"), o).map_err(|e| e.to_string())?;
                            continue;
                        }
                        if e.file_type().is_symlink() {
                            continue; // shortcut: Verknüpfungen fehlen im ZIP; für Server-Inhalte TAR nehmen.
                        }
                        if let Some(pw) = password.filter(|p| !p.is_empty()) {
                            o = o.with_aes_encryption(zip::AesMode::Aes256, pw);
                        }
                        z.start_file(rel, o).map_err(|e| e.to_string())?;
                        let mut f = std::fs::File::open(e.path()).map_err(|err| io(e.path(), err))?;
                        std::io::copy(&mut f, &mut z).map_err(|err| io(e.path(), err))?;
                    }
                }
                z.finish().map_err(|e| e.to_string())?;
            }
            f @ (Fmt::Tar | Fmt::TarGz) => {
                let file = std::fs::File::create(&target).map_err(|e| io(&target, e))?;
                let w: Box<dyn std::io::Write> = if f == Fmt::TarGz { Box::new(flate2::write::GzEncoder::new(file, flate2::Compression::new(level(lvl)))) } else { Box::new(file) };
                let mut t = tar::Builder::new(w);
                t.follow_symlinks(false);
                for n in names {
                    let p = base.join(n);
                    if p.is_dir() { t.append_dir_all(n, &p) } else { t.append_path_with_name(&p, n) }.map_err(|e| io(&p, e))?;
                }
                t.into_inner().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())?;
            }
            _ => system_tar(&["-a", "-cf", out, "--"], names, base)?,
        }
        Ok(())
    })();
    if let Err(e) = r {
        let _ = std::fs::remove_file(&target);
        return Err(e);
    }
    Ok(target.to_string_lossy().into_owned())
}

use std::io::Write as _;

/// `tar` des Systems (Desktop): macOS und Windows 10+ haben bsdtar, Linux GNU tar.
fn system_tar(args: &[&str], names: &[String], cwd: &Path) -> Result<(), String> {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    {
        let _ = (args, names, cwd);
        Err("Dieses Format geht auf diesem Gerät nicht; bitte ZIP oder TAR.GZ nehmen.".into())
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        let mut c = std::process::Command::new("tar");
        c.args(args).args(names).current_dir(cwd);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let o = c.output().map_err(|e| format!("tar nicht gefunden: {e}"))?;
        if o.status.success() {
            return Ok(());
        }
        let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
        Err(if e.is_empty() { format!("tar meldet Code {}", o.status.code().unwrap_or(-1)) } else { e })
    }
}

/// Lokal entpacken, Modi wie `extract_script`. `password`: für verschlüsselte ZIP-Dateien.
pub fn local_extract(archive: &str, dest_dir: &str, mode: &str, password: Option<&str>) -> Result<String, String> {
    let a = Path::new(archive);
    let name = a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let fmt = fmt_of(&name).ok_or_else(|| format!("«{name}» ist kein bekanntes Archiv"))?;
    let dest = Path::new(dest_dir);
    let base = stem(&name);
    if mode == "here" {
        unpack_local(a, fmt, dest, &base, password)?;
        return Ok(base);
    }
    let tmp = (2..).map(|i| dest.join(format!(".sesam-entpacken-{}-{i}", std::process::id()))).find(|p| !exists(p)).expect("frei");
    std::fs::create_dir(&tmp).map_err(|e| io(&tmp, e))?;
    if let Err(e) = unpack_local(a, fmt, &tmp, &base, password) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let items: Vec<_> = std::fs::read_dir(&tmp).map_err(|e| io(&tmp, e))?.filter_map(Result::ok).collect();
    if mode == "auto" && items.len() == 1 {
        let one = items[0].file_name();
        if !exists(&dest.join(&one)) {
            std::fs::rename(items[0].path(), dest.join(&one)).map_err(|e| io(&tmp, e))?;
            let _ = std::fs::remove_dir(&tmp);
            return Ok(one.to_string_lossy().into_owned());
        }
    }
    let target = crate::sftp::local_unique(dest, &base, true);
    std::fs::rename(&tmp, &target).map_err(|e| io(&target, e))?;
    Ok(target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(base))
}

fn unpack_local(a: &Path, fmt: Fmt, dest: &Path, base: &str, password: Option<&str>) -> Result<(), String> {
    let open = || std::fs::File::open(a).map_err(|e| io(a, e));
    match fmt {
        Fmt::Zip => {
            let mut z = zip::ZipArchive::new(std::io::BufReader::new(open()?)).map_err(|e| format!("{}: {e}", a.display()))?;
            for i in 0..z.len() {
                let mut f = match password.filter(|p| !p.is_empty()) {
                    Some(pw) => z.by_index_decrypt(i, pw.as_bytes()),
                    None => z.by_index(i),
                }
                .map_err(|e| {
                    let t = e.to_string();
                    if t.to_lowercase().contains("password") { format!("{PASSWORD}{t}") } else { t }
                })?;
                // Nur Pfade innerhalb des Ziels (kein «../», keine absoluten Pfade).
                let Some(rel) = f.enclosed_name() else { continue };
                let out = dest.join(rel);
                if f.is_dir() {
                    std::fs::create_dir_all(&out).map_err(|e| io(&out, e))?;
                    continue;
                }
                if exists(&out) {
                    continue;
                }
                if let Some(p) = out.parent() {
                    std::fs::create_dir_all(p).map_err(|e| io(p, e))?;
                }
                let mut w = std::fs::File::create(&out).map_err(|e| io(&out, e))?;
                if let Err(e) = std::io::copy(&mut f, &mut w) {
                    drop(w);
                    let _ = std::fs::remove_file(&out);
                    let t = e.to_string();
                    return Err(if t.to_lowercase().contains("password") { format!("{PASSWORD}{t}") } else { io(&out, t) });
                }
                #[cfg(unix)]
                if let Some(m) = f.unix_mode() {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(m & 0o777));
                }
            }
            Ok(())
        }
        Fmt::Tar | Fmt::TarGz => {
            let r: Box<dyn std::io::Read> = if fmt == Fmt::TarGz { Box::new(flate2::read::MultiGzDecoder::new(open()?)) } else { Box::new(open()?) };
            let mut t = tar::Archive::new(r);
            t.set_overwrite(false);
            for e in t.entries().map_err(|e| io(a, e))? {
                let mut e = e.map_err(|e| io(a, e))?;
                // unpack_in verweigert Pfade ausserhalb des Ziels; Vorhandenes bleibt (Fehler «exists» überspringen).
                match e.unpack_in(dest) {
                    Ok(_) => {}
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(err) => return Err(io(a, err)),
                }
            }
            Ok(())
        }
        Fmt::Single(".gz", _) => {
            let out = dest.join(base);
            if exists(&out) {
                return Err(format!("{EXISTS}«{base}» gibt es dort schon"));
            }
            let mut w = std::fs::File::create(&out).map_err(|e| io(&out, e))?;
            std::io::copy(&mut flate2::read::MultiGzDecoder::new(open()?), &mut w).map_err(|e| io(a, e))?;
            Ok(())
        }
        _ => {
            let abs = std::path::absolute(a).map_err(|e| io(a, e))?;
            system_tar(&["-xkf"], &[abs.to_string_lossy().into_owned()], dest)
        }
    }
}

#[derive(Serialize)]
pub struct ArchiveItem {
    pub name: String,
    pub size: Option<u64>,
}

/// Inhalt eines lokalen Archivs (höchstens 20 000 Einträge).
pub fn local_list_archive(archive: &str) -> Result<Vec<ArchiveItem>, String> {
    let a = Path::new(archive);
    let name = a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let open = || std::fs::File::open(a).map_err(|e| io(a, e));
    let mut out = Vec::new();
    match fmt_of(&name).ok_or_else(|| format!("«{name}» ist kein bekanntes Archiv"))? {
        Fmt::Zip => {
            let mut z = zip::ZipArchive::new(std::io::BufReader::new(open()?)).map_err(|e| format!("{}: {e}", a.display()))?;
            for i in 0..z.len().min(20_000) {
                let f = z.by_index_raw(i).map_err(|e| e.to_string())?;
                out.push(ArchiveItem { name: f.name().map(|n| n.into_owned()).unwrap_or_default(), size: Some(f.size()) });
            }
        }
        f @ (Fmt::Tar | Fmt::TarGz) => {
            let r: Box<dyn std::io::Read> = if f == Fmt::TarGz { Box::new(flate2::read::MultiGzDecoder::new(open()?)) } else { Box::new(open()?) };
            let mut t = tar::Archive::new(r);
            for e in t.entries().map_err(|e| io(a, e))?.take(20_000) {
                let e = e.map_err(|e| io(a, e))?;
                let n = e.path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let dir = e.header().entry_type().is_dir();
                out.push(ArchiveItem { name: if dir && !n.ends_with('/') { format!("{n}/") } else { n }, size: (!dir).then(|| e.size()) });
            }
        }
        Fmt::Single(ext, _) => out.push(ArchiveItem { name: name.strip_suffix(ext).unwrap_or(&name).to_string(), size: None }),
        _ => {
            #[cfg(any(target_os = "ios", target_os = "android"))]
            return Err("Dieses Format kann Sesam auf diesem Gerät nicht lesen.".into());
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            {
                let o = std::process::Command::new("tar").arg("-tf").arg(a).output().map_err(|e| format!("tar nicht gefunden: {e}"))?;
                if !o.status.success() {
                    return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
                }
                out.extend(String::from_utf8_lossy(&o.stdout).lines().take(20_000).map(|l| ArchiveItem { name: l.to_string(), size: None }));
            }
        }
    }
    Ok(out)
}

/// Ausgabe von `list_script` lesen.
pub fn parse_list(s: &str) -> Vec<ArchiveItem> {
    s.lines()
        .filter_map(|l| {
            let (sz, n) = l.split_once('\t')?;
            let n = n.trim_start_matches("./");
            (!n.is_empty()).then(|| ArchiveItem { name: n.to_string(), size: sz.trim().parse().ok() })
        })
        .take(20_000)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_stems() {
        assert_eq!(fmt_of("A.TAR.GZ"), Some(Fmt::TarGz));
        assert_eq!(fmt_of("x.tgz"), Some(Fmt::TarGz));
        assert_eq!(fmt_of("x.zip"), Some(Fmt::Zip));
        assert_eq!(fmt_of("log.gz"), Some(Fmt::Single(".gz", "gzip")));
        assert_eq!(fmt_of("x.txt"), None);
        assert_eq!(stem("site.tar.gz"), "site");
        assert_eq!(stem("a.b.zip"), "a.b");
        assert_eq!(stem("app.log.gz"), "app.log");
    }

    #[test]
    fn scripts_quote_everything() {
        let s = create_script("/srv/a b", &["x'y".into(), "-r".into()], "out.zip", Fmt::Zip, "best").unwrap();
        assert!(s.contains("'./x'\\''y'") && s.contains("'./-r'") && s.contains("-9 'out.zip'"));
        assert!(create_script("/x", &["../etc".into()], "o.zip", Fmt::Zip, "").is_err() || create_script("/x", &["a/b".into()], "o.zip", Fmt::Zip, "").is_err());
        assert!(create_script("/x", &["a".into()], "../o.zip", Fmt::Zip, "").is_err());
        let e = extract_script("/srv/site.tar.gz", "/srv", "auto").unwrap();
        assert!(e.contains("A='/srv/site.tar.gz'") && e.contains("B='site'") && e.contains("tar -xkf"));
        assert!(copy_script("move", "/a/b", "/a/b/c", "b").is_err(), "nicht in sich selbst");
        assert!(copy_script("copy", "/", "/x", "y").is_err());
        assert!(copy_script("copy", "/a", "/x", "a/b").is_err());
        assert!(split_perms_script("/x", 0o755, 0o644).unwrap().contains("chmod 644"));
    }

    #[test]
    fn parse_listing() {
        let l = parse_list("12\t./a.txt\n\tdir/\n\n");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].size, Some(12));
        assert_eq!(l[1].name, "dir/");
    }

    #[test]
    fn local_roundtrip() {
        let root = std::env::temp_dir().join(format!("sesam-fileops-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("site/img")).unwrap();
        std::fs::write(root.join("site/index.html"), "hallo welt").unwrap();
        std::fs::write(root.join("site/img/a.bin"), [0u8, 1, 2]).unwrap();
        let r = root.to_str().unwrap();
        for (fmt, out) in [("zip", "s.zip"), ("tar.gz", "s.tar.gz"), ("tar", "s.tar")] {
            local_create(r, &["site".into()], out, fmt, "normal", None).unwrap();
            assert!(local_create(r, &["site".into()], out, fmt, "normal", None).unwrap_err().starts_with(EXISTS));
            let names: Vec<_> = local_list_archive(&format!("{r}/{out}")).unwrap().into_iter().map(|i| i.name).collect();
            assert!(names.iter().any(|n| n.ends_with("index.html")), "{fmt}: {names:?}");
            // auto: ein Ordner oben, Name belegt → «s» bzw. «s (2)»
            let got = local_extract(&format!("{r}/{out}"), r, "auto", None).unwrap();
            assert!(got.starts_with('s'), "{fmt}: {got}");
            assert_eq!(std::fs::read_to_string(root.join(&got).join("site/index.html")).unwrap(), "hallo welt");
        }
        // Passwort-ZIP
        local_create(r, &["site".into()], "p.zip", "zip", "fast", Some("geheim")).unwrap();
        assert!(local_extract(&format!("{r}/p.zip"), r, "folder", None).unwrap_err().starts_with(PASSWORD));
        let got = local_extract(&format!("{r}/p.zip"), r, "folder", Some("geheim")).unwrap();
        assert_eq!(std::fs::read(root.join(got).join("site/img/a.bin")).unwrap(), [0, 1, 2]);
        // Kopieren, Verschieben, Suche, Prüfsumme
        local_copy("copy", &format!("{r}/site"), r, "copy").unwrap();
        assert!(local_copy("copy", &format!("{r}/site"), r, "copy").unwrap_err().starts_with(EXISTS));
        local_copy("move", &format!("{r}/copy"), &format!("{r}/site/img"), "moved").unwrap();
        assert!(root.join("site/img/moved/index.html").exists() && !root.join("copy").exists());
        assert!(local_copy("move", &format!("{r}/site"), &format!("{r}/site/img"), "x").is_err());
        let hits = local_grep(&format!("{r}/site"), "WELT", false, false).unwrap();
        assert_eq!(hits.len(), 2, "{:?}", hits.iter().map(|h| &h.name).collect::<Vec<_>>());
        assert_eq!(local_hash(&format!("{r}/site/index.html"), "md5").unwrap().len(), 32);
        assert!(local_free(r).unwrap().0 > 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Die Server-Skripte in einer echten Shell (sh) ausführen, mit den Werkzeugen dieses Rechners.
    #[cfg(unix)]
    #[test]
    fn remote_scripts_in_sh() {
        let sh = |script: &str| {
            let o = std::process::Command::new("sh").arg("-c").arg(script).output().unwrap();
            (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).trim().to_string(), String::from_utf8_lossy(&o.stderr).trim().to_string())
        };
        let root = std::env::temp_dir().join(format!("sesam-remote-sh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("web site/img")).unwrap();
        std::fs::write(root.join("web site/index.html"), "hallo welt").unwrap();
        std::fs::write(root.join("-dash.txt"), "x").unwrap();
        let r = root.to_str().unwrap();
        let has = |t: &str| sh(&format!("command -v {t}")).0 == 0;
        for (fmt, out, tool) in [(Fmt::TarGz, "a.tar.gz", "tar"), (Fmt::Tar, "a.tar", "tar"), (Fmt::TarXz, "a.tar.xz", "xz"), (Fmt::Zip, "a.zip", "zip"), (Fmt::TarBz2, "a.tar.bz2", "bzip2"), (Fmt::TarZst, "a.tar.zst", "zstd"), (Fmt::SevenZ, "a.7z", "7z")] {
            if !has(tool) {
                continue;
            }
            let (c, _, e) = sh(&create_script(r, &["web site".into(), "-dash.txt".into()], out, fmt, "fast").unwrap());
            assert_eq!(c, 0, "{out}: {e}");
            let (c, _, e) = sh(&create_script(r, &["web site".into()], out, fmt, "fast").unwrap());
            assert!(c == 3 && e.starts_with(EXISTS), "{out}: {c} {e}");
            let (c, list, e) = sh(&list_script(&format!("{r}/{out}")).unwrap());
            assert_eq!(c, 0, "{out}: {e}");
            let items = parse_list(&list);
            assert!(items.iter().any(|i| i.name == "web site/index.html" && i.size == Some(10)), "{out}: {list}");
            // zwei Einträge oben → neuer Ordner «a», danach «a (2)»
            let (c, name, e) = sh(&extract_script(&format!("{r}/{out}"), r, "auto").unwrap());
            assert_eq!(c, 0, "{out}: {e}");
            assert_eq!(std::fs::read_to_string(root.join(&name).join("web site/index.html")).unwrap(), "hallo welt", "{out}: {name}");
            std::fs::remove_dir_all(root.join(&name)).unwrap();
        }
        // Ein Ordner oben, Name frei → kommt direkt; belegt → Ordner «b»
        let (c, _, e) = sh(&create_script(r, &["web site".into()], "b.tar.gz", Fmt::TarGz, "normal").unwrap());
        assert_eq!(c, 0, "{e}");
        std::fs::create_dir(root.join("x")).unwrap();
        let (c, name, e) = sh(&extract_script(&format!("{r}/b.tar.gz"), &format!("{r}/x"), "auto").unwrap());
        assert_eq!((c, name.as_str()), (0, "web site"), "{e}");
        let (_, name, _) = sh(&extract_script(&format!("{r}/b.tar.gz"), &format!("{r}/x"), "auto").unwrap());
        assert_eq!(name, "b");
        let (_, name, _) = sh(&extract_script(&format!("{r}/b.tar.gz"), &format!("{r}/x"), "folder").unwrap());
        assert_eq!(name, "b (2)");
        assert!(!std::fs::read_dir(root.join("x")).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".sesam")));
        // Kopieren, Verschieben, Verknüpfen, Eigenschaften, Suche, Prüfsumme, freier Platz
        assert_eq!(sh(&copy_script("copy", &format!("{r}/web site"), r, "kopie").unwrap()).0, 0);
        assert_eq!(sh(&copy_script("copy", &format!("{r}/web site"), r, "kopie").unwrap()).0, 3);
        assert_eq!(sh(&copy_script("move", &format!("{r}/kopie"), &format!("{r}/x"), "kopie").unwrap()).0, 0);
        assert_eq!(sh(&copy_script("link", &format!("{r}/x/kopie"), r, "verknuepft").unwrap()).0, 0);
        assert!(root.join("verknuepft/index.html").exists());
        let (c, grep, e) = sh(&grep_script(r, "WELT", false, false).unwrap());
        assert_eq!(c, 0, "{e}");
        assert!(grep.lines().any(|l| l == "web site/index.html"), "{grep}");
        std::fs::create_dir(root.join(".versteckt")).unwrap();
        std::fs::write(root.join(".versteckt/w.txt"), "welt").unwrap();
        assert!(!sh(&grep_script(r, "welt", true, false).unwrap()).1.contains("versteckt"));
        assert!(sh(&grep_script(r, "welt", true, true).unwrap()).1.contains(".versteckt/w.txt"));
        for algo in ["md5", "sha1", "sha256", "sha512"] {
            let (_, h, _) = sh(&hash_script(&format!("{r}/web site/index.html"), algo).unwrap());
            assert_eq!(h, local_hash(&format!("{r}/web site/index.html"), algo).unwrap(), "{algo}");
        }
        let (c, free, _) = sh(&free_script(r).unwrap());
        assert!(c == 0 && free.split_whitespace().count() == 2, "{free}");
        let (c, props, _) = sh(&props_script(&format!("{r}/web site/index.html")).unwrap());
        assert!(c == 0 && props.to_lowercase().starts_with("regular file|10|"), "{props}");
        let (c, cnt, _) = sh(&count_script(&format!("{r}/web site")).unwrap());
        assert!(c == 0 && cnt.split_whitespace().take(2).eq(["1", "1"]), "{cnt}");
        let (c, o, _) = sh(OWNERS_SCRIPT);
        assert!(c == 0 && o.contains("root") && o.contains("\n--\n"), "{o}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
