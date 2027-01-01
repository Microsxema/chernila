#!/bin/sh
# Набор значков chernila-folders: серые папки Papirus, остальное из Papirus-Dark
set -eu
dst=$HOME/.local/share/icons/chernila-folders
src=/usr/share/icons/Papirus
dirs=""
rm -rf "$dst"
for size in 16x16 22x22 24x24 32x32 48x48 64x64; do
    mkdir -p "$dst/$size/places"
    for f in "$src/$size/places/"folder-grey*.svg "$src/$size/places/"user-grey*.svg; do
        [ -e "$f" ] || continue
        name=$(basename "$f" | sed 's/-grey//')
        ln -s "$f" "$dst/$size/places/$name"
    done
    for n in inode-directory folder-publicshare folder-public folder-network network-workgroup folder-remote; do
        ln -sf "$src/$size/places/folder-grey.svg" "$dst/$size/places/$n.svg"
    done
    # все прочие имена, ведущие на синие значки (сеть и т. п.)
    for f in "$src/$size/places/"*.svg; do
        target=$(readlink -f "$f")
        case $target in *-blue*) ;; *) continue ;; esac
        grey=$(printf '%s' "$target" | sed 's/-blue/-grey/')
        [ -e "$grey" ] || grey=$src/$size/places/folder-grey.svg
        ln -sf "$grey" "$dst/$size/places/$(basename "$f")"
    done
    mkdir -p "$dst/$size/mimetypes" "$dst/$size/apps"
    for n in application-zip application-x-zip package-x-generic application-x-compressed-tar; do
        ln -s "$src/$size/mimetypes/text-x-generic.svg" "$dst/$size/mimetypes/$n.svg"
    done
    # шестерёнка без бирюзового фона
    for n in preferences-system preferences-desktop; do
        ln -s /usr/share/icons/Papirus-Dark/22x22/actions/configure.svg "$dst/$size/apps/$n.svg"
    done
    for n in system-software-install applications-other; do
        ln -sf "$src/$size/places/folder-grey.svg" "$dst/$size/apps/$n.svg"
    done
    dirs="$dirs$size/places,$size/mimetypes,$size/apps,"
done
{
    printf '[Icon Theme]\nName=chernila-folders\nInherits=Papirus-Dark,hicolor\nDirectories=%s\n' "${dirs%,}"
    for size in 16 22 24 32 48 64; do
        for c in places:Places mimetypes:MimeTypes apps:Applications; do
            printf '\n[%sx%s/%s]\nSize=%s\nContext=%s\nType=Fixed\n' $size $size ${c%:*} $size ${c#*:}
        done
    done
} > "$dst/index.theme"
