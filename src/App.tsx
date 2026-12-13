import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorText, onProgress, RELEASES_URL } from "./lib/api";
import type { Account, Progress, ServiceDetail as Detail, ServiceSummary, SlInstance, Stats, Target, UnsubscribeResult, UpdateInfo } from "./lib/types";
import { plural } from "./lib/format";
import { Sidebar } from "./components/Sidebar";
import { ServiceList } from "./components/ServiceList";
import { ServiceDetail } from "./components/ServiceDetail";
import { AccountDialog, ConfirmDelete, ConfirmUnsubscribe, ResultsDialog, SimpleLoginDialog } from "./components/Dialogs";

type Dialog =
  | { kind: "account"; account: Account | null }
  | { kind: "simplelogin" }
  | { kind: "delete"; targets: Target[]; label: string; emails: number }
  | { kind: "unsubscribe"; targets: Target[]; label: string; aliases: number }
  | { kind: "results"; results: UnsubscribeResult[] };

export default function App() {
  const [accounts, setAccounts] = useState<Account[] | null>(null);
  const [instances, setInstances] = useState<SlInstance[]>([]);
  const [accountId, setAccountId] = useState<number | null>(null);
  const [search, setSearch] = useState("");
  const [services, setServices] = useState<ServiceSummary[]>([]);
  const [stats, setStats] = useState<Stats | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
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
    const [list, st] = await Promise.all([api.listServices(accountId, search), api.stats(accountId)]);
    setServices(list);
    setStats(st);
    setVersion((v) => v + 1);
  }, [accountId, search]);

  const loadSetup = useCallback(async () => {
    const [acc, sl] = await Promise.all([api.listAccounts(), api.slList()]);
    setAccounts(acc);
    setInstances(sl);
    return acc;
  }, []);

  useEffect(() => { loadSetup().catch((e) => notify(errorText(e), true)); }, []);
  useEffect(() => onProgress(setProgress), []);

  // Look for a newer release once at launch. A failed check stays quiet.
  useEffect(() => {
    api.appVersion().then(setAppVersion).catch(() => {});
    api.checkUpdate().then(setUpdate).catch(() => {});
  }, []);

  // Reload the list when the mailbox or search changes (search is debounced).
  useEffect(() => {
    const t = window.setTimeout(() => loadList().catch((e) => notify(errorText(e), true)), search ? 180 : 0);
    return () => window.clearTimeout(t);
  }, [loadList]);

  // Keep the detail pane in step with the list.
  useEffect(() => {
    let live = true;
    if (!selected) return setDetail(null);
    api.serviceDetail(accountId, selected)
      .then((d) => { if (live) { if (d.aliases.length) setDetail(d); else { setDetail(null); setSelected(null); } } })
      .catch(() => { if (live) { setDetail(null); setSelected(null); } });
    return () => { live = false; };
  }, [selected, accountId, version]);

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

  const sync = (list: Account[]) =>
    work("Checking for new mail", async () => {
      let added = 0;
      for (const a of list) {
        setBusy(`Scanning ${a.name}`);
        added += (await api.syncAccount(a.id)).added;
      }
      await loadSetup();
      notify(added ? `Found ${plural(added, "new email")}.` : "You're up to date.");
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

  const refreshAliases = async (id: number) => {
    setBusy("Reading aliases from SimpleLogin, about 1,000 a minute");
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

  const checkedTargets = () => [...checked].map((domain) => ({ domain }));
  const checkedServices = services.filter((s) => checked.has(s.domain));

  if (accounts === null) return <div className="app" />;

  const first = accounts.length === 0;

  return (
    <div className="app">
      <Sidebar accounts={accounts} instances={instances} selected={accountId} busy={busy} progress={progress}
        onSelect={(id) => { setAccountId(id); setSelected(null); setChecked(new Set()); }}
        onEditAccount={(account) => setDialog({ kind: "account", account })}
        onSimpleLogin={() => setDialog({ kind: "simplelogin" })}
        onSync={() => sync(accountId ? accounts.filter((a) => a.id === accountId) : accounts)}
        version={appVersion} update={update} onCheckUpdate={checkForUpdate} onInstallUpdate={installUpdate} />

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
          <ServiceList services={services} stats={stats} search={search} selected={selected} checked={checked}
            onSearch={setSearch} onSelect={setSelected}
            onCheck={(domains, on) => setChecked((prev) => {
              const next = new Set(prev);
              domains.forEach((d) => (on ? next.add(d) : next.delete(d)));
              return next;
            })}
            onUnsubscribeChecked={() => setDialog({
              kind: "unsubscribe", targets: checkedTargets(), label: plural(checked.size, "service"),
              aliases: checkedServices.reduce((t, s) => t + s.aliases, 0),
            })}
            onDeleteChecked={() => setDialog({
              kind: "delete", targets: checkedTargets(), label: plural(checked.size, "service"),
              emails: checkedServices.reduce((t, s) => t + s.messages, 0),
            })} />

          <main className="detail-pane">
            {detail ? (
              <ServiceDetail detail={detail} accountId={accountId} version={version} disabled={!!busy}
                onUnsubscribe={(targets, label, aliases) => setDialog({ kind: "unsubscribe", targets, label, aliases })}
                onDelete={(targets, label, emails) => setDialog({ kind: "delete", targets, label, emails })}
                onDeleteMessage={(id) => work("Moving to Trash", async () => {
                  await api.deleteMail(accountId, [], [id]);
                  notify("Moved 1 email to Trash.");
                })}
                onToggleAlias={toggleAlias} />
            ) : (
              <div className="placeholder">
                {stats && stats.messages === 0 ? (
                  <>
                    <h2>Nothing scanned yet</h2>
                    <p>Check for new mail to read your mailbox. Only message headers are read, so even large mailboxes go quickly.</p>
                    <button className="btn btn-primary" disabled={!!busy} onClick={() => sync(accounts)}>Check for new mail</button>
                  </>
                ) : (
                  <>
                    <h2>Choose a service</h2>
                    <p>You'll see every alias it writes to, with unsubscribe and Trash for each one.</p>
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
      {dialog?.kind === "results" && <ResultsDialog results={dialog.results} onClose={() => setDialog(null)} />}

      {toast && <div className={`toast ${toast.bad ? "toast-bad" : ""}`} role="status">{toast.text}</div>}
    </div>
  );
}
