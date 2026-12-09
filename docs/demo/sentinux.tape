# Records docs/demo/sentinux.gif with https://github.com/charmbracelet/vhs
# Run it through scripts/demo-gif.sh, from the repository root.
#
# The terminal is limited to 90x24 cells with stty: below 100 columns the
# header does not print the machine's hostname, and with the demo nodes card
# on screen the system card is too short to list process names. Only views that never show the hostname
# are recorded (dashboard, help, configuration editor). The screensaver (shown
# at start-up, woken while the recording is hidden), the nodes grid and the
# wall view are left out on purpose.

Output docs/demo/sentinux.gif

Set Shell "bash"
Set FontSize 16
Set Width 1000
Set Height 620
Set Padding 10
Set TypingSpeed 40ms
Set Theme "Builtin Dark"

Hide
Type "stty cols 90 rows 24 && clear && ./target/release/sentinux --config docs/demo/config.yaml"
Enter
# Sentinux starts on the ambient screensaver, which prints the hostname:
# wake it up before the recording becomes visible (any key wakes it).
Sleep 3s
Type "x"
Sleep 1s
Show

# Dashboard: CPU, memory, storage, network and agenda update live
Sleep 6s

# Help overlay
Type "?"
Sleep 3s
Type "?"
Sleep 1s

# Built-in configuration editor
Type "c"
Sleep 2s
Down
Sleep 500ms
Down
Sleep 500ms
Down
Sleep 2s
Escape
Sleep 2s

Hide
Type "q"
Sleep 1s
