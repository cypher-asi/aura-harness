### Tests give the same result on any machine, date and time zone

##### Fixed

- The terminal UI's workflow, merge card, HISTORY and QUEUE goldens and assertions failed in any time zone but UTC, and some in zones past UTC+12. Their fixture times are now set on the local clock (`wall_clock::local_ms`, `local_rfc3339`), so the panels still convert to local time and draw the same wall-clock times everywhere.
- The REPO tab golden showed ages counted from 1970, which changed every week. Its timeline is now hours and a day old.
- The channel form's folder tests failed when the temporary folder was a link or a long path. They now resolve links and accept the path as the field cuts it.
- The TERMINAL tab's pty tests ran the shell with the user's home folder, language and `LESS`, and vim wrote `~/.viminfo`. The shell now gets a home folder of its own, `LC_ALL=C` and no viminfo. A test whose tool is missing says it is skipping. The vim test now waits for vim's `~` rows instead of the file's name on its message line, which some vim builds show as a cut full path (`"<tes.txt" [New]`). The Ctrl-C test now interrupts `cat` instead of `echo; sleep`, whose Ctrl-C could reach the shell between the two commands and leave `sleep` running.
- Two desktop QUEUE day tests failed east of UTC+12. They now queue at local noon.
