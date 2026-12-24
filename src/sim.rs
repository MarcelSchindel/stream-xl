//! Nachgebildetes Geraet zum Entwickeln und Testen, ohne Hardware.
//! STREAM_XL_SIM=ORDNER: liest Eingaben aus ORDNER/ein, schreibt alle Nachrichten nach ORDNER/log
//! und auf "bild" das Display nach ORDNER/display.png
use crate::proto::{self, FULL, HARDWARE, HEIGHT, KEY_BITS, KNOB_BITS, WIDTH};
use image::{Rgb, RgbImage};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::Duration;

pub struct Sim {
    dir: PathBuf,
    log: File,
    input: BufReader<File>,
    answers: Vec<Vec<u8>>,
    buttons: u32,
    knobs: [i16; 4],
    mixer: [f32; 16],
    muted: u16,
    targets: [u8; 4],
    parts: HashMap<(u32, u32), Vec<u8>>,
    screen: Vec<u8>,
    levels: [[u32; 2]; 4],
    colors: [[u8; 3]; 4],
    markers: [u32; 4],
    mix: usize,
    linked: bool,
}

impl Sim {
    pub fn from_env() -> Self {
        let dir = PathBuf::from(std::env::var_os("STREAM_XL_SIM").unwrap());
        std::fs::create_dir_all(&dir).expect("Ordner");
        let input = File::options().create(true).append(true).read(true).open(dir.join("ein")).expect("ein");
        let log = File::options().create(true).append(true).open(dir.join("log")).expect("log");
        Self {
            dir, log, input: BufReader::new(input), answers: vec![], buttons: 0, knobs: [0; 4], mixer: [7000.0; 16], muted: 0, targets: [9; 4],
            parts: HashMap::new(), screen: vec![], levels: [[0; 2]; 4], colors: [[0; 3]; 4], markers: [0; 4], mix: 0, linked: false,
        }
    }

    fn inputs(&mut self) {
        let mut line = String::new();
        while self.input.read_line(&mut line).is_ok_and(|n| n > 0) {
            let w: Vec<&str> = line.split_whitespace().collect();
            let nr = |i: usize| w.get(i).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
            let bit = match (w.get(1).copied(), nr(2)) {
                (Some("taste"), n @ 1..=4) => KEY_BITS[n as usize - 1],
                (Some("regler"), n @ 1..=4) => KNOB_BITS[n as usize - 1],
                (Some(name), _) => proto::EXTRA_BITS.iter().find(|b| b.0 == name).map_or(0, |b| b.1),
                _ => 0,
            };
            match w.first().copied() {
                Some("runter") => {
                    self.buttons |= bit;
                    match w.get(1).copied() {
                        Some("mix") => self.mix = 1 - self.mix,
                        Some("link") => self.linked = !self.linked,
                        _ => {}
                    }
                }
                Some("hoch") => self.buttons &= !bit,
                Some("dreh") if (1..=4).contains(&nr(1)) => {
                    let i = nr(1) as usize - 1;
                    self.knobs[i] = self.knobs[i].wrapping_add(nr(2) as i16);
                    if self.targets[i] < 8 {
                        for mix in (0..2).filter(|m| self.linked || *m == self.mix) {
                            let v = &mut self.mixer[self.targets[i] as usize + 8 * mix];
                            *v = (*v + nr(2) as f32 * 25.0).clamp(0.0, FULL as f32);
                        }
                    }
                }
                Some("bild") => self.picture(),
                _ => {}
            }
            let one = matches!(w.first().copied(), Some("runter" | "hoch"));
            line.clear();
            if one {
                break; // Druecken und Loslassen in getrennten Abfragen melden
            }
        }
    }

    fn picture(&self) {
        let mut img = RgbImage::new(WIDTH as u32, HEIGHT as u32);
        if self.screen.len() == 1024 + WIDTH * HEIGHT {
            for (i, p) in img.pixels_mut().enumerate() {
                let c = self.screen[1024 + i] as usize * 4;
                *p = Rgb([self.screen[c + 2], self.screen[c + 1], self.screen[c]]);
            }
        }
        let mut dot = |x: u32, y: u32, c: [u8; 3], a: u8| {
            if x < WIDTH as u32 && y < HEIGHT as u32 {
                let p = img.get_pixel_mut(x, y);
                *p = Rgb(std::array::from_fn(|i| ((p.0[i] as u32 * (255 - a as u32) + c[i] as u32 * a as u32) / 255) as u8));
            }
        };
        for ((kind, slot), data) in &self.parts {
            let (x0, y0) = (slot * 120, if matches!(kind, 10 | 6) { 8 } else { 214 });
            if matches!(kind, 9 | 10) && data.len() == 2048 {
                for i in 0..1024u32 {
                    let c = data[1024 + i as usize] as usize * 4;
                    dot(x0 + 44 + i % 32, y0 + i / 32, [data[c + 2], data[c + 1], data[c]], data[c + 3]);
                }
            } else if data.len() == 64 + 880 {
                for i in 0..1760u32 {
                    let v = data[64 + i as usize / 2];
                    let c = (if i % 2 == 0 { v >> 4 } else { v & 15 }) as usize * 4;
                    dot(x0 + 5 + i % 110, y0 + 35 + i / 110, [data[c + 2], data[c + 1], data[c]], data[c + 3]);
                }
            }
        }
        for i in 0..4usize {
            for (side, x) in [(0, 44), (1, 66)] {
                for y in 0..128u32 {
                    let on = y * 255 < self.levels[i][side] * 128;
                    for dx in 0..9 {
                        dot(i as u32 * 120 + x + dx, 200 - y, if on { self.colors[i] } else { [40; 3] }, 255);
                    }
                }
            }
            let value = if self.targets[i] < 8 { self.mixer[self.targets[i] as usize + 8 * self.mix] as u32 } else { self.markers[i] };
            for dx in 0..40 {
                dot(i as u32 * 120 + 40 + dx, 200 - value * 128 / 10000, [255; 3], 255);
            }
        }
        let _ = img.save(self.dir.join("display.png"));
    }
}

impl crate::device::Link for Sim {
    fn send(&mut self, data: Vec<u8>) -> io::Result<()> {
        let (cmd, body) = (data[5], &data[8..]);
        let w = |i: usize| body.get(i * 4..i * 4 + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
        let mut reply = vec![0; if cmd == proto::STATUS { 104 } else { 12 }];
        let size = reply.len() as u32;
        reply[..4].copy_from_slice(&size.to_le_bytes());
        reply[4..8].copy_from_slice(&[1, cmd | 0x80, data[6], 0]);
        if cmd != proto::STATUS {
            let _ = writeln!(self.log, "{cmd:02x} {} {}", body.len(), body[..body.len().min(64)].iter().map(|b| format!("{b:02x}")).collect::<String>());
        }
        match (cmd, w(1)) {
            (proto::STATUS, _) => {
                self.inputs();
                reply[12..16].copy_from_slice(&self.buttons.to_le_bytes());
                for (i, v) in self.mixer.iter().enumerate() {
                    reply[16 + i * 4..20 + i * 4].copy_from_slice(&v.to_le_bytes());
                }
                reply[80..84].copy_from_slice(&5000f32.to_le_bytes());
                for (i, v) in self.knobs.iter().enumerate() {
                    reply[84 + i * 2..86 + i * 2].copy_from_slice(&v.to_le_bytes());
                }
                reply[97] = 3 - self.mix as u8;
                reply[100..102].copy_from_slice(&self.muted.to_le_bytes());
            }
            (proto::MIXER, 1) => self.mix = (body[9] == 2) as usize,
            (proto::MIXER, 4) => self.muted = self.muted & !(w(6) as u16) | (w(7) & w(6)) as u16,
            (proto::MIXER, 6) => {
                let value = 10f32.powf(f32::from_bits(w(5)) / 40.0) * FULL as f32;
                (0..HARDWARE.len() * 2).filter(|i| w(4) >> i & 1 == 1).for_each(|i| self.mixer[i] = value);
            }
            (proto::SLOT, 2) => self.targets.copy_from_slice(&body[12..16]),
            (proto::SLOT, 0x20) => self.levels[w(2) as usize & 3] = [w(13), w(14)],
            (proto::SLOT, 0x40) => self.markers[w(2) as usize & 3] = w(15),
            (proto::SLOT, 0x0C) => self.colors[w(2) as usize & 3] = [body[42], body[41], body[40]],
            (proto::ICON, kind) => {
                let part = self.parts.entry((kind, w(2))).or_default();
                part.truncate(w(3) as usize);
                part.extend_from_slice(&body[24..]);
            }
            (proto::SCREEN, 9) => {
                self.screen.truncate(w(3) as usize);
                self.screen.extend_from_slice(&body[32..]);
            }
            _ => {}
        }
        self.answers.push(reply);
        Ok(())
    }

    fn receive(&mut self, _: Duration) -> io::Result<Vec<u8>> {
        if self.answers.is_empty() { Err(io::ErrorKind::TimedOut.into()) } else { Ok(self.answers.remove(0)) }
    }
}
