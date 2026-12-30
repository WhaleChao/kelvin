# Where desktop_check.py clicks on each runner's screen. Read a screenshot of the run and correct a point when a screen changed.
case $system-$CHECK in
  *-bots) export STEPS="wait 15; type hello; key enter; wait 40" ;;
  macos-update) grep -q '"tag_name": *"v0.3.0"' feed-old/release.json && export NO_AGENT=1 || true ;;  # its updater stops when an agent is connected (#229)
  macos-new) export STEPS="wait 8; key option+b; wait 4; click 700,300; wait 2; type CHECKED-034; key enter; wait 2; key command+s; wait 5" ;;
  *-new) export STEPS="wait 8; key alt+b; wait 4; click 700,300; wait 2; type CHECKED-034; key enter; wait 2; key ctrl+s; wait 5" ;;
esac
