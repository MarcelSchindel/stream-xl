//! Zugriff auf das Geraet. Benutzt wird nur Schnittstelle 3, die Firmware-Schnittstelle bleibt unberuehrt.
use crate::proto::{self, Status};
use nusb::MaybeFuture;
use nusb::transfer::{Bulk, In, Out};
use std::io;
use crate::debug::Trace;
use std::time::{Duration, Instant};

const VID: u16 = 0x06F8;
const PID: u16 = 0xE054;
const IFACE: u8 = 3;
const ALT: u8 = 1;

pub trait Link: Send {
    fn send(&mut self, data: Vec<u8>) -> io::Result<()>;
    fn receive(&mut self, timeout: Duration) -> io::Result<Vec<u8>>;
}

struct Usb {
    out: nusb::Endpoint<Bulk, Out>,
    inp: nusb::Endpoint<Bulk, In>,
    _iface: nusb::Interface,
}

impl Link for Usb {
    fn send(&mut self, data: Vec<u8>) -> io::Result<()> {
        self.out.transfer_blocking(data.into(), Duration::from_secs(1)).status.map_err(io::Error::other)
    }

    fn receive(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        let buf = self.inp.allocate(2048);
        let done = self.inp.transfer_blocking(buf, timeout);
        done.status.map_err(io::Error::other)?;
        Ok(done.buffer[..done.actual_len].to_vec())
    }
}

pub struct Device {
    link: Box<dyn Link>,
    seq: u8,
    /// Nur im Entwicklermodus: Mitschrift und Startzeit des Dienstes
    pub trace: Option<(Trace, Instant)>,
    /// Letzte Statusantwort
    pub raw: Vec<u8>,
}

impl Device {
    pub fn with(link: Box<dyn Link>) -> Self {
        Self { link, seq: 0, trace: None, raw: vec![] }
    }

    /// None, wenn nichts angesteckt ist
    pub fn open() -> io::Result<Option<Self>> {
        if std::env::var_os("STREAM_XL_SIM").is_some() {
            return Ok(Some(Self::with(Box::new(crate::sim::Sim::from_env()))));
        }
        let Some(info) = nusb::list_devices().wait()?.find(|d| d.vendor_id() == VID && d.product_id() == PID) else {
            return Ok(None);
        };
        let iface = info.open().wait()?.claim_interface(IFACE).wait()?;
        iface.set_alt_setting(ALT).wait()?;
        let mut link = Usb { out: iface.endpoint(0x01)?, inp: iface.endpoint(0x81)?, _iface: iface };
        // Alte Antworten eines frueheren Programms verwerfen
        for _ in 0..8 {
            if link.receive(Duration::from_millis(30)).is_err() {
                break;
            }
        }
        Ok(Some(Self::with(Box::new(link))))
    }

    pub fn request(&mut self, cmd: u8, body: &[u8]) -> io::Result<Vec<u8>> {
        let begin = Instant::now();
        self.seq = self.seq.wrapping_add(1);
        self.link.send(proto::message(cmd, self.seq, body))?;
        for _ in 0..4 {
            let data = self.link.receive(Duration::from_secs(1))?;
            if data.len() >= 8 && data[5] == cmd | 0x80 && data[6] == self.seq {
                if let Some((t, start)) = &mut self.trace {
                    t.note(cmd, body, begin.elapsed(), begin.duration_since(*start));
                }
                return Ok(data);
            }
        }
        Err(io::Error::other(format!("keine passende Antwort auf Befehl {cmd:#04x}")))
    }

    pub fn status(&mut self) -> io::Result<Status> {
        let raw = self.request(proto::STATUS, &[0; 4])?;
        let status = Status::parse(&raw).ok_or_else(|| io::Error::other("Statusantwort zu kurz"));
        self.raw = raw;
        status
    }

    pub fn screen(&mut self, data: &[u8]) -> io::Result<()> {
        proto::screen_chunks(data).try_for_each(|part| self.request(proto::SCREEN, &part).map(drop))
    }

    pub fn icon(&mut self, kind: u32, slot: usize, data: &[u8]) -> io::Result<()> {
        proto::icon_chunks(kind, slot, data).try_for_each(|part| self.request(proto::ICON, &part).map(drop))
    }
}
