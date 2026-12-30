# Where desktop_check.py clicks on each runner's screen. Read a screenshot of the run and correct a point when a screen changed.
case $system-$CHECK in
  *-bots) export STEPS="wait 15; type hello; key enter; wait 40" ;;
  macos-update) grep -q '"tag_name": *"v0.3.0"' feed-old/release.json && export NO_AGENT=1 || true ;;  # its updater stops when an agent is connected (#229)
  macos-new) export STEPS="wait 8; key c; wait 4; key h; wait 4; key m; wait 4; key p; wait 2; key right; key right; wait 2; key command+z; wait 2; key command+s; wait 4; key command+k; wait 2; type agent; wait 2; key enter; wait 6" PROJECT=tools/assembly/example ;;
  *-new) export STEPS="wait 8; key c; wait 4; key h; wait 4; key m; wait 4; key p; wait 2; key right; key right; wait 2; key ctrl+z; wait 2; key ctrl+s; wait 4; key ctrl+k; wait 2; type agent mode; wait 2; key enter; wait 6" PROJECT=tools/assembly/example ;;
esac
