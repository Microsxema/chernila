[global_config]
    title_transmit_bg_color = "#282726"
    title_transmit_fg_color = "#da702c"
    title_receive_bg_color = "#282726"
    title_receive_fg_color = "#da702c"
    title_inactive_bg_color = "#282726"
    title_inactive_fg_color = "#878580"
[profiles]
  [[default]]
    use_system_font = False
    font = JetBrainsMono NF 11
    scrollbar_position = hidden
    show_titlebar = False
    background_color = "#100f0f"
    foreground_color = "#cecdc3"
    cursor_color_default = False
    cursor_bg_color = "#da702c"
    palette = "#100f0f:#d14d41:#879a39:#d0a215:#4385be:#ce5d97:#3aa99f:#878580:#575653:#d14d41:#879a39:#d0a215:#4385be:#ce5d97:#3aa99f:#cecdc3"
[layouts]
  [[default]]
    [[[window0]]]
      type = Window
      parent = ""
    [[[child1]]]
      type = Terminal
      parent = window0
      profile = default
[plugins]
