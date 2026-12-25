import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, onCloseBlocked, onProgress, RELEASES_URL } from "./lib/api";
import type {
  Account, Activity, AliasDetail, AliasSummary, DeleteOptions, HibpInfo, Mark, MessageRow, Pair, Progress, ServiceDetail,
  ServiceSummary, SlInstance, Stats, Target, UnsubscribeResult, UpdateInfo,
} from "./lib/types";
import { n, plural, recall, remember } from "./lib/format";
import { Sidebar } from "./components/Sidebar";
import { ListPane, type View } from "./components/ListPane";
import { AliasDetailView, ServiceDetailView, type Actions } from "./components/Detail";
import {
  AccountDialog, HibpDialog, ConfirmAliasDelete, ConfirmAliasOff, ConfirmQuit, ReadDialog, ResumeDialog, DescribeDialog, DescribeManyDialog, SettingsDialog, WhatsNewDialog, ConfirmDelete, ConfirmUnsubscribe, MergeDialog, RenameDialog, ResultsDialog, SimpleLoginDialog,
} from "./components/Dialogs";

/**
 * A task written down as plain data, so it can be kept while it waits and
 * offered again if the app closes before it is done. Everything that changes
 * mail or aliases in bulk is one of these.
 */
type Spec =
  | { do: "delete"; accountId: number | null; targets: Target[]; options: DeleteOptions; label: string; what: string }
  | { do: "unsubscribe"; accountId: number | null; targets: Target[]; alsoDelete: boolean; label: string }
  | { do: "aliasesOff"; accountId: number | null; targets: Target[]; alsoDelete: boolean; label: string }
  | {
      do: "describe"; accountId: number | null; targets: Target[]; label: string;
      style: "name" | "website" | "custom"; custom: string; onlyEmpty: boolean;
    }
  | { do: "deleteAliases"; accountId: number | null; emails: string[]; alsoDelete: boolean }
  /** `emails` of null means every address that still needs checking. */
  | { do: "breachCheck"; emails: string[] | null; force: boolean };

function specLabel(s: Spec): string {
  switch (s.do) {
    case "delete": return `Moving ${s.label} to Trash${s.what ? ` (${s.what})` : ""}`;
    case "unsubscribe": return `Unsubscribing from ${s.label}`;
    case "aliasesOff": return `Turning off aliases for ${s.label}`;
    case "describe": return `Describing aliases for ${s.label}`;
    case "deleteAliases": return s.emails.length === 1 ? `Deleting ${s.emails[0]}` : `Deleting ${plural(s.emails.length, "alias", "aliases")}`;
    case "breachCheck":
      // Kept short: it shares the sidebar with whatever else is running.
      return !s.emails ? "Breach check"
        : s.emails.length === 1 ? `Breach check: ${s.emails[0]}` : `Breach check: ${plural(s.emails.length, "address", "addresses")}`;
  }
}

/**
 * For the Trash move that follows a bulk unsubscribe or switch-off: a wide
 * sweep leaves services marked "keep" alone; one service chosen on its own is
 * a deliberate choice about that service.
 */
const sweep = (targets: Target[]): DeleteOptions => ({ spareKept: targets.length > 1 || targets.some((t) => !t.domain) });

/** Tasks that were still to do when the app last closed. Read once, at startup. */
function leftOver(): Spec[] {
  try {
    const list = JSON.parse(recall("queue") ?? "[]");
    const known = ["delete", "unsubscribe", "aliasesOff", "describe", "deleteAliases", "breachCheck"];
    return Array.isArray(list) ? list.filter((s) => s && known.includes(s.do)) : [];
  } catch {
    return [];
  }
}

/**
 * Tasks run one at a time, in order, within a lane. Mail work shares the main
 * lane. Checking addresses for breaches takes hours and touches no mail, so it
 * has a lane of its own and never holds up a move to Trash.
 */
type Lane = "main" | "background" | "aliases";
type Side = Exclude<Lane, "main">;
const SIDES: Side[] = ["aliases", "background"];
/**
 * Which lane a task belongs in. Work that only talks to an alias service
 * (switching aliases off, describing or deleting them) doesn't touch the
 * mailbox, so it doesn't wait behind a long move to Trash, and the other way
 * round. If it also moves mail, it stays with the mail work.
 */
const laneOf = (s: Spec): Lane =>
  s.do === "breachCheck" ? "background"
    : s.do === "describe" || ((s.do === "aliasesOff" || s.do === "deleteAliases") && !s.alsoDelete) ? "aliases"
      : "main";

/** A task waiting its turn or running. */
interface Job {
  id: number;
  label: string;
  lane: Lane;
  /** Set for tasks that can be picked up after a restart. */
  spec?: Spec;
  /** "scan" jobs are not queued twice. */
  kind?: string;
  /** Gets a way to rename itself as it goes, and its id for stop requests. */
  run: (say: (label: string) => void, taskId: number) => Promise<void>;
  finished: () => void;
  startedAt?: number;
  stopping?: boolean;
  /** Lets the queue move on without waiting for this task to return. */
  abandon?: () => void;
}

type Dialog =
  | { kind: "account"; account: Account | null }
  | { kind: "simplelogin" }
  | { kind: "delete"; targets: Target[]; label: string; bulk: boolean }
  | { kind: "read"; message: MessageRow }
  | { kind: "aliasDelete"; aliases: string[]; emails: number }
  | { kind: "resume" }
  | { kind: "hibp" }
  | { kind: "unsubscribe"; targets: Target[]; label: string; aliases: number }
  | { kind: "aliasOff"; targets: Target[]; label: string; aliases: number }
  | { kind: "results"; results: UnsubscribeResult[] }
  | { kind: "describe"; alias: string; current: string; suggestions: { label: string; value: string }[] }
  | { kind: "describeMany"; targets: Target[]; label: string; aliases: number }
  | { kind: "quit" }
  | { kind: "settings" }
  | { kind: "whatsnew" }
  | { kind: "rename"; service: string; current: string; fallback: string }
  | { kind: "merge"; items: { domain: string; name: string; messages: number }[] };

export default function App() {
  const [accounts, setAccounts] = useState<Account[] | null>(null);
  const [instances, setInstances] = useState<SlInstance[]>([]);
  const [accountId, setAccountId] = useState<number | null>(null);
  const [view, setView] = useState<View>("services");
  const [search, setSearch] = useState("");
  const [services, setServices] = useState<ServiceSummary[]>([]);
  const [aliases, setAliases] = useState<AliasSummary[]>([]);
  const [unused, setUnused] = useState<AliasSummary[]>([]);
  const [hibp, setHibp] = useState<HibpInfo | null>(null);
  const [jump, setJump] = useState<{ filter: "leaks"; n: number } | null>(null);
  const [stats, setStats] = useState<Stats | null>(null);
  const [activity, setActivity] = useState<Activity | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [serviceDetail, setServiceDetail] = useState<ServiceDetail | null>(null);
  const [aliasDetail, setAliasDetail] = useState<AliasDetail | null>(null);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [jobs, setJobs] = useState<{
    current: string | null; startedAt: number; stopping: boolean; waiting: { id: number; label: string }[];
    /** Tasks running in the other lanes, alongside the main one. */
    others: { lane: Side; label: string; stopping: boolean }[];
  }>({ current: null, startedAt: 0, stopping: false, waiting: [], others: [] });
  const side = useRef<Record<Side, { queue: Job[]; running: Job | null }>>({
    background: { queue: [], running: null }, aliases: { queue: [], running: null },
  });
  const [sideProgress, setSideProgress] = useState<Record<Side, Progress | null>>({ background: null, aliases: null });
  /** The running task and the waiting line of a lane, by name. */
  const slotOf = (lane: Lane) => (lane === "main" ? running.current : side.current[lane].running);
  const setSlot = (lane: Lane, job: Job | null) => {
    if (lane === "main") running.current = job; else side.current[lane].running = job;
  };
  const lineOf = (lane: Lane) => (lane === "main" ? queue.current : side.current[lane].queue);
  const setLine = (lane: Lane, list: Job[]) => {
    if (lane === "main") queue.current = list; else side.current[lane].queue = list;
  };
  const setLaneProgress = (lane: Lane, p: Progress | null) => {
    if (lane === "main") setProgress(p); else setSideProgress((prev) => ({ ...prev, [lane]: p }));
  };
  const [lastResults, setLastResults] = useState<UnsubscribeResult[] | null>(null);
  const queue = useRef<Job[]>([]);
  const running = useRef<Job | null>(null);
  const nextJobId = useRef(1);
  const busy = jobs.current;
  const dialogOpen = useRef(false);
  dialogOpen.current = dialog !== null;
  const [progress, setProgress] = useState<Progress | null>(null);
  const [toast, setToast] = useState<{ text: string; bad?: boolean; action?: { label: string; run: () => void } } | null>(null);
  const [version, setVersion] = useState(0);
  const [appVersion, setAppVersion] = useState("");
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [settings, setSettings] = useState<Record<string, string>>({});
  const toastTimer = useRef<number | undefined>(undefined);

  // A short history of what the app did, for bug reports. Never mail contents.
  const log = useRef<string[]>([]);
  const record = useCallback((line: string) => {
    log.current.push(`${new Date().toISOString().slice(11, 19)}  ${line}`);
    if (log.current.length > 400) log.current.splice(0, log.current.length - 400);
  }, []);

  const notify = useCallback((text: string, bad = false, action?: { label: string; run: () => void }) => {
    record(`${bad ? "ERROR" : "note"}: ${text}`);
    setToast({ text, bad, action });
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), bad ? 9000 : action ? 7000 : 4500);
  }, [record]);

  // Lists can be asked for several times in quick succession (typing in the
  // search box, a task finishing). Only the newest answer is shown.
  const loadSeq = useRef(0);
  const loadList = useCallback(async () => {
    const seq = ++loadSeq.current;
    const [list, byAlias, st, done, idle] = await Promise.all([
      api.listServices(accountId, search), api.listAliases(accountId, search), api.stats(accountId), api.activity(),
      api.listUnusedAliases(search),
    ]);
    // Breach status is a nicety: if it can't be read, the lists still load.
    const breachInfo = await api.hibpStatus().catch(() => null);
    if (seq !== loadSeq.current) return;
    if (breachInfo) setHibp(breachInfo);
    setActivity(done);
    setServices(list);
    setAliases(byAlias);
    setUnused(idle);
    setStats(st);
    setVersion((v) => v + 1);
  }, [accountId, search]);

  const loadSetup = useCallback(async () => {
    const [acc, sl] = await Promise.all([api.listAccounts(), api.slList()]);
    setAccounts(acc);
    setInstances(sl);
    return acc;
  }, []);

  useEffect(() => {
    let live = true;
    const attempt = (tries: number) => {
      loadSetup().catch((e) => {
        if (!live) return;
        if (tries > 0) window.setTimeout(() => attempt(tries - 1), 500);
        else { setAccounts([]); notify(`Couldn't open your data: ${errorText(e)}`, true); }
      });
    };
    attempt(3);
    return () => { live = false; };
  }, []);
  useEffect(() => {
    let last = "";
    return onProgress((p) => {
      // Breach checks report to their own line; everything else to the main one.
      // Each lane has its own line. Breach checks have a lane to themselves; the alias
      // service's counts go to the alias lane when that is what's running there.
      const aliasWork = ["switch", "describe", "aliasDelete"].includes(p.phase) && side.current.aliases.running;
      setLaneProgress(p.phase === "breaches" ? "background" : aliasWork ? "aliases" : "main", p);
      // Log folder changes and finished counts, not every tick.
      const line = p.phase === "folder" ? `folder ${p.done + 1}/${p.total}: ${p.folder}`
        : p.total > 0 && (p.done === 0 || p.done === p.total) ? `${p.phase} ${p.done}/${p.total} ${p.folder}` : "";
      if (line && line !== last) { last = line; record(line); }
    });
  }, [record]);

  // Look for a newer release once at launch. A failed check stays quiet.
  useEffect(() => {
    api.appVersion().then(setAppVersion).catch(() => {});
    api.getSettings().then(setSettings).catch(() => {});
    api.checkUpdate().then(setUpdate).catch(() => {});
  }, []);

  // Reload the lists when the mailbox or search changes (search is debounced).
  // A failed load is tried again a few times before it is reported, so a busy
  // moment never leaves the window empty.
  useEffect(() => {
    let live = true;
    let timer = 0;
    const attempt = (tries: number) => {
      loadList().catch((e) => {
        if (!live) return;
        if (tries > 0) timer = window.setTimeout(() => attempt(tries - 1), 500);
        else notify(`Couldn't load your mail list: ${errorText(e)}`, true);
      });
    };
    timer = window.setTimeout(() => attempt(3), search ? 180 : 0);
    return () => { live = false; window.clearTimeout(timer); };
  }, [loadList]);

  // What the list currently shows, in order (reported by the list pane), and
  // where the open item last sat in it.
  const visible = useRef<string[]>([]);
  const lastIndex = useRef(-1);
  const notePosition = (key: string | null) => {
    const at = key ? visible.current.indexOf(key) : -1;
    if (at >= 0) lastIndex.current = at;
  };

  // Keep the detail pane in step with the list.
  useEffect(() => {
    let live = true;
    const gone = () => { if (live) { setServiceDetail(null); setAliasDetail(null); setSelected(null); } };
    // The open item has no mail left (it was just moved to Trash): open
    // whatever now sits in its place, so the clean-up carries on without a click.
    const emptied = () => {
      if (!live) return;
      const keys = visible.current.filter((k) => k !== selected);
      const next = lastIndex.current < 0 ? undefined : keys[Math.min(lastIndex.current, keys.length - 1)];
      if (next) setSelected(next); else gone();
    };
    if (!selected) { setServiceDetail(null); setAliasDetail(null); return; }
    notePosition(selected);
    if (view === "services") {
      api.serviceDetail(accountId, selected)
        .then((d) => { if (live) { if (d.aliases.length) setServiceDetail(d); else emptied(); } }).catch(gone);
    } else {
      // An alias with no mail still has a page while the list shows it (the "No mail" view).
      api.aliasDetail(accountId, selected)
        .then((d) => {
          if (!live) return;
          const listed = d.slEnabled !== null && visible.current.includes(selected);
          if (d.services.length || listed) setAliasDetail(d); else emptied();
        }).catch(gone);
    }
    return () => { live = false; };
  }, [selected, view, accountId, version]);

  const switchView = (v: View) => {
    if (v === view) return;
    setView(v);
    setSelected(null);
    setChecked(new Set());
  };

  // Tasks left from last time stay on record until the user decides about them.
  const leftover = useRef<Spec[]>(leftOver());
  const publishJobs = useCallback(() => {
    const sides = SIDES.map((lane) => ({ lane, ...side.current[lane] }));
    const all = [running.current, ...queue.current, ...sides.flatMap((s) => [s.running, ...s.queue])];
    const live = all.flatMap((j) => (j?.spec ? [j.spec] : []));
    remember("queue", JSON.stringify([...leftover.current, ...live]));
    setJobs({
      current: running.current?.label ?? null,
      startedAt: running.current?.startedAt ?? 0,
      stopping: !!running.current?.stopping,
      waiting: [...queue.current, ...sides.flatMap((s) => s.queue)].map((j) => ({ id: j.id, label: j.label })),
      others: sides.flatMap((s) => (s.running ? [{ lane: s.lane, label: s.running.label, stopping: !!s.running.stopping }] : [])),
    });
    api.setPending(all.filter(Boolean).length).catch(() => {});
  }, []);

  // Always points at the newest loadList, so a finishing task refreshes what is on screen now.
  const reload = useRef(loadList);
  reload.current = loadList;

  const pump = useCallback(async (lane: Lane = "main") => {
    if (slotOf(lane)) return;
    const job = lineOf(lane).shift();
    if (!job) return publishJobs();
    setSlot(lane, job);
    job.startedAt = Date.now();
    record(`START ${job.label}`);
    setLaneProgress(lane, null);
    publishJobs();
    const abandoned = new Promise<void>((resolve) => { job.abandon = resolve; });
    const ran = job
      .run((label) => { if (slotOf(lane) === job) { job.label = label; publishJobs(); } }, job.id)
      .catch((e) => {
        if (errorText(e) === "Stopped.") notify("Stopped. What was already done stays done.");
        else notify(errorText(e), true);
      });
    // Normally we wait for the task. If it was told to stop and still hasn't
    // come back, `abandoned` lets the queue carry on without it.
    await Promise.race([ran, abandoned]);
    record(`END ${job.label} after ${Math.round((Date.now() - (job.startedAt ?? Date.now())) / 1000)}s${job.stopping ? " (stopped)" : ""}`);
    setSlot(lane, null);
    setLaneProgress(lane, null);
    job.finished();
    await reload.current().catch(() => {});
    publishJobs();
    pump(lane);
  }, [publishJobs, notify, record]);

  /** Stops the task in progress. If it doesn't come back promptly, the next task starts anyway. */
  const stopRunning = (lane: Lane = "main") => {
    const job = slotOf(lane);
    if (!job || job.stopping) return;
    job.stopping = true;
    publishJobs();
    api.cancelTask(job.id).catch(() => {});
    window.setTimeout(() => {
      if (slotOf(lane) !== job) return;
      job.abandon?.();
      notify("That task was slow to stop, so the next one has started. The stuck one gives up by itself within two minutes.");
    }, 6000);
  };

  /**
   * Adds a task to the queue. It starts at once if nothing is running, otherwise
   * it waits its turn, so more work can be lined up while the first is underway.
   * The promise resolves when the task has finished or was cancelled.
   */
  const work = (
    label: string, task: (say: (label: string) => void, taskId: number) => Promise<void>, kind?: string, spec?: Spec,
  ) =>
    new Promise<void>((finished) => {
      const lane: Lane = spec ? laneOf(spec) : "main";
      const active = slotOf(lane);
      const all = [...lineOf(lane), ...(active ? [active] : [])];
      if (kind && all.some((j) => j.kind === kind)) return finished();
      lineOf(lane).push({ id: nextJobId.current++, label, lane, kind, spec, run: task, finished });
      publishJobs();
      pump(lane);
    });

  const cancelWaiting = (id: number | null) => {
    const lanes: Lane[] = ["main", ...SIDES];
    const drop = lanes.flatMap(lineOf).filter((j) => id === null || j.id === id);
    lanes.forEach((lane) => setLine(lane, lineOf(lane).filter((j) => !drop.includes(j))));
    drop.forEach((j) => j.finished());
    publishJobs();
  };

  // Automatic scans: once when the app opens, and then on a timer if chosen.
  const autoScan = settings.auto_scan ?? "off";
  const launchScanDone = useRef(false);
  const accountsRef = useRef<Account[]>([]);
  accountsRef.current = accounts ?? [];
  const syncRef = useRef<(list: Account[]) => void>(() => {});
  useEffect(() => {
    if (autoScan === "off" || !accounts?.length) return;
    if (!launchScanDone.current) {
      launchScanDone.current = true;
      syncRef.current(accounts);
    }
    const minutes = Number(autoScan);
    if (!minutes) return;
    const timer = window.setInterval(() => syncRef.current(accountsRef.current), minutes * 60000);
    return () => window.clearInterval(timer);
  }, [autoScan, accounts?.length]);

  // Tasks left over from last time: ask once the mailboxes are loaded.
  const askedResume = useRef(false);
  useEffect(() => {
    if (askedResume.current || !accounts?.length || !leftover.current.length) return;
    askedResume.current = true;
    setDialog({ kind: "resume" });
  }, [accounts?.length]);
  const settleLeftover = (resume: boolean) => {
    const list = leftover.current;
    leftover.current = [];
    setDialog(null);
    if (resume) list.forEach((s) => runSpec(s));
    else publishJobs();
  };

  // The public breach list changes as breaches are added. Once it has been
  // downloaded, bring it up to date about once a week, quietly.
  const catalogChecked = useRef(false);
  useEffect(() => {
    if (!hibp || catalogChecked.current) return;
    catalogChecked.current = true;
    const week = 7 * 86400;
    if (hibp.catalog > 0 && (hibp.catalogAt ?? 0) < Date.now() / 1000 - week) {
      api.hibpRefresh().then(() => reload.current()).catch(() => {});
    }
  }, [hibp]);

  // Closing the app with work unfinished: the shell holds the window and we ask.
  useEffect(() => onCloseBlocked(() => setDialog({ kind: "quit" })), []);

  /** Quick local changes (marks, names, merges): no status line, just refresh. */
  const organise = async (task: () => Promise<void>, done?: string) => {
    try {
      await task();
      if (done) notify(done);
    } catch (e) {
      notify(errorText(e), true);
    }
    await loadList().catch(() => {});
  };

  const sync = (list: Account[], fromScratch = false) =>
    work(fromScratch ? "Rescanning from scratch" : "Checking for new mail", async (say, taskId) => {
      let added = 0;
      let leaks = 0;
      const skipped: string[] = [];
      for (const a of list) {
        say(fromScratch ? `Rescanning ${a.name} from scratch` : `Scanning ${a.name}`);
        const result = await api.syncAccount(a.id, taskId, fromScratch);
        added += result.added;
        leaks += result.leaks ?? 0;
        skipped.push(...result.skipped);
      }
      await loadSetup();
      const found = added ? `Found ${plural(added, "new email")}.` : "You're up to date.";
      const left = skipped.length
        ? ` Left out ${plural(skipped.length, "folder")} the mail server wouldn't open: ${skipped.join(", ")}.` : "";
      if (leaks > 0) {
        // The reason to look now: an alias that someone new has started writing to.
        notify(`${found} ${plural(leaks, "alias", "aliases")} picked up a new sender.${left}`, false, {
          label: "Show",
          run: () => {
            setView("aliases");
            setSelected(null);
            setChecked(new Set());
            setJump({ filter: "leaks", n: Date.now() });
          },
        });
      } else {
        notify(found + left);
      }
    }, fromScratch ? undefined : "scan");

  syncRef.current = (list) => { if (list.length) sync(list); };

  /** Does what a written-down task says. `say` renames the task as it moves between steps. */
  const perform = async (s: Spec, say: (label: string) => void, taskId: number) => {
    switch (s.do) {
      case "delete": {
        const moved = await api.deleteMail(s.accountId, s.targets, [], taskId, s.options);
        notify(`Moved ${plural(moved, "email")} from ${s.label} to Trash.`);
        return;
      }
      case "unsubscribe": {
        const results = await api.unsubscribe(s.accountId, s.targets, taskId);
        if (s.alsoDelete) {
          say(`Moving ${s.label} to Trash`);
          await api.deleteMail(s.accountId, s.targets, [], taskId, sweep(s.targets));
        }
        setLastResults(results);
        const ok = results.filter((r) => r.status === "done" || r.status === "sent").length;
        const manual = results.filter((r) => r.status === "open").length;
        // Show the full results unless the user is in the middle of another dialog.
        if (dialogOpen.current) {
          notify(`Unsubscribed ${ok} of ${results.length} for ${s.label}.`
            + (manual ? ` ${plural(manual, "sender")} need your browser: see "Last unsubscribe results".` : ""));
        } else {
          setDialog({ kind: "results", results });
        }
        return;
      }
      case "aliasesOff": {
        const r = await api.slSetAliases(s.accountId, s.targets, false, taskId);
        if (s.alsoDelete && !r.stopped) {
          say(`Moving ${s.label} to Trash`);
          await api.deleteMail(s.accountId, s.targets, [], taskId, sweep(s.targets));
        }
        if (r.stopped) {
          notify(`Turned off ${plural(r.changed, "alias", "aliases")}, ${r.remaining} still on. ${r.stopped}`
            + (s.alsoDelete ? " Nothing was moved to Trash." : ""), true);
        } else {
          notify(`Turned off ${plural(r.changed, "alias", "aliases")}. ${r.changed === 1 ? "It" : "They"} won't receive mail.`);
        }
        return;
      }
      case "describe": {
        const r = await api.slDescribeAliases(s.accountId, s.targets, s.style, s.custom, s.onlyEmpty, taskId);
        const kept = r.already ? ` ${plural(r.already, "alias", "aliases")} left as ${r.already === 1 ? "it was" : "they were"}.` : "";
        if (r.stopped) notify(`Described ${plural(r.changed, "alias", "aliases")}, ${r.remaining} still to do. ${r.stopped}`, true);
        else notify(`Described ${plural(r.changed, "alias", "aliases")}.${kept}`);
        return;
      }
      case "breachCheck": {
        const r = await api.hibpCheck(s.emails, s.force, taskId);
        const found = r.breached ? `${n(r.breached)} ${r.breached === 1 ? "was" : "were"} found in a breach.` : "None found in a breach.";
        if (r.stopped) {
          notify(`Checked ${plural(r.checked, "address", "addresses")}, ${n(r.remaining)} still to check. ${r.stopped}`
            + (r.breached ? ` ${found}` : ""), r.stopped !== "You stopped it.");
        } else if (r.checked === 0) {
          notify("Those addresses were already checked in the last week.");
        } else {
          notify(`Checked ${plural(r.checked, "address", "addresses")}. ${found}`);
        }
        return;
      }
      case "deleteAliases": {
        // Mail first: if that fails, the aliases are still there and nothing is half done.
        if (s.alsoDelete) {
          say("Moving their mail to Trash");
          await api.deleteMail(s.accountId, s.emails.map((alias) => ({ alias })), [], taskId);
          say(specLabel(s));
        }
        const r = await api.slDeleteAliases(s.emails, taskId);
        if (r.stopped) notify(`Deleted ${plural(r.changed, "alias", "aliases")}, ${r.remaining} still there. ${r.stopped}`, true);
        else notify(r.changed === 1 ? `Deleted ${s.emails[0]}.` : `Deleted ${plural(r.changed, "alias", "aliases")}.`);
        return;
      }
    }
  };

  /** Queues a written-down task. */
  const runSpec = (s: Spec) => {
    setChecked(new Set());
    // Asking for the full breach check twice would only queue the same work again.
    const once = s.do === "breachCheck" && !s.emails ? "breaches-all" : undefined;
    // Switching aliases off shows at once; the task then makes it so, one alias at a time.
    if (s.do === "aliasesOff") showAliasState(s.targets, false);
    return work(specLabel(s), (say, taskId) => perform(s, say, taskId), once, s);
  };

  /**
   * Shows aliases as on or off straight away, before the alias service has
   * answered. The lists are read again when the work is done, which confirms
   * it or puts back what really is.
   */
  const showAliasState = (targets: Target[], enabled: boolean) => {
    const hit = (alias: string, domain?: string) =>
      targets.some((t) => (!t.alias || t.alias === alias) && (!t.domain || t.domain === domain));
    // In the alias lists only the alias is known, so only whole-alias targets apply there.
    const whole = (a: AliasSummary) => (a.slEnabled !== null && targets.some((t) => !t.domain && t.alias === a.alias) ? { ...a, slEnabled: enabled } : a);
    setAliases((list) => list.map(whole));
    setUnused((list) => list.map(whole));
    const pair = (x: Pair) => (x.slEnabled !== null && hit(x.alias, x.domain) ? { ...x, slEnabled: enabled } : x);
    setServiceDetail((d) => d && { ...d, aliases: d.aliases.map(pair) });
    setAliasDetail((d) => d && {
      ...d, services: d.services.map(pair),
      slEnabled: d.slEnabled !== null && targets.some((t) => t.alias === d.alias && (!t.domain || d.services.length === 1)) ? enabled : d.slEnabled,
    });
    if (!enabled) setServices((list) => list.map((s) => (targets.some((t) => !t.alias && t.domain === s.domain) ? { ...s, aliasesOn: 0 } : s)));
  };

  /** One alias, on or off: a single quick request, so it doesn't wait in line behind long tasks. */
  const toggleAlias = async (alias: string, enable: boolean) => {
    showAliasState([{ alias }], enable);
    record(`${enable ? "turn on" : "turn off"} ${alias}`);
    try {
      const state = await api.slSetAlias(alias, enable);
      notify(state ? `${alias} is on again.` : `${alias} is off. It won't receive mail.`);
    } catch (e) {
      notify(errorText(e), true);
    }
    await loadList().catch(() => {});
  };

  /** Blocks or unblocks one sender: also a single quick request, shown at once. */
  const blockSender = async (pair: Pair, block: boolean) => {
    const flip = (x: Pair) => (x.domain === pair.domain && x.alias === pair.alias ? { ...x, senderBlocked: block } : x);
    setServiceDetail((d) => d && { ...d, aliases: d.aliases.map(flip) });
    setAliasDetail((d) => d && { ...d, services: d.services.map(flip) });
    record(`${block ? "block" : "unblock"} ${pair.domain} on ${pair.alias}`);
    try {
      await api.slBlockSender(pair.domain, pair.alias, block);
      const everywhere = pair.aliasService === "addy";
      notify(block
        ? everywhere
          ? `${pair.name} is blocked on all your addy.io aliases.`
          : `${pair.name} is blocked on ${pair.alias}. The alias still works for other senders.`
        : everywhere
          ? `${pair.name} is off your addy.io blocklist.`
          : `${pair.name} can write to ${pair.alias} again.`);
    } catch (e) {
      notify(errorText(e), true);
    }
    await loadList().catch(() => {});
  };

  const refreshAliases = (id: number) =>
    work("Reading your aliases", async (_say, taskId) => {
      try {
        const count = await api.slSync(id, taskId);
        notify(`Found ${plural(count, "alias", "aliases")}.`);
      } finally {
        setInstances(await api.slList());
      }
    });

  const checkForUpdate = async () => {
    try {
      const found = await api.checkUpdate();
      setUpdate(found);
      if (!found) notify(`You have the latest version (${appVersion}).`);
    } catch (e) {
      notify(errorText(e), true);
    }
  };

  const changeSetting = async (key: string, value: string) => {
    setSettings((prev) => ({ ...prev, [key]: value }));
    try {
      await api.setSetting(key, value);
      // A different update channel may have a different newest version.
      if (key === "update_channel") setUpdate(await api.checkUpdate().catch(() => null));
    } catch (e) {
      notify(errorText(e), true);
    }
  };

  const copyText = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Older webviews: copy through a hidden text box instead.
      const box = document.createElement("textarea");
      box.value = text;
      document.body.appendChild(box);
      box.select();
      const ok = document.execCommand("copy");
      box.remove();
      return ok;
    }
  };

  const exportList = async () => {
    try {
      const path = await api.exportCsv(accountId);
      const name = path.split(/[\\/]/).pop() ?? path;
      notify(`Saved "${name}" to your Downloads folder.`, false, {
        label: "Show", run: () => { api.showExport(path).catch((e) => notify(errorText(e), true)); },
      });
    } catch (e) {
      notify(errorText(e), true);
    }
  };

  const copyLog = () => {
    const text = [
      `AliasSweep ${appVersion} (${settings.update_channel === "beta" ? "beta" : "finished"} versions)`,
      navigator.userAgent,
      `${accounts?.length ?? 0} mailboxes, ${instances.length} alias services, ${stats?.messages ?? 0} emails indexed`,
      busy ? `Running now: ${busy}` : "Nothing running",
      "",
      ...log.current,
    ].join("\n");
    return copyText(text);
  };

  /** For when the list looks wrong: stop everything, forget what was read, read it all again. */
  const resetAndRescan = () => {
    setDialog(null);
    setSelected(null);
    cancelWaiting(null);
    stopRunning();
    if (accounts?.length) sync(accounts, true);
  };

  const installUpdate = () => {
    if (!update) return;
    const version = update.version;
    work(`Downloading version ${version}`, async () => {
      try {
        await api.installUpdate(); // the app restarts itself when this succeeds
      } catch (e) {
        notify(`${errorText(e)} Opening the download page instead.`, true);
        api.openUrl(RELEASES_URL).catch(() => {});
      }
    }, "update");
  };

  /** After the open item is marked, open the one that followed it, so cleaning up is one click per item. */
  const moveOn = (marked: string[]) => {
    if (!selected || !marked.includes(selected)) return;
    const keys = visible.current;
    const at = keys.indexOf(selected);
    const next = keys.slice(at + 1).find((k) => !marked.includes(k))
      ?? keys.slice(0, Math.max(at, 0)).reverse().find((k) => !marked.includes(k));
    setSelected(next ?? null);
  };

  /** Marks, says so, and offers to take it back: a mark moves things out of sight, so a slip should be one click to fix. */
  const applyMark = async (what: "service" | "alias", list: string[], mark: Mark) => {
    const set = (m: Mark) => (what === "alias" ? api.setAliasMark(list, m ? "done" : null) : api.setMark(list, m));
    const was = selected;
    try {
      await set(mark);
      setChecked(new Set());
      if (mark) {
        moveOn(list);
        const name = list.length > 1
          ? plural(list.length, what, what === "alias" ? "aliases" : "services")
          : what === "alias" ? list[0] : services.find((s) => s.domain === list[0])?.name ?? list[0];
        notify(`${name} ${mark === "keep" ? "kept" : "marked done"}.`, false, {
          label: "Undo",
          run: () => organise(async () => {
            await set(null);
            if (was && list.includes(was)) setSelected(was);
          }),
        });
      }
    } catch (e) {
      notify(errorText(e), true);
    }
    await loadList().catch(() => {});
  };

  const markAliases = (list: string[], mark: "done" | null) => applyMark("alias", list, mark);
  const markServices = (list: string[], mark: Mark) => applyMark("service", list, mark);

  const isServices = view === "services";
  const checkedTargets = (): Target[] => [...checked].map((k) => (isServices ? { domain: k } : { alias: k }));
  const checkedServices = services.filter((s) => checked.has(s.domain));
  const checkedAliases = [...aliases, ...unused].filter((a) => checked.has(a.alias));
  const checkedEmails = (isServices ? checkedServices : checkedAliases).reduce((t, x) => t + x.messages, 0);
  const deletableAliases = isServices ? [] : checkedAliases.filter((a) => a.slEnabled !== null);
  const checkedLabel = plural(checked.size, isServices ? "service" : "alias", isServices ? "services" : "aliases");

  if (accounts === null) return <div className="app" />;

  const first = accounts.length === 0;
  const actions: Actions = {
    disabled: false, accountId, version,
    onUnsubscribe: (targets, label, pairs) => setDialog({ kind: "unsubscribe", targets, label, aliases: pairs }),
    onDelete: (targets, label) => setDialog({ kind: "delete", targets, label, bulk: false }),
    onRead: (message) => setDialog({ kind: "read", message }),
    onDeleteAliases: (list, emails) => setDialog({ kind: "aliasDelete", aliases: list, emails }),
    canCheckBreaches: !!hibp?.hasKey,
    onCheckBreaches: (list) => { runSpec({ do: "breachCheck", emails: list, force: true }); },
    onDismissLeaks: (alias) => { organise(() => api.dismissLeaks([alias])); },
    onDeleteMessage: (id) => work("Moving 1 email to Trash", async (_say, taskId) => {
      await api.deleteMail(accountId, [], [id], taskId);
      notify("Moved 1 email to Trash.");
    }),
    onToggleAlias: toggleAlias,
    onAliasesOff: (targets, label, count) => setDialog({ kind: "aliasOff", targets, label, aliases: count }),
    onBlockSender: blockSender,
    onDescribe: (alias, current, from) => setDialog({
      kind: "describe", alias, current: current ?? "",
      suggestions: from ? [
        { label: "Service name", value: from.name },
        { label: "Website", value: from.domain.slice(from.domain.lastIndexOf("@") + 1) },
      ] : [],
    }),
    onDescribeMany: (targets, label, count) => setDialog({ kind: "describeMany", targets, label, aliases: count }),
    onCopy: async (text) => notify((await copyText(text)) ? `Copied ${text}` : "Couldn't copy to the clipboard.", false),
  };

  return (
    <div className="app">
      <Sidebar accounts={accounts} instances={instances} selected={accountId} busy={busy} progress={progress}
        startedAt={jobs.startedAt} stopping={jobs.stopping} onStop={() => stopRunning("main")}
        others={jobs.others.map((o) => ({ ...o, progress: sideProgress[o.lane] }))}
        onStopOther={(lane) => stopRunning(lane)}
        waiting={jobs.waiting} onCancelWaiting={cancelWaiting} onSettings={() => setDialog({ kind: "settings" })}
        scanQueued={!!busy && (busy.startsWith("Scanning") || busy === "Checking for new mail")}
        hasResults={!!lastResults} onShowResults={() => lastResults && setDialog({ kind: "results", results: lastResults })}
        onSelect={(id) => { setAccountId(id); setSelected(null); setChecked(new Set()); }}
        onEditAccount={(account) => setDialog({ kind: "account", account })}
        onSimpleLogin={() => setDialog({ kind: "simplelogin" })}
        hibp={hibp} onHibp={() => setDialog({ kind: "hibp" })}
        onSync={() => sync(accountId ? accounts.filter((a) => a.id === accountId) : accounts)}
        hideStats={settings.hide_stats === "1"} onWhatsNew={() => setDialog({ kind: "whatsnew" })}
        version={appVersion} activity={activity} update={update} onCheckUpdate={checkForUpdate} onInstallUpdate={installUpdate} />

      {first ? (
        <main className="welcome">
          <div className="welcome-card">
            <h1>See who writes to every alias, then clear them out.</h1>
            <p>
              AliasSweep reads your mailbox over IMAP, groups mail by the service that sent it, and shows each alias
              that service knows you by. Unsubscribe and move mail to Trash for one alias, one service, or hundreds at once.
            </p>
            <button className="btn btn-primary btn-large" onClick={() => setDialog({ kind: "account", account: null })}>
              Add a mailbox
            </button>
            <p className="welcome-note">Works with Proton Mail Bridge, Gmail and any IMAP mailbox. Nothing leaves this computer.</p>
          </div>
        </main>
      ) : (
        <>
          <ListPane view={view} onView={switchView} services={services} aliases={aliases} stats={stats}
            unused={unused} linked={instances.length > 0} checkedEmails={checkedEmails}
            jump={jump} canCheckBreaches={!!hibp?.hasKey}
            onCheckBreachesChecked={() => runSpec({ do: "breachCheck", emails: checkedAliases.map((a) => a.alias), force: true })}
            deletable={deletableAliases.length}
            onDeleteAliasesChecked={() => setDialog({
              kind: "aliasDelete", aliases: deletableAliases.map((a) => a.alias),
              emails: deletableAliases.reduce((t, a) => t + a.messages, 0),
            })}
            search={search} selected={selected} checked={checked}
            onSearch={setSearch} onSelect={setSelected}
            onCheck={(keys, on) => setChecked((prev) => {
              const next = new Set(prev);
              keys.forEach((k) => (on ? next.add(k) : next.delete(k)));
              return next;
            })}
            onUnsubscribeChecked={() => setDialog({
              kind: "unsubscribe", targets: checkedTargets(), label: checkedLabel,
              aliases: isServices
                ? checkedServices.reduce((t, s) => t + s.aliases, 0)
                : checkedAliases.reduce((t, a) => t + a.services, 0),
            })}
            onDeleteChecked={() => setDialog({ kind: "delete", targets: checkedTargets(), label: checkedLabel, bulk: true })}
            aliasesOn={isServices
              ? checkedServices.reduce((t, s) => t + s.aliasesOn, 0)
              : checkedAliases.filter((a) => a.slEnabled === true).length}
            onAliasesOffChecked={() => setDialog({
              kind: "aliasOff", targets: checkedTargets(), label: checkedLabel,
              aliases: isServices
                ? checkedServices.reduce((t, s) => t + s.aliasesOn, 0)
                : checkedAliases.filter((a) => a.slEnabled === true).length,
            })}
            describable={isServices
              ? checkedServices.reduce((t, s) => t + s.aliasesOn, 0)
              : checkedAliases.filter((a) => a.slEnabled !== null).length}
            onDescribeChecked={() => setDialog({
              kind: "describeMany", targets: checkedTargets(), label: checkedLabel,
              aliases: isServices
                ? checkedServices.reduce((t, s) => t + s.aliasesOn, 0)
                : checkedAliases.filter((a) => a.slEnabled !== null).length,
            })}
            onVisible={(keys) => { visible.current = keys; notePosition(selected); }}
            onMarkChecked={(mark) => (isServices ? markServices([...checked], mark) : markAliases([...checked], mark ? "done" : null))}
            onMergeChecked={() => setDialog({
              kind: "merge", items: checkedServices.map((s) => ({ domain: s.domain, name: s.name, messages: s.messages })),
            })} />

          <main className="detail-pane">
            {isServices && serviceDetail ? (
              <ServiceDetailView detail={serviceDetail} {...actions}
                onMark={(mark) => markServices([serviceDetail.domain], mark)}
                onRename={() => setDialog({
                  kind: "rename", service: serviceDetail.domain,
                  current: serviceDetail.customName ? serviceDetail.name : "",
                  fallback: serviceDetail.customName ? serviceDetail.domain : serviceDetail.name,
                })}
                onSeparate={(source) => organise(() => api.separateService(source), `${source} is its own service again.`)}
                onSplit={(on) => {
                  const d = serviceDetail.domain;
                  const domain = d.includes("@") ? d.slice(d.lastIndexOf("@") + 1) : d;
                  setSelected(null);
                  organise(() => api.splitDomain(domain, on),
                    on ? `Each sender on ${domain} is now its own service.` : `${domain} is one service again.`);
                }} />
            ) : !isServices && aliasDetail ? (
              <AliasDetailView detail={aliasDetail} {...actions} onMark={(mark) => markAliases([aliasDetail.alias], mark)} />
            ) : (
              <div className="placeholder">
                {stats && stats.messages === 0 ? (
                  <>
                    <h2>Nothing scanned yet</h2>
                    <p>Check for new mail to read your mailbox. Only message headers are read, so even large mailboxes go quickly.</p>
                    <button className="btn btn-primary" onClick={() => sync(accounts)}>Check for new mail</button>
                  </>
                ) : isServices ? (
                  <>
                    <h2>Choose a service</h2>
                    <p>You'll see every alias it writes to, with unsubscribe and Trash for each one.</p>
                    <p className="placeholder-tip">The up and down arrow keys move through the list.</p>
                  </>
                ) : (
                  <>
                    <h2>Choose an alias</h2>
                    <p>You'll see every service that writes to it. An alias with several services was probably shared or leaked.</p>
                    <p className="placeholder-tip">The up and down arrow keys move through the list.</p>
                  </>
                )}
              </div>
            )}
          </main>
        </>
      )}

      {dialog?.kind === "account" && (
        <AccountDialog account={dialog.account} onClose={() => setDialog(null)}
          onRescan={(account) => { setDialog(null); setSelected(null); sync([account], true); }}
          onRemoved={async () => { setDialog(null); setAccountId(null); await loadSetup(); await loadList(); }}
          onSaved={async (id, isNew) => {
            setDialog(null);
            const list = await loadSetup();
            if (isNew) sync(list.filter((a) => a.id === id));
          }} />
      )}
      {dialog?.kind === "simplelogin" && (
        <SimpleLoginDialog instances={instances} onClose={() => setDialog(null)}
          onChanged={async () => setInstances(await api.slList())} onRefresh={refreshAliases} />
      )}
      {dialog?.kind === "delete" && (
        <ConfirmDelete label={dialog.label} accountId={accountId} targets={dialog.targets}
          // A wide sweep (a selection, or a whole alias) leaves kept services alone unless told otherwise.
          // Opening a service and choosing Trash there is a deliberate choice about that service.
          spareDefault={dialog.bulk || dialog.targets.some((t) => !t.domain)}
          onClose={() => setDialog(null)}
          onConfirm={(options, what) => {
            const { targets, label } = dialog;
            setDialog(null);
            runSpec({ do: "delete", accountId, targets, options, label, what });
          }} />
      )}
      {dialog?.kind === "read" && (
        <ReadDialog message={dialog.message} onClose={() => setDialog(null)}
          onDelete={() => { const id = dialog.message.id; setDialog(null); actions.onDeleteMessage(id); }} />
      )}
      {dialog?.kind === "aliasDelete" && (
        <ConfirmAliasDelete aliases={dialog.aliases} emails={dialog.emails} onClose={() => setDialog(null)}
          onConfirm={(alsoDelete) => {
            const emails = dialog.aliases;
            setDialog(null);
            runSpec({ do: "deleteAliases", accountId, emails, alsoDelete });
          }} />
      )}
      {dialog?.kind === "hibp" && hibp && (
        <HibpDialog info={hibp} onClose={() => setDialog(null)}
          onChanged={async () => { await loadList(); }}
          onCheck={() => { setDialog(null); runSpec({ do: "breachCheck", emails: null, force: false }); }}
          onOpen={(url) => { api.openUrl(url).catch(() => {}); }} />
      )}
      {dialog?.kind === "resume" && (
        <ResumeDialog tasks={leftover.current.map(specLabel)}
          onResume={() => settleLeftover(true)} onDiscard={() => settleLeftover(false)} />
      )}
      {dialog?.kind === "unsubscribe" && (
        <ConfirmUnsubscribe label={dialog.label} aliases={dialog.aliases} onClose={() => setDialog(null)}
          onConfirm={(alsoDelete) => {
            const { targets, label } = dialog;
            setDialog(null);
            runSpec({ do: "unsubscribe", accountId, targets, alsoDelete, label });
          }} />
      )}
      {dialog?.kind === "aliasOff" && (
        <ConfirmAliasOff label={dialog.label} aliases={dialog.aliases} onClose={() => setDialog(null)}
          onConfirm={(alsoDelete) => {
            const { targets, label } = dialog;
            setDialog(null);
            runSpec({ do: "aliasesOff", accountId, targets, alsoDelete, label });
          }} />
      )}
      {dialog?.kind === "results" && <ResultsDialog results={dialog.results} onClose={() => setDialog(null)} />}
      {dialog?.kind === "describe" && (
        <DescribeDialog alias={dialog.alias} current={dialog.current} suggestions={dialog.suggestions}
          onClose={() => setDialog(null)}
          onSave={(note) => {
            const alias = dialog.alias;
            setDialog(null);
            organise(() => api.slSetNote(alias, note), note.trim() ? `Description saved on ${alias}.` : `Description removed from ${alias}.`);
          }} />
      )}
      {dialog?.kind === "describeMany" && (
        <DescribeManyDialog label={dialog.label} aliases={dialog.aliases} onClose={() => setDialog(null)}
          onRun={(style, custom, onlyEmpty) => {
            const { targets, label } = dialog;
            setDialog(null);
            runSpec({ do: "describe", accountId, targets, label, style, custom, onlyEmpty });
          }} />
      )}
      {dialog?.kind === "quit" && (
        <ConfirmQuit tasks={jobs.waiting.length + (busy ? 1 : 0) + jobs.others.length} onClose={() => setDialog(null)} onQuit={() => api.quit()} />
      )}
      {dialog?.kind === "settings" && (
        <SettingsDialog settings={settings} version={appVersion} onClose={() => setDialog(null)} onChange={changeSetting}
          onReset={resetAndRescan} onCopyLog={copyLog} onExport={exportList} />
      )}
      {dialog?.kind === "whatsnew" && update && (
        <WhatsNewDialog version={update.version} notes={update.notes} onClose={() => setDialog(null)}
          onInstall={() => { setDialog(null); installUpdate(); }} />
      )}
      {dialog?.kind === "rename" && (
        <RenameDialog current={dialog.current} fallback={dialog.fallback} onClose={() => setDialog(null)}
          onSave={(name) => { const s = dialog.service; setDialog(null); organise(() => api.renameService(s, name)); }} />
      )}
      {dialog?.kind === "merge" && (
        <MergeDialog items={dialog.items} onClose={() => setDialog(null)}
          onMerge={(target, name) => {
            const sources = dialog.items.map((i) => i.domain);
            setDialog(null);
            setChecked(new Set());
            setSelected(target);
            organise(() => api.mergeServices(sources, target, name.trim() || null),
              `Merged ${plural(sources.length, "service")} into ${name.trim() || target}.`);
          }} />
      )}

      {toast && (
        <div className={`toast ${toast.bad ? "toast-bad" : ""}`} role="status">
          <span>{toast.text}</span>
          {toast.action && (
            <button className="toast-action" onClick={() => { const run = toast.action!.run; setToast(null); run(); }}>
              {toast.action.label}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
