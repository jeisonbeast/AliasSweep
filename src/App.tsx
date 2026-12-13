import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, onProgress, RELEASES_URL } from "./lib/api";
import type {
  Account, Activity, AliasDetail, AliasSummary, Mark, Pair, Progress, ServiceDetail, ServiceSummary,
  SlInstance, Stats, Target, UnsubscribeResult, UpdateInfo,
} from "./lib/types";
import { plural } from "./lib/format";
import { Sidebar } from "./components/Sidebar";
import { ListPane, type View } from "./components/ListPane";
import { AliasDetailView, ServiceDetailView, type Actions } from "./components/Detail";
import {
  AccountDialog, ConfirmAliasOff, ConfirmDelete, ConfirmUnsubscribe, MergeDialog, RenameDialog, ResultsDialog, SimpleLoginDialog,
} from "./components/Dialogs";

type Dialog =
  | { kind: "account"; account: Account | null }
  | { kind: "simplelogin" }
  | { kind: "delete"; targets: Target[]; label: string; emails: number }
  | { kind: "unsubscribe"; targets: Target[]; label: string; aliases: number }
  | { kind: "aliasOff"; targets: Target[]; label: string; aliases: number }
  | { kind: "results"; results: UnsubscribeResult[] }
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
  const [stats, setStats] = useState<Stats | null>(null);
  const [activity, setActivity] = useState<Activity | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [serviceDetail, setServiceDetail] = useState<ServiceDetail | null>(null);
  const [aliasDetail, setAliasDetail] = useState<AliasDetail | null>(null);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [toast, setToast] = useState<{ text: string; bad?: boolean } | null>(null);
  const [version, setVersion] = useState(0);
  const [appVersion, setAppVersion] = useState("");
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const toastTimer = useRef<number | undefined>(undefined);

  const notify = useCallback((text: string, bad = false) => {
    setToast({ text, bad });
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), bad ? 9000 : 4500);
  }, []);

  const loadList = useCallback(async () => {
    const [list, byAlias, st, done] = await Promise.all([
      api.listServices(accountId, search), api.listAliases(accountId, search), api.stats(accountId), api.activity(),
    ]);
    setActivity(done);
    setServices(list);
    setAliases(byAlias);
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
  useEffect(() => onProgress(setProgress), []);

  // Look for a newer release once at launch. A failed check stays quiet.
  useEffect(() => {
    api.appVersion().then(setAppVersion).catch(() => {});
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

  // Keep the detail pane in step with the list.
  useEffect(() => {
    let live = true;
    const gone = () => { if (live) { setServiceDetail(null); setAliasDetail(null); setSelected(null); } };
    if (!selected) { setServiceDetail(null); setAliasDetail(null); return; }
    if (view === "services") {
      api.serviceDetail(accountId, selected)
        .then((d) => { if (live) { if (d.aliases.length) setServiceDetail(d); else gone(); } }).catch(gone);
    } else {
      api.aliasDetail(accountId, selected)
        .then((d) => { if (live) { if (d.services.length) setAliasDetail(d); else gone(); } }).catch(gone);
    }
    return () => { live = false; };
  }, [selected, view, accountId, version]);

  const switchView = (v: View) => {
    if (v === view) return;
    setView(v);
    setSelected(null);
    setChecked(new Set());
  };

  /** Runs a long task with a status line, and reports failures in plain words. */
  const work = async (label: string, task: () => Promise<void>) => {
    if (busy) return;
    setBusy(label);
    setProgress(null);
    try {
      await task();
    } catch (e) {
      notify(errorText(e), true);
    } finally {
      setBusy(null);
      setProgress(null);
      await loadList().catch(() => {});
    }
  };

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

  const sync = (list: Account[]) =>
    work("Checking for new mail", async () => {
      let added = 0;
      const skipped: string[] = [];
      for (const a of list) {
        setBusy(`Scanning ${a.name}`);
        const result = await api.syncAccount(a.id);
        added += result.added;
        skipped.push(...result.skipped);
      }
      await loadSetup();
      const found = added ? `Found ${plural(added, "new email")}.` : "You're up to date.";
      notify(skipped.length
        ? `${found} Left out ${plural(skipped.length, "folder")} the mail server wouldn't open: ${skipped.join(", ")}.`
        : found);
    });

  const runDelete = (targets: Target[]) =>
    work("Moving to Trash", async () => {
      const moved = await api.deleteMail(accountId, targets);
      setChecked(new Set());
      notify(`Moved ${plural(moved, "email")} to Trash.`);
    });

  const runUnsubscribe = (targets: Target[], alsoDelete: boolean) =>
    work("Unsubscribing", async () => {
      const results = await api.unsubscribe(accountId, targets);
      if (alsoDelete) {
        setBusy("Moving to Trash");
        await api.deleteMail(accountId, targets);
      }
      setChecked(new Set());
      setDialog({ kind: "results", results });
    });

  const toggleAlias = (alias: string, enable: boolean) =>
    work(enable ? "Turning alias on" : "Turning alias off", async () => {
      const state = await api.slSetAlias(alias, enable);
      notify(state ? `${alias} is on again.` : `${alias} is off. It won't receive mail.`);
    });

  const aliasesOff = (targets: Target[], alsoDelete: boolean) =>
    work("Turning aliases off", async () => {
      const r = await api.slSetAliases(accountId, targets, false);
      if (alsoDelete && !r.stopped) {
        setBusy("Moving to Trash");
        await api.deleteMail(accountId, targets);
      }
      setChecked(new Set());
      if (r.stopped) {
        notify(`Turned off ${plural(r.changed, "alias", "aliases")}, ${r.remaining} still on. ${r.stopped}`
          + (alsoDelete ? " Nothing was moved to Trash." : ""), true);
      } else {
        notify(`Turned off ${plural(r.changed, "alias", "aliases")}. They won't receive mail.`);
      }
    });

  const blockSender = (pair: Pair, block: boolean) =>
    work(block ? "Blocking sender" : "Unblocking sender", async () => {
      await api.slBlockSender(pair.domain, pair.alias, block);
      const everywhere = pair.aliasService === "addy";
      notify(block
        ? everywhere
          ? `${pair.name} is blocked on all your addy.io aliases.`
          : `${pair.name} is blocked on ${pair.alias}. The alias still works for other senders.`
        : everywhere
          ? `${pair.name} is off your addy.io blocklist.`
          : `${pair.name} can write to ${pair.alias} again.`);
    });

  const refreshAliases = async (id: number) => {
    setBusy("Reading your aliases");
    try {
      const count = await api.slSync(id);
      notify(`Found ${plural(count, "alias", "aliases")}.`);
    } finally {
      setBusy(null);
      setProgress(null);
      setInstances(await api.slList());
      await loadList().catch(() => {});
    }
  };

  const checkForUpdate = async () => {
    try {
      const found = await api.checkUpdate();
      setUpdate(found);
      if (!found) notify(`You have the latest version (${appVersion}).`);
    } catch (e) {
      notify(errorText(e), true);
    }
  };

  const installUpdate = async () => {
    if (busy || !update) return;
    setBusy(`Downloading version ${update.version}`);
    setProgress(null);
    try {
      await api.installUpdate(); // the app restarts itself when this succeeds
    } catch (e) {
      notify(`${errorText(e)} Opening the download page instead.`, true);
      api.openUrl(RELEASES_URL).catch(() => {});
    } finally {
      setBusy(null);
      setProgress(null);
    }
  };

  const markServices = (list: string[], mark: Mark) =>
    organise(async () => {
      await api.setMark(list, mark);
      setChecked(new Set());
    }, mark === "keep" ? `Kept ${plural(list.length, "service")}. Find them under "Kept".`
      : mark === "done" ? `Marked ${plural(list.length, "service")} done.` : undefined);

  const isServices = view === "services";
  const checkedTargets = (): Target[] => [...checked].map((k) => (isServices ? { domain: k } : { alias: k }));
  const checkedServices = services.filter((s) => checked.has(s.domain));
  const checkedAliases = aliases.filter((a) => checked.has(a.alias));
  const checkedLabel = plural(checked.size, isServices ? "service" : "alias", isServices ? "services" : "aliases");

  if (accounts === null) return <div className="app" />;

  const first = accounts.length === 0;
  const actions: Actions = {
    disabled: !!busy, accountId, version,
    onUnsubscribe: (targets, label, pairs) => setDialog({ kind: "unsubscribe", targets, label, aliases: pairs }),
    onDelete: (targets, label, emails) => setDialog({ kind: "delete", targets, label, emails }),
    onDeleteMessage: (id) => work("Moving to Trash", async () => {
      await api.deleteMail(accountId, [], [id]);
      notify("Moved 1 email to Trash.");
    }),
    onToggleAlias: toggleAlias,
    onAliasesOff: (targets, label, count) => setDialog({ kind: "aliasOff", targets, label, aliases: count }),
    onBlockSender: blockSender,
  };

  return (
    <div className="app">
      <Sidebar accounts={accounts} instances={instances} selected={accountId} busy={busy} progress={progress}
        onSelect={(id) => { setAccountId(id); setSelected(null); setChecked(new Set()); }}
        onEditAccount={(account) => setDialog({ kind: "account", account })}
        onSimpleLogin={() => setDialog({ kind: "simplelogin" })}
        onSync={() => sync(accountId ? accounts.filter((a) => a.id === accountId) : accounts)}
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
            onDeleteChecked={() => setDialog({
              kind: "delete", targets: checkedTargets(), label: checkedLabel,
              emails: (isServices ? checkedServices : checkedAliases).reduce((t, x) => t + x.messages, 0),
            })}
            aliasesOn={isServices
              ? checkedServices.reduce((t, s) => t + s.aliasesOn, 0)
              : checkedAliases.filter((a) => a.slEnabled === true).length}
            onAliasesOffChecked={() => setDialog({
              kind: "aliasOff", targets: checkedTargets(), label: checkedLabel,
              aliases: isServices
                ? checkedServices.reduce((t, s) => t + s.aliasesOn, 0)
                : checkedAliases.filter((a) => a.slEnabled === true).length,
            })}
            onMarkChecked={(mark) => markServices([...checked], mark)}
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
              <AliasDetailView detail={aliasDetail} {...actions} />
            ) : (
              <div className="placeholder">
                {stats && stats.messages === 0 ? (
                  <>
                    <h2>Nothing scanned yet</h2>
                    <p>Check for new mail to read your mailbox. Only message headers are read, so even large mailboxes go quickly.</p>
                    <button className="btn btn-primary" disabled={!!busy} onClick={() => sync(accounts)}>Check for new mail</button>
                  </>
                ) : isServices ? (
                  <>
                    <h2>Choose a service</h2>
                    <p>You'll see every alias it writes to, with unsubscribe and Trash for each one.</p>
                  </>
                ) : (
                  <>
                    <h2>Choose an alias</h2>
                    <p>You'll see every service that writes to it. An alias with several services was probably shared or leaked.</p>
                  </>
                )}
              </div>
            )}
          </main>
        </>
      )}

      {dialog?.kind === "account" && (
        <AccountDialog account={dialog.account} onClose={() => setDialog(null)}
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
        <ConfirmDelete label={dialog.label} emails={dialog.emails} onClose={() => setDialog(null)}
          onConfirm={() => { const t = dialog.targets; setDialog(null); runDelete(t); }} />
      )}
      {dialog?.kind === "unsubscribe" && (
        <ConfirmUnsubscribe label={dialog.label} aliases={dialog.aliases} onClose={() => setDialog(null)}
          onConfirm={(alsoDelete) => { const t = dialog.targets; setDialog(null); runUnsubscribe(t, alsoDelete); }} />
      )}
      {dialog?.kind === "aliasOff" && (
        <ConfirmAliasOff label={dialog.label} aliases={dialog.aliases} onClose={() => setDialog(null)}
          onConfirm={(alsoDelete) => { const t = dialog.targets; setDialog(null); aliasesOff(t, alsoDelete); }} />
      )}
      {dialog?.kind === "results" && <ResultsDialog results={dialog.results} onClose={() => setDialog(null)} />}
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

      {toast && <div className={`toast ${toast.bad ? "toast-bad" : ""}`} role="status">{toast.text}</div>}
    </div>
  );
}
