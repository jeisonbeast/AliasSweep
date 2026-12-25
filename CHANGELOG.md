# What's new

Each version's notes are also shown on its release page and inside the app
when an update is offered.

## 0.8.0-beta.6

For moves to Trash that stop dead on Proton Mail Bridge and only carry on
after Bridge is restarted.

- New switch in Settings, off until you turn it on: "Restart Proton Mail
  Bridge when it stops answering". After four minutes of silence the app quits
  Bridge, opens it again, waits for it and carries on with the move. It does
  this at most three times per move, and only for a mail server on this
  computer.
- With the switch off, the status line says "Bridge stopped answering. Restart
  Bridge and this carries on". Restart Bridge and the move continues by
  itself. There is no need to close AliasSweep or start the move again.
- A silent server is now told apart from a slow one after four minutes instead
  of twenty: the app drops its connections and opens fresh ones.
- Stop works at once, even while the server is silent. Before, it could wait
  minutes for an answer that was never coming.
- With Bridge the app uses two connections at most. Bridge handles one move at
  a time however many connections ask, so more of them only queued up.
- While the mail server is starting up, the move waits and knocks every ten
  seconds instead of counting that as a failure.

## 0.8.0-beta.5

Moving mail to Trash when the mail server is overloaded. Proton Mail Bridge
passes every move on to Proton, and after many thousands of them Proton tells
it to slow down. Bridge then waits before answering, sometimes for minutes, and
the move looked stuck at "server not answering".

- The app now eases off instead of pushing on. At the first sign of strain (a
  very slow batch, a refusal, a lost connection) every connection pauses, half
  of them stop working, and batches get small. The pause starts at 15 seconds
  and doubles up to two minutes. As batches go through quickly again, the
  connections come back one at a time.
- A refusal from a busy server ("try again later") is retried after the pause.
  Before, it ended the move with an error.
- A connection waits up to four minutes for an answer before treating it as
  lost. Hanging up sooner only made the server do the same work twice.
- The status line says what is happening: "Server busy, retrying in 45 s".
- It gives up only after 20 minutes with nothing moved, and says to let the
  server rest. What was moved stays moved.

## 0.8.0-beta.4

- Turning an alias off or on shows straight away. Before, the change waited in
  line behind whatever else was running (a long move to Trash, say) and the
  screen only caught up when that finished. The same goes for blocking a
  sender.
- Switching off, describing or deleting many aliases now runs alongside mail
  tasks instead of behind them, with its own line and Stop button. The rows
  show as off at once, and the list is read again when the work is done, so
  anything the alias service refused is put back.

## 0.8.0-beta.3

Moving mail to Trash no longer sits there without a word.

- The breach check runs alongside other tasks instead of in front of them. It
  takes hours for a few thousand addresses, and in beta 2 a move to Trash
  started after it had to wait for it to finish. Now both run at once, each
  with its own line and Stop button in the sidebar.
- When the mail server is slow to answer, the status line says so and counts
  the seconds, and says when a dropped connection is signing in again. Before,
  the count just stopped moving.
- If the server answers nothing for five minutes, the move stops and explains,
  instead of waiting indefinitely. What was moved stays moved, and running it
  again carries on with the rest.
- After a dropped connection the app first asks the server which emails of the
  interrupted batch are still there, so it doesn't repeat a move that had
  already gone through, and it restarts with smaller batches.

## 0.8.0-beta.2

- Leak alerts. After each check for new mail, an alias that was already in use
  and now hears from a sender it never heard from before is flagged. A message
  says so, the Aliases list has a "New senders" view, and the alias's page
  names the sender, with a Dismiss button. The first scan after this update
  only takes stock; alerts start from the scan after that.
- Have I Been Pwned, part one, no key needed: download the public list of
  breaches and services that had one are marked "Breached", with the date, how
  many accounts and what was exposed. Nothing about you is sent.
- Have I Been Pwned, part two, with your own API key: check every address for
  breaches. It reads your plan's rate (10 a minute on Core 1) and keeps to it,
  runs as a task you can stop, and carries on after a restart. Addresses found
  are tagged and listed under "In a breach". One alias or a selection can be
  checked on its own. The key is kept in your system keychain.

## 0.8.0-beta.1

New

- Move mail to Trash by age. The Trash dialog now offers "only mail older
  than" (a month up to five years) and "everything except the newest" (1 to
  100), and shows how many emails and how much space that is before you agree.
- Read an email before deciding. Click its subject to see it as plain text.
  It is fetched from your mailbox for that moment and not saved, and no
  pictures or links are loaded.
- Aliases with no mail. The Aliases view has a "No mail" list: aliases your
  alias service knows about that nothing in your scanned folders was sent to.
- Delete an alias at SimpleLogin or addy.io, one at a time or many, beside
  turning it off.
- Kept services are protected. When a selection or a whole alias is moved to
  Trash, mail from services marked Keep is left alone unless you untick that.
- Space. Each service and alias shows how much room its mail takes, and both
  lists can be sorted by "Most space". Sizes are read on the next check for
  new mail; nothing is downloaded again for it.
- Export. Settings can save a CSV file to Downloads with one line per service
  and alias.
- Unfinished tasks survive closing the app. Next time it opens, it offers to
  carry on with them.

Fixed

- On the smallest window, the buttons beside a service or alias ran off the
  right edge. They now wrap.
- Messages at the bottom of the window no longer cover the selection bar.
- The line above the list no longer breaks awkwardly.

## 0.7.1-beta.2

- Sort by "Oldest mail". Services and aliases can be listed by their oldest
  email, so a clean-up can start with the mail that has been sitting longest.
  In that order each row shows the date of its oldest email.
- The emails under an alias can be shown oldest first or newest first.
- "Most recent" is now called "Newest mail", to sit beside "Oldest mail".
- The app remembers the sort order you chose, for the lists and for emails.

## 0.7.1-beta.1

A review of the whole app: fixes first, then things that make a clean-up quicker.

Fixed

- Tall dialogs (a mailbox's settings, Settings) could run off the bottom of a
  small window, leaving their buttons out of reach. They now stay inside the
  window and scroll, with the buttons always in view.
- "Remove mailbox" asks before it removes anything. It used to act on one click.
- Moving mail to Trash no longer fails because one connection dropped or timed
  out. That connection signs in again and repeats its batch, and the others
  carry on meanwhile. A move only reports an error if mail was really left behind.
- If the mail server answers a scan with an empty folder list, the scan stops
  with a message instead of forgetting the mailbox's folders and mail.
- Typing quickly in the search box can no longer leave an older result on screen.
- The count while moving mail to Trash leaves out mail that is already there.
- Spaces pasted around an email address or server name are ignored.

Better

- Undo. Marking something done or kept shows "Undo" for a few seconds.
- When the open service or alias has been emptied into Trash, the next one in
  the list opens by itself.
- The up and down arrow keys (or J and K) walk through the list. The open item
  always scrolls into view.
- Saving scanned mail is quicker, and so is moving a single email to Trash in
  a large mailbox.

## 0.7.0

Everything from the seven beta versions, now for everyone.

- Stop the task in progress. If it is slow to stop, the next task starts anyway
  after a few seconds, and a stuck mail server can no longer hang the app.
- Progress you can see: counts while mail moves to Trash, the folder a scan is
  on, and how long each task has been running. The sidebar status stays pinned
  in place.
- Moving mail to Trash is faster, with several connections working at once.
  Settings lets you choose 1, 3 (the default), 6 or 10.
- Faster first scan, a "Rescan from scratch" for each mailbox, and optional
  automatic scans when the app opens and on a timer.
- Alias descriptions for SimpleLogin and addy.io: add or edit one, or describe
  many aliases at once after the service that writes to them.
- Click an alias's address to copy it.
- Aliases can be marked done, like services. Marking the open service or alias
  opens the next one in the list.
- Settings can hide the clean-up numbers, clear scanned mail and rescan, and
  copy an activity log for bug reports.
- The app shows what's new before you install an update, and every release
  carries notes.
- Moved to a newer mail library; the old one was about to stop being supported.

## 0.7.0-beta.7

- Click an alias's address on its page to copy it. Alias rows on a service's
  page have a copy button too.
- Aliases can be marked done, like services. A done alias leaves the "To review"
  list and can be found again under "Done".
- Marking the open service or alias done (or kept) opens the next one in the
  list, so you can work down the list one click at a time.

## 0.7.0-beta.6

- Settings lets you choose how many connections move mail to Trash at once: 1,
  3 (the default), 6 or 10. Proton Mail Bridge sets no connection limit for this
  app, so higher numbers are worth trying on a large clean-up.

## 0.7.0-beta.5

- Moving mail to Trash is faster. Three connections now work at the same time
  instead of one, and each sends bigger batches when the server keeps up and
  smaller ones when it doesn't. On a slow test server, 6,000 emails took 5
  seconds instead of 12.
- What was already moved is still recorded if a move is stopped or fails
  part-way.

## 0.7.0-beta.4

- Alias descriptions. Add or edit the description of an alias (SimpleLogin calls
  it a note), with one-click suggestions for the service name or its website,
  or type your own.
- Describe many aliases at once: every alias a service uses, or a whole
  selection, each named after the service that writes to it. Aliases that
  already have a description can be left alone.
- The alias list shows each alias's description and can be searched by it.
- Works with SimpleLogin and addy.io, hosted or self-hosted.

## 0.7.0-beta.3

- Settings can hide the "Your cleanup so far" numbers in the sidebar.
- Settings has a "Clear scanned mail and rescan" button for when the list looks
  wrong. It stops whatever is running, forgets what was read, and reads every
  mailbox again. Marks, merges, names and unsubscribe history are kept.
- Settings can copy an activity log (folder names, counts and errors, never the
  contents of mail) to paste into a bug report.
- The app shows what's new before you install an update.
- Beta versions are labelled "Beta" next to the version number.
- Every release now carries notes like these.

## 0.7.0-beta.2

- The task status in the sidebar is pinned to the bottom and no longer shifts
  as numbers change. Only the lists above it scroll.
- A scan shows which folder it is on ("Folder 3 of 12: Archive"), so there is
  always something to see even when a folder has nothing new.
- Tidier sidebar footer.

## 0.7.0-beta.1

- Stop button for the task in progress. If it is slow to stop, the next task
  starts anyway after a few seconds.
- Mail connections give up after 20 seconds trying to connect or 2 minutes of
  silence, so a stuck server can't hang the app.
- Moving mail to Trash shows its count straight away and updates every 100
  emails. Every task shows how long it has been running.
- Faster first scan: only the header lines the app reads are downloaded.
- "Rescan from scratch" in each mailbox's settings.
- Optional automatic scans when the app opens and on a timer.
- Moved to a newer mail library; the old one was about to stop being supported.

## 0.6.1

- Settings, with a choice between finished versions only and beta versions too.

## 0.6.0

- Tasks queue up. Start a delete and line up more while it runs; they go one
  after another. Waiting tasks can be cancelled.
- The app asks before closing while tasks are unfinished.
- Unsubscribe results no longer interrupt another dialog; the last results can
  be reopened from the sidebar.

## 0.5.1

- The lists load reliably when the window opens, even while a scan is writing.
- Removed the browser-style "Reload" from the right-click menu.

## 0.5.0

- "Turn off alias" as an alternative to unsubscribing, for one alias, every
  alias a service uses, or a whole selection. Appears when the alias belongs to
  a linked SimpleLogin or addy.io account.

## 0.4.1

- A folder the mail server refuses to open is skipped instead of stopping the
  whole scan, and the app says which one.

## 0.4.0

- addy.io (AnonAddy) support, hosted and self-hosted, within its limit of 60
  requests a minute.

## 0.3.1

- A running tally in the sidebar: emails moved to Trash, unsubscribes, and an
  estimate of the time saved.

## 0.3.0

- Alias view: see every service writing to one alias, to spot aliases that were
  shared or leaked.
- Block a single sender on one alias through SimpleLogin.
- Mark services "keep" or "done" so they leave the review list.
- Services that keep mailing after an unsubscribe are flagged "Still mailing".
- Merge services that belong to one company, rename them, or split a mailing
  platform's domain into its separate senders.

## 0.2.0

- The app checks GitHub for new versions and can update itself.

## 0.1.1

- Reading the alias list from SimpleLogin stays under its rate limit, waits
  when told to slow down, and saves as it goes.

## 0.1.0

- First version: group mail by service and by alias, unsubscribe, move to
  Trash, SimpleLogin support, Proton Mail Bridge and Gmail presets.
