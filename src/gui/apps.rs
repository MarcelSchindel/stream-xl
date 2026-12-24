//! Installierte Programme aus den Startmenue-Eintraegen
use crate::config::home;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub name: String,
    pub exec: String,
    pub icon: String,
}

pub fn parse(text: &str) -> Option<Program> {
    let mut map: BTreeMap<&str, &str> = BTreeMap::new();
    let body = text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
    for (k, v) in body.filter_map(|l| l.split_once('=')) {
        map.insert(k.trim(), v.trim());
    }
    let is = |k: &str| map.get(k) == Some(&"true");
    if map.get("Type") != Some(&"Application") || is("NoDisplay") || is("Hidden") {
        return None;
    }
    // Platzhalter wie %U entfernen
    let exec: Vec<&str> = map.get("Exec")?.split_whitespace().filter(|w| !(w.len() == 2 && w.starts_with('%'))).collect();
    let exec = exec.join(" ");
    let exec = if is("Terminal") { format!("xdg-terminal-exec {exec}") } else { exec };
    Some(Program {
        name: map.get("Name[de]").or(map.get("Name"))?.to_string(),
        exec,
        icon: map.get("Icon").unwrap_or(&"").to_string(),
    })
}

pub fn installed() -> Vec<Program> {
    let dirs = [
        home().join(".local/share/applications"),
        home().join(".local/share/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        PathBuf::from("/usr/share/applications"),
    ];
    let mut out: BTreeMap<std::ffi::OsString, Program> = BTreeMap::new();
    for file in dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten() {
        if file.path().extension().is_some_and(|e| e == "desktop") && !out.contains_key(&file.file_name()) {
            if let Some(p) = std::fs::read_to_string(file.path()).ok().and_then(|t| parse(&t)) {
                out.insert(file.file_name(), p);
            }
        }
    }
    let mut list: Vec<Program> = out.into_values().collect();
    list.sort_by_key(|p| p.name.to_lowercase());
    list
}

#[cfg(test)]
mod tests {
    #[test]
    fn desktop_entry() {
        let p = super::parse("[Desktop Entry]\nType=Application\nName=Files\nName[de]=Dateien\nExec=dolphin %u\nIcon=dolphin\n[Desktop Action x]\nExec=nein\n").unwrap();
        assert_eq!((p.name.as_str(), p.exec.as_str(), p.icon.as_str()), ("Dateien", "dolphin", "dolphin"));
        assert!(super::parse("[Desktop Entry]\nType=Application\nName=x\nExec=x\nNoDisplay=true\n").is_none());
    }
}
