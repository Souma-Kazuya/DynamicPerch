#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "==> Building release binary..."
cargo build --release

APPDIR="$ROOT/AppDir"
DIST="$ROOT/dist"
TOOLS="$ROOT/.tools"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$DIST" "$TOOLS"

cp "$ROOT/target/release/dynamic-perch" "$APPDIR/usr/bin/dynamic-perch"
chmod +x "$APPDIR/usr/bin/dynamic-perch"

# Bundle libgtk4-layer-shell so distros without it preinstalled can run the AppImage
for lib in $(ldd "$ROOT/target/release/dynamic-perch" | awk '/gtk4-layer-shell/ {print $3}'); do
  if [ -f "$lib" ]; then
    cp -L "$lib" "$APPDIR/usr/lib/"
  fi
done

cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "$0")")"
export LD_LIBRARY_PATH="$HERE/usr/lib:${LD_LIBRARY_PATH:-}"
exec "$HERE/usr/bin/dynamic-perch" "$@"
EOF
chmod +x "$APPDIR/AppRun"

cat > "$APPDIR/dynamic-perch.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Dynamic Perch
Comment=Dynamic-Island-style top notch for Linux (Wayland & X11)
Exec=dynamic-perch
Icon=dynamic-perch
Categories=Utility;System;
Terminal=false
EOF

cat > "$APPDIR/dynamic-perch.svg" <<'EOF'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <rect width="128" height="128" rx="28" fill="#160B0F"/>
  <rect x="20" y="34" width="88" height="32" rx="16" fill="#2A141B" stroke="#E11D48" stroke-width="4"/>
  <circle cx="42" cy="50" r="6" fill="#E11D48"/>
  <rect x="58" y="45" width="36" height="10" rx="5" fill="#FAF5F7"/>
</svg>
EOF
cp "$APPDIR/dynamic-perch.svg" "$APPDIR/.DirIcon"

APPIMAGETOOL="$TOOLS/appimagetool-x86_64.AppImage"
if [ ! -x "$APPIMAGETOOL" ]; then
  echo "==> Downloading appimagetool..."
  curl -fsSL -o "$APPIMAGETOOL" \
    "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
  chmod +x "$APPIMAGETOOL"
fi

echo "==> Packaging DynamicPerch-x86_64.AppImage..."
ARCH=x86_64 "$APPIMAGETOOL" --appimage-extract-and-run "$APPDIR" "$DIST/DynamicPerch-x86_64.AppImage"
chmod +x "$DIST/DynamicPerch-x86_64.AppImage"
cp "$ROOT/target/release/dynamic-perch" "$DIST/dynamic-perch-linux-x86_64"
chmod +x "$DIST/dynamic-perch-linux-x86_64"
(cd "$DIST" && sha256sum DynamicPerch-x86_64.AppImage dynamic-perch-linux-x86_64 > SHA256SUMS.txt)
echo "==> Done: $DIST/DynamicPerch-x86_64.AppImage (+ dynamic-perch-linux-x86_64, SHA256SUMS.txt)"
