#!/bin/sh
# цвета доски Rnote; apply.sh ink|paper
s=com.github.flxzt.rnote
if [ "$1" = paper ]; then
    scheme=force-light; pen='(0.063, 0.059, 0.059, 1.0)'; bg='"r":1.0,"g":0.988,"b":0.941'; dot='"r":0.808,"g":0.804,"b":0.765'; hi='(0.737, 0.322, 0.082, 1.0)'
else
    scheme=force-dark; pen='(0.808, 0.804, 0.765, 1.0)'; bg='"r":0.110,"g":0.106,"b":0.102'; dot='"r":0.204,"g":0.200,"b":0.192'; hi='(0.855, 0.439, 0.173, 1.0)'
fi
mkdir -p "$HOME/Notes"
gsettings set $s color-scheme "$scheme"
gsettings set $s active-stroke-color "$pen"
gsettings set $s colorpicker-color-1 "$pen"
gsettings set $s colorpicker-color-2 "$hi"
gsettings set $s colorpicker-color-4 '(0.263, 0.522, 0.745, 1.0)'
gsettings set $s colorpicker-color-5 '(0.227, 0.663, 0.624, 1.0)'
gsettings set $s colorpicker-color-6 '(0.529, 0.604, 0.224, 1.0)'
gsettings set $s colorpicker-color-7 '(0.816, 0.635, 0.082, 1.0)'
gsettings set $s colorpicker-color-8 '(0.808, 0.365, 0.592, 1.0)'
gsettings set $s colorpicker-color-9 '(0.820, 0.302, 0.255, 1.0)'
gsettings set $s document-config-preset "{\"format\":{\"show_borders\":false,\"show_origin_indicator\":false},\"background\":{\"color\":{$bg,\"a\":1.0},\"pattern\":\"grid\",\"pattern_size\":[32.0,32.0],\"pattern_color\":{$dot,\"a\":1.0}}}"
gsettings set $s workspace-list "[(b'$HOME/Notes', 'folder-symbolic', uint32 442479871, 'Notes')]"
