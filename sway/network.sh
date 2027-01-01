#!/bin/sh
# настройки сети (nmtui) в цветах темы: имена берутся из палитры терминала
export NEWT_COLORS='
root=white,black
roottext=gray,black
helpline=gray,black
window=white,black
border=gray,black
shadow=black,black
title=brown,black
label=white,black
textbox=white,black
acttextbox=black,brown
entry=white,black
disentry=gray,black
listbox=white,black
actlistbox=black,lightgray
sellistbox=brown,black
actsellistbox=black,brown
button=black,brown
actbutton=black,brown
compactbutton=white,black
checkbox=white,black
actcheckbox=black,brown
emptyscale=,gray
fullscale=,brown
'
exec nmtui "${@:-connect}"
