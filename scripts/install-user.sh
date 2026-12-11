#!/usr/bin/env bash
# A development install of SAM into ~/.local, then `sam setup` (Super+Space
# and the user service). The RPM installs the same files under /usr.
#
#   scripts/install-user.sh              build (release), install, set up
#   scripts/install-user.sh --uninstall  `sam setup --undo`, remove the files
set -euo pipefail
cd "$(dirname "$0")/.."

app_id=io.github.luishowin.Sam
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
dict_dir="$data_dir/sam/dictionary"
unit_dir="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
files=(
  "$bin_dir/sam"
  "$bin_dir/sam-voice"
  "$data_dir/applications/$app_id.desktop"
  "$data_dir/dbus-1/services/$app_id.service"
  "$unit_dir/$app_id.service"
  "$data_dir/icons/hicolor/512x512/apps/$app_id.png"
  "$data_dir/icons/hicolor/scalable/apps/$app_id.svg"
  "$dict_dir/dictionary.dat"
  "$dict_dir/dictionary.idx"
  "$dict_dir/sounds.dat"
  "$dict_dir/sounds.idx"
  "$dict_dir/origin.dat"
  "$dict_dir/origin.idx"
  "$dict_dir/LICENSE.wordnet"
  "$dict_dir/LICENSE.wiktionary"
)

# dbus-broker does not watch its service directories.
reload_bus() {
  busctl --user call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus ReloadConfig >/dev/null
}

# Earlier installs put their own hicolor index.theme in ~/.local. It listed
# only app folders and hid the system's index, so GTK stopped looking in the
# other folders there. Remove it, but only if it is exactly the one Sam wrote.
old_index_sha=d85f9115cd5b4675b6c2519f0eb8c43b21eb3ec43cffb8fe83a5c69749822f27
forget_old_index() {
  local index="$data_dir/icons/hicolor/index.theme"
  if [[ -f "$index" ]] && sha256sum "$index" | grep -q "^$old_index_sha "; then
    rm -f "$index"
  fi
}

# GNOME reads a stale cache (that once hid a new icon), so rebuild it.
# --ignore-theme-index: the theme's index is the system's, not one here.
refresh_icon_cache() {
  local dir="$data_dir/icons/hicolor"
  [[ -d "$dir" ]] || return 0
  gtk-update-icon-cache --quiet --force --ignore-theme-index "$dir" || true
}

if [[ "${1:-}" == "--uninstall" ]]; then
  if [[ -x "$bin_dir/sam" ]]; then
    "$bin_dir/sam" setup --undo || true
  fi
  rm -f "${files[@]}"
  forget_old_index
  refresh_icon_cache
  systemctl --user daemon-reload
  reload_bus
  echo "removed SAM from ~/.local"
  exit 0
fi

cargo build --release --locked -p sam -p sam-voice

install -Dm755 target/release/sam "$bin_dir/sam"
install -Dm755 target/release/sam-voice "$bin_dir/sam-voice"
sed "s|^Exec=sam|Exec=$bin_dir/sam|" "data/$app_id.desktop" \
  | install -Dm644 /dev/stdin "$data_dir/applications/$app_id.desktop"
sed "s|@bindir@|$bin_dir|g" "data/dbus/$app_id.service" \
  | install -Dm644 /dev/stdin "$data_dir/dbus-1/services/$app_id.service"
sed "s|@bindir@|$bin_dir|g" "data/systemd/$app_id.service" \
  | install -Dm644 /dev/stdin "$unit_dir/$app_id.service"
install -Dm644 "data/icons/hicolor/512x512/apps/$app_id.png" \
  "$data_dir/icons/hicolor/512x512/apps/$app_id.png"
install -Dm644 "data/icons/hicolor/scalable/apps/$app_id.svg" \
  "$data_dir/icons/hicolor/scalable/apps/$app_id.svg"
install -d "$dict_dir"
install -m644 data/dictionary/*.dat data/dictionary/*.idx "$dict_dir/"
install -m644 data/dictionary/LICENSE.* "$dict_dir/"
forget_old_index
refresh_icon_cache
# The listening cue (§16): what `pw-play` hears on session start.

reload_bus
# A running instance is the old binary; the unit restart below replaces it.
systemctl --user daemon-reload
"$bin_dir/sam" setup
systemctl --user restart "$app_id.service"
echo "installed SAM $("$bin_dir/sam" --version | cut -d' ' -f2) into ~/.local"
