#!/bin/sh
# Builds FFmpeg (ffmpeg, ffprobe) with the STLR demuxer, into target/ffmpeg.
#
#   FFMPEG_SRC=/path/to/ffmpeg sh integrations/ffmpeg/build.sh
#
# FFMPEG_SRC: an FFmpeg n8.1.x source checkout with Unix line endings (git clone -c core.autocrlf=false --depth 1
# --branch n8.1.4 https://git.ffmpeg.org/ffmpeg.git). The patch and libstlr.c are applied to it once.
# Windows: run in an MSYS2 UCRT64 shell with the Windows PATH inherited, so cargo is found
# (MSYSTEM=UCRT64 MSYS2_PATH_TYPE=inherit C:\msys64\usr\bin\bash -lc "..."). Needs make, nasm and pkgconf from MSYS2;
# x264 (mingw-w64-ucrt-x86_64-x264) is used when present, so the build can also write H.264.
set -e
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
src=${FFMPEG_SRC:?set FFMPEG_SRC to an FFmpeg n8.1.x source checkout}
out="$root/target/ffmpeg"

case "$(uname -s)" in
MINGW* | MSYS*)
    target=x86_64-pc-windows-gnu
    libdir="$root/target/$target/release"
    syslibs="-lkernel32 -lntdll -luserenv -lws2_32 -ldbghelp -lbcrypt"   # cargo --print native-static-libs
    static="-static"
    ;;
*)
    target=""
    libdir="$root/target/release"
    syslibs="-lpthread -ldl -lm"
    static=""
    ;;
esac

# 1. the STLR library, as a static library
(cd "$root" && cargo build --release -p stlr-capi ${target:+--target $target})

# 2. the demuxer into the FFmpeg source (once)
cd "$src"
if git apply --check "$here/ffmpeg-8.1.patch" 2>/dev/null; then
    git apply "$here/ffmpeg-8.1.patch"
fi
cp "$here/libstlr.c" libavformat/libstlr.c

# 3. configure and build: no other outside libraries, so the programs need nothing next to them
x264=""
if pkg-config --exists x264; then x264="--enable-gpl --enable-libx264"; fi
./configure --prefix="$out" --enable-libstlr $x264 --disable-autodetect --enable-zlib --disable-doc --disable-ffplay \
    --pkg-config-flags=--static \
    --extra-cflags="-I$root/crates/stlr-capi/include" \
    --extra-ldflags="-L$libdir $static" \
    --extra-libs="$syslibs"
make -j"$(nproc)"
make install
echo "built $out/bin/ffmpeg and ffprobe"
