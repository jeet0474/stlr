#!/bin/sh
# Build the VLC 3.0 plugin on Windows with mingw-w64 gcc (the toolchain VLC itself is built with).
#
#   VLC_INCLUDE=/path/to/vlc-3.0.x/include  VLC_DIR="/c/Program Files/VideoLAN/VLC"  sh integrations/vlc/build.sh
#
# VLC_INCLUDE: the include/ folder of the VLC source for the installed version (the Windows installer has no SDK).
# Output: target/vlc/libstlr_plugin.dll. Load it with VLC_PLUGIN_PATH=target/vlc (no admin rights needed), or
# copy it to VLC's plugins/demux folder.
set -eu
cd "$(dirname "$0")/../.."
: "${VLC_INCLUDE:?set VLC_INCLUDE to the include/ folder of the VLC 3.0 source}"
VLC_DIR=${VLC_DIR:-"/c/Program Files/VideoLAN/VLC"}
OUT=target/vlc
mkdir -p "$OUT"

cargo build --release -p stlr-capi --target x86_64-pc-windows-gnu

# import library for libvlccore.dll, made from the installed DLL
if [ ! -f "$OUT/libvlccore.dll.a" ]; then
    (cd "$OUT" && gendef - "$VLC_DIR/libvlccore.dll" > libvlccore.def && dlltool -d libvlccore.def -l libvlccore.dll.a)
fi

gcc -std=gnu11 -O2 -Wall -Wextra -Wno-unused-parameter -shared \
    -D__PLUGIN__ -DMODULE_STRING='"stlr"' -D_FILE_OFFSET_BITS=64 \
    -I"$VLC_INCLUDE" -Icrates/stlr-capi/include \
    integrations/vlc/stlr_vlc.c \
    target/x86_64-pc-windows-gnu/release/libstlr.a "$OUT/libvlccore.dll.a" \
    -lws2_32 -luserenv -lbcrypt -lntdll -lsynchronization -static-libgcc \
    -o "$OUT/libstlr_plugin.dll"
echo "built $OUT/libstlr_plugin.dll"
