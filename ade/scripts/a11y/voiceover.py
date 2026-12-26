# Writes each change of what VoiceOver said last, with the time.
import datetime, os, subprocess

script = """
set lastSaid to ""
repeat
  try
    tell application "VoiceOver" to set said to content of last phrase
  on error message
    set said to "! " & message
  end try
  if said is not lastSaid then
    set lastSaid to said
    log said
  end if
  delay 0.05
end repeat
"""
reader = subprocess.Popen(["osascript", "-e", script], stderr=subprocess.PIPE, text=True)
with open(os.environ["ADE_READER_OUT"] + "/voiceover.log", "a", buffering=1) as log:
    for line in reader.stderr:
        now = datetime.datetime.now(datetime.timezone.utc).strftime("%H:%M:%S.%f")[:-3]
        log.write(f"{now} {line.rstrip()}\n")
