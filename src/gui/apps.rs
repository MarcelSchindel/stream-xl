//! Installierte Programme aus den Startmenue-Eintraegen
use crate::config::home;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub name: String,
    pub exec: String,
    pub icon: String,
    /// Weitere Namen, unter denen es sich melden kann, klein geschrieben
    alias: Vec<String>,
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
    let binary = exec.iter().map(|w| w.trim_matches('"')).find(|w| *w != "env" && !w.contains('=')).and_then(|w| w.rsplit('/').next()).unwrap_or("").to_string();
    let exec = exec.join(" ");
    let exec = if is("Terminal") { format!("xdg-terminal-exec {exec}") } else { exec };
    Some(Program {
        name: map.get("Name[de]").or(map.get("Name"))?.to_string(),
        exec,
        icon: map.get("Icon").unwrap_or(&"").to_string(),
        alias: [map.get("Name").copied(), map.get("StartupWMClass").copied(), map.get("Icon").copied(), Some(binary.as_str()), binary.strip_suffix("-stable")]
            .into_iter().flatten().filter(|a| !a.is_empty() && !["flatpak", "sh", "bash"].contains(a)).map(str::to_lowercase).collect(),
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
                let mut p = p;
                if let Some(id) = file.path().file_stem().and_then(|s| s.to_str()).map(str::to_lowercase) {
                    p.alias.push(id.rsplit('.').next().unwrap_or("").to_string());
                    p.alias.push(id);
                }
                out.insert(file.file_name(), p);
            }
        }
    }
    let mut list: Vec<Program> = out.into_values().collect();
    list.sort_by_key(|p| p.name.to_lowercase());
    list
}

impl Program {
    /// So steht das Symbol in der Konfiguration
    pub fn icon_text(&self) -> String {
        if self.icon.is_empty() || self.icon.starts_with('/') { self.icon.clone() } else { format!("app:{}", self.icon) }
    }

    fn is(&self, name: &str) -> bool {
        self.name.to_lowercase() == name || self.alias.iter().any(|a| a == name)
    }
}

/// Installiertes Programm zu den Namen, mit denen sich ein Tonstrom meldet
pub fn find<'a>(list: &'a [Program], names: &[String]) -> Option<&'a Program> {
    names.iter().map(|n| n.to_lowercase()).find_map(|n| list.iter().find(|p| !p.icon.is_empty() && p.is(&n)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn desktop_entry() {
        let p = super::parse("[Desktop Entry]\nType=Application\nName=Files\nName[de]=Dateien\nExec=dolphin %u\nIcon=dolphin\n[Desktop Action x]\nExec=nein\n").unwrap();
        assert_eq!((p.name.as_str(), p.exec.as_str(), p.icon.as_str()), ("Dateien", "dolphin", "dolphin"));
        assert!(super::parse("[Desktop Entry]\nType=Application\nName=x\nExec=x\nNoDisplay=true\n").is_none());
    }

    #[test]
    fn finds_programs() {
        let entry = |t: &str| super::parse(&format!("[Desktop Entry]\nType=Application\n{t}")).unwrap();
        let list = [
            entry("Name=Google Chrome\nExec=/usr/bin/google-chrome-stable %U\nIcon=google-chrome\n"),
            entry("Name=Discord\nExec=/usr/bin/discord\nIcon=discord\nStartupWMClass=discord\n"),
            entry("Name=Spotify\nExec=env X=1 spotify-launcher %U\nIcon=spotify-launcher\n"),
        ];
        let icon = |names: &[&str]| super::find(&list, &names.iter().map(|n| n.to_string()).collect::<Vec<_>>()).map(|p| p.icon_text());
        assert_eq!(icon(&["Google Chrome", "chrome"]).unwrap(), "app:google-chrome");
        assert_eq!(icon(&["WEBRTC VoiceEngine", "Discord"]).unwrap(), "app:discord");
        assert_eq!(icon(&["spotify"]).unwrap(), "app:spotify-launcher");
        assert_eq!(icon(&["paplay"]), None);
    }
}
