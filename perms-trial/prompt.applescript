-- prompt.applescript list | <button name>
on run argv
  set wanted to item 1 of argv
  set report to ""
  tell application "System Events"
    repeat with owner in {"UserNotificationCenter", "universalAccessAuthWarn", "CoreServicesUIAgent"}
      if exists process owner then
        tell process owner
          repeat with w in windows
            set words_ to ""
            try
              repeat with s in (static texts of w)
                set words_ to words_ & (value of s as text) & " / "
              end repeat
            end try
            set names_ to ""
            try
              repeat with b in (buttons of w)
                set names_ to names_ & (name of b as text) & " | "
              end repeat
            end try
            set report to report & owner & ": " & words_ & " [" & names_ & "]" & linefeed
            if wanted is not "list" then
              try
                click (first button of w whose name is wanted)
                set report to report & "clicked " & wanted & linefeed
              on error e
                set report to report & "no click: " & e & linefeed
              end try
            end if
          end repeat
        end tell
      end if
    end repeat
  end tell
  return report
end run
