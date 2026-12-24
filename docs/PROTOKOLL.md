# Steuerprotokoll

Aus dem USB-Verkehr des eigenen Geräts abgeleitet, um es unter Linux nutzen zu können. Was hier fehlt, ist nicht bekannt.

## USB

Gerät `06f8:e054`, High Speed.

| Schnittstelle | Zweck |
| --- | --- |
| 0 bis 2 | USB Audio Class 2, je 10 Kanäle Aus- und Eingang, 48 kHz |
| 3 | Steuerung, Alternate Setting 1, Bulk `0x01` OUT und `0x81` IN |
| 4 | Firmware-Update. **Wird hier nie angesprochen.** |

Ausgangspaare: System, Game, Music, Chat, Aux. Eingangspaare: Audience-Mix, Creator-Mix, Mikrofon, Line In, Aux.

## Rahmen

Immer eine Anfrage, dann eine Antwort. Alles Little Endian.

```
u32 Länge | 01 | Befehl | Folgenummer | 00 | Daten
```

Die Antwort trägt `Befehl | 0x80` und dieselbe Folgenummer. `wN` meint das N-te 32-Bit-Wort der Daten.

Ohne die Begrüßung (20 Statusabfragen, Hintergrund mit Modus `0x0A`, Felder, Hintergrund mit Modus `0x0C`) bleibt das Gerät bei seinem Startbild.

## Befehle

### 0x01 Status

Daten: 4 Nullbytes. Antwort mit 104 Byte:

| Versatz | Inhalt |
| --- | --- |
| 12 | u32 Tasten |
| 16 | 8 × f32 Creator-Mix, 8 × f32 Audience-Mix, 0 bis 10000 |
| 80 | f32 Kopfhörer |
| 84 | 4 × i16 Zählerstand der Regler |
| 92 | u8 Helligkeit |
| 96 | u8 unbekannt, bisher immer 0 |
| 97 | u8 aktiver Mix: 3 Creator, 2 Audience |
| 100 | u16 Stumm-Maske, Bit 0 bis 7 Creator, 8 bis 15 Audience |

Reihenfolge der Kanäle: Mikrofon, Line In, Aux In, System, Game, Music, Chat, Aux.

Die Kopfhörer-Buchse gibt den aktiven Mix aus, der Line Out nicht. Der Befehl für dessen Quelle ist noch nicht bekannt. Auch die Kette steht nicht im Status.

Tasten: `0x01` Stumm, `0x02` Seite, `0x04` Creator/Audience, `0x08` Kette, `0x10` großer Regler, `0x100` bis `0x800` Tasten 1 bis 4, `0x10000` bis `0x80000` Regler 1 bis 4.

### 0x04 Mixer (32 Byte)

| w1 | Wirkung |
| --- | --- |
| 1 | unklar. Die Windows-App schickt beim Start w2 = `0x300`. Mit `0x200` wechselt der Mix nicht, das Umschalten per Software ist noch nicht bekannt |
| 4 | stumm: w6 Maske, w7 Wert |
| 6 | Lautstärke: w4 Maske, w5 f32 in dB (`40·log10(v/10000)`), w6 Stumm-Maske, w7 Stumm-Wert |

### 0x05 Reglerfelder (64 Byte)

| w1 | Wirkung |
| --- | --- |
| 0x02 | Ziele, Byte 12 bis 15: 0 bis 7 Kanal, 8 eigenes Ziel, 9 leer |
| 0x0C | Balkenfarben |
| 0x20 | Pegel: w2 Feld, w8 = 1, w13 links, w14 rechts, 0 bis 255 linear |
| 0x40 | Marke: w2 Feld, w8 = 1, w15 0 bis 10000 |

### 0x06 System (24 Byte)

| w1 | Wirkung |
| --- | --- |
| 1 | Lichter: w2 Maske, w3 Wert. Bit 0 bis 3 Tasten, `0x8000` Seite, `0x10000` Stumm |
| 2 | Helligkeit: w5 in Prozent |

### 0x07 Symbole und Texte

In Stücken zu 2016 Byte: `0, Art, Feld, Versatz, Rest, Länge`, dann die Daten.

| Art | Inhalt |
| --- | --- |
| 10, 9 | Symbol für Regler oder Taste: 256 Farben BGRA, dann 32 × 32 Indizes |
| 6, 5 | Text für Regler oder Taste: 16 Farben BGRA, dann 110 × 16 mit 4 Bit, linkes Pixel oben |

### 0x08 Hintergrund

Stücke zu 2008 Byte: `0, 9, 0, Versatz, Rest, Länge, 0, 0`, dann die Daten: 256 Farben BGRX, dann 480 × 272 Indizes. Anzeigen mit w1 = `0x23`, w3 = Gesamtlänge, w6 = Modus. Das Display stellt nur 5/6/5 Bit je Farbe dar.
