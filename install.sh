#!/usr/bin/env bash
# -----------------------------------------------------------------------------
# install.sh — собрать schemkp-gui и установить для текущего пользователя.
#
#   ./install.sh
#   schemkp-gui            # из терминала
#   ... или найти «SchemKP — miniDiLaB-CIII» в меню приложений.
#
# Ставится в ~/.local (без sudo): бинарник, .desktop и иконка. udev-правило
# для FT245R (09fb:6001, mode 0666) на большинстве систем уже есть; если нет —
# скрипт подскажет.
# -----------------------------------------------------------------------------
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"
APP_DIR="${APP_DIR:-$HOME/.local/share/applications}"
ICON_DIR="${ICON_DIR:-$HOME/.local/share/icons/hicolor/scalable/apps}"

echo "==> Сборка (cargo build --release)"
cargo build --release --manifest-path "$ROOT/Cargo.toml"

echo "==> Установка"
install -Dm755 "$ROOT/target/release/schemkp-gui" "$BIN_DIR/schemkp-gui"
install -Dm644 "$ROOT/packaging/schemkp-gui.svg" "$ICON_DIR/schemkp-gui.svg"
mkdir -p "$APP_DIR"
sed "s|@BIN@|$BIN_DIR/schemkp-gui|" \
    "$ROOT/packaging/schemkp-gui.desktop.in" > "$APP_DIR/schemkp-gui.desktop"
chmod 644 "$APP_DIR/schemkp-gui.desktop"

update-desktop-database "$APP_DIR" 2>/dev/null || true
gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true

echo
echo "Готово: $BIN_DIR/schemkp-gui"
echo "Запуск: schemkp-gui  (или «SchemKP — miniDiLaB-CIII» в меню приложений)"
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "Внимание: $BIN_DIR нет в PATH — добавьте его в ~/.profile или ~/.zshrc." ;;
esac

if ! grep -qs '09fb' /etc/udev/rules.d/*.rules 2>/dev/null; then
    echo
    echo "Для доступа к USB без root добавьте udev-правило:"
    cat <<'EOF'
  echo 'SUBSYSTEM=="usb", ATTR{idVendor}=="09fb", ATTR{idProduct}=="6001", MODE="0666"' \
      | sudo tee /etc/udev/rules.d/51-usbblaster.rules
  sudo udevadm control --reload && sudo udevadm trigger
EOF
fi
