# Warule

Selfhosted Game-Launcher und -Store für eigene Spiele – eine Open-Source-Alternative zu Steam für Freundeskreise.

- **Server** (`server/`, Rust, axum, SQLite, Docker): Spiele-Store, OAuth-Login (Benutzername/Passwort, **keine E-Mail**), Registrierung nur per Einladungscode (erster Benutzer = Admin), Cloud-Saves, Spielzeit, Freunde/Presence per WebSocket, WireGuard-Server (nur internes Netz, kein Internet), Admin-Website.
- **Launcher** (`launcher/`, Tauri 2 + React, Rust-Backend): Windows (Installer + Portable) und Linux (tar.gz + AppImage; Spiele laufen nativ oder über Proton mit Runner-Manager).

## Server starten
```sh
docker build -t warule-server -f server/Dockerfile .
docker run -d --name warule -p 8080:8080 -p 51820:51820/udp \
  --cap-add NET_ADMIN --sysctl net.ipv4.ip_forward=1 \
  -e WARULE_PUBLIC_URL=https://warule.example.org \
  -e WARULE_WG_ENABLED=1 -e WARULE_WG_ENDPOINT=warule.example.org:51820 \
  -v warule-data:/data warule-server
```
Hinter einem Reverse-Proxy (TLS) betreiben. Konfiguration alternativ über `config.toml` (siehe `server/config.example.toml`, Pfad per `WARULE_CONFIG`).
Den ersten Benutzer auf der Website registrieren (wird Admin); weitere Benutzer brauchen einen Einladungscode (Admin-Bereich).

## Spiele bereitstellen
Im Admin-Bereich der Website Spiel/DLC anlegen und ZIPs hochladen. Statt eines Uploads kann pro Plattform eine **externe ZIP-URL** (z.B. S3) hinterlegt werden (direkter http(s)-Link mit Range-Support; optional SHA-256 und Größe). Bilder/Trailer bleiben auf dem Server. Optional liegt im ZIP eine `install.cmd` (wird nach dem Entpacken ausgeführt). DLCs verweisen auf das Hauptspiel und werden in den angegebenen Unterordner entpackt.

## Launcher bauen
```sh
cd launcher && bun install && cargo tauri build
```
Discord-Presence: Application-ID beim Build per `WARULE_DISCORD_APP_ID` (in der CI bereits gesetzt; lokal z.B. `WARULE_DISCORD_APP_ID=... cargo tauri build`).
Portable Windows-Version: `portable.flag` neben der EXE → Daten liegen in `warule-data/`.
Standard-Datenordner: Windows `%APPDATA%/warule`, Linux `~/.local/warule`.

## VPN
Der Launcher meldet sich automatisch beim Server an. Der WireGuard-Tunnel läuft **komplett im Launcher** (Userspace, `boringtun`) – es werden weder Root-Rechte noch Systemtreiber, Interfaces oder Dienste benötigt. Der Server ist unverändert ein normaler WireGuard-Server und verbindet nur befreundete Nutzer miteinander.

Spiele nutzen den Tunnel nur, wenn in den Spiel-Metadaten Netzwerk-Ports eingetragen sind (`net_ports`, z.B. `7777` = TCP+UDP, `tcp:7777`, `udp:27015`):
- **Linux (Standard):** Das Spiel startet in einem eigenen, rootlosen Netzwerk-Namespace (`pasta` + Benutzer-Namespace) mit einem virtuellen Interface und seiner VPN-Adresse (`10.77.0.N`). Es kann Freunde direkt per IP erreichen; normales Internet bleibt erhalten. Dem Host-System wird nichts hinzugefügt.
- **Fallback (Windows, Linux ohne Namespaces, z.B. Ubuntu 24.04 mit AppArmor-Beschränkung):** Der Launcher leitet lokale Adressen `127.77.0.N:Port` durch den Tunnel zum Freund und eingehende Verbindungen an das Spiel weiter. Im Freunde-Tab steht pro Freund die Adresse mit Port, die im Spiel einzutragen ist. LAN-Erkennung per Broadcast und dynamische Ports funktionieren so nicht.

## Sprachen
Deutsch und Englisch (Englisch ist Standard; Auswahl nach Systemsprache, im Launcher unter Einstellungen umstellbar). Gilt für Launcher, Website und Server-Fehlermeldungen (Accept-Language).

## Lizenz
GPL-3.0-or-later.
