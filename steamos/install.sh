#!/bin/bash
# Claw Licht installieren (einmalig, braucht das sudo-Passwort):
#   sudo bash install.sh
# Kopiert das Programm nach ~/Applications/claw-licht, legt einen Startmenü-Eintrag an
# und erlaubt dem angemeldeten Benutzer den Zugriff auf den Claw-Controller.
set -e
HERE="$(cd "$(dirname "$0")" && pwd)"
if [ "$(id -u)" -ne 0 ]; then
  echo "Bitte so starten: sudo bash install.sh"
  echo "(Auf SteamOS vorher einmal im Terminal 'passwd' ausführen, falls noch kein Passwort gesetzt ist.)"
  exit 1
fi
USER_NAME="${SUDO_USER:-deck}"
USER_HOME="$(getent passwd "$USER_NAME" | cut -d: -f6)"
DEST="$USER_HOME/Applications/claw-licht"
mkdir -p "$DEST" "$USER_HOME/.local/share/applications"
install -m 0755 "$HERE/claw-licht" "$DEST/claw-licht"
install -m 0644 "$HERE/claw-diagnose.sh" "$DEST/claw-diagnose.sh"
cat > "$USER_HOME/.local/share/applications/claw-licht.desktop" <<DESK
[Desktop Entry]
Type=Application
Name=Claw Licht
Comment=RGB-Licht des MSI Claw
Exec=$DEST/claw-licht
Terminal=false
Categories=Utility;Settings;
DESK
chown -R "$USER_NAME" "$DEST" "$USER_HOME/.local/share/applications/claw-licht.desktop"
install -m 0644 "$HERE/70-claw-licht.rules" /etc/udev/rules.d/70-claw-licht.rules
udevadm control --reload-rules
udevadm trigger --subsystem-match=hidraw
echo "Fertig. 'Claw Licht' steht jetzt im Startmenü (Desktop-Modus)."
echo "Für den Spielmodus: in Steam 'Nicht-Steam-Spiel hinzufügen' und Claw Licht auswählen."
