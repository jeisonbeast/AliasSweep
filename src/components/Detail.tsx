import { useEffect, useState } from "react";
import { api } from "../lib/api";
import type { AliasDetail, BreachInfo, Mark, MessageRow, Pair, ServiceDetail, Target } from "../lib/types";
import { compact, day, monthOf, n, plural, remember, remembered, size, splitAddress } from "../lib/format";
import { Monogram } from "./Monogram";
import { ChevronIcon, CopyIcon, TrashIcon } from "./Icons";

export interface Actions {
  disabled: boolean;
  accountId: number | null;
  version: number;
  onUnsubscribe: (targets: Target[], label: string, pairs: number) => void;
  onDelete: (targets: Target[], label: string, emails: number) => void;
  onDeleteMessage: (id: number) => void;
  onToggleAlias: (alias: string, enable: boolean) => void;
  onAliasesOff: (targets: Target[], label: string, aliases: number) => void;
  onBlockSender: (pair: Pair, block: boolean) => void;
  /** Edit one alias's description. `from` supplies the service to suggest. */
  onDescribe: (alias: string, current: string | null, from: { name: string; domain: string } | null) => void;
  onDescribeMany: (targets: Target[], label: string, aliases: number) => void;
  onCopy: (text: string) => void;
  /** Open one email to look at it. */
  onRead: (message: MessageRow) => void;
  /** Delete aliases at the alias service. `emails` is how much mail they hold here. */
  onDeleteAliases: (aliases: string[], emails: number) => void;
  /** True when a Have I Been Pwned key is saved, so addresses can be checked. */
  canCheckBreaches: boolean;
  onCheckBreaches: (aliases: string[]) => void;
  /** Clears the "new sender" alerts on an alias. */
  onDismissLeaks: (alias: string) => void;
}

/** The breaches a service had, or an address was found in. */
function BreachList({ title, breaches, advice, about }: { title: string; breaches: BreachInfo[]; advice: string; about?: string }) {
  // One breach named like the service it is listed under needs no second heading.
  const plain = breaches.length === 1 && about?.toLowerCase() === breaches[0].title.toLowerCase();
  return (
    <div className="breach" role="note">
      <h2>{title}</h2>
      <ul>
        {breaches.map((b) => (
          <li key={b.name}>
            {!plain && <strong>{b.title}</strong>}
            <span>
              {[monthOf(b.date), b.accounts > 0 ? `${compact(b.accounts)} accounts` : "", b.data.slice(0, 5).join(", ").toLowerCase()]
                .filter(Boolean).join(" · ")}
            </span>
          </li>
        ))}
      </ul>
      <p>{advice} Breach data from Have I Been Pwned.</p>
    </div>
  );
}

interface ServiceProps extends Actions {
  detail: ServiceDetail;
  onMark: (mark: Mark) => void;
  onRename: () => void;
  onSeparate: (source: string) => void;
  onSplit: (on: boolean) => void;
}

export function ServiceDetailView(p: ServiceProps) {
  const { detail: d } = p;
  const canUnsub = d.aliases.some((a) => a.canUnsubscribe);
  const whole: Target[] = [{ domain: d.domain }];
  const after = d.aliases.reduce((t, a) => t + a.mailAfterUnsubscribe, 0);
  const aliasesOn = d.aliases.filter((a) => a.slEnabled === true).length;
  const linked = d.aliases.filter((a) => a.slEnabled !== null).length;
  const splitDomain = d.isSplit ? d.domain.slice(d.domain.lastIndexOf("@") + 1) : d.domain;

  return (
    <section className="detail" aria-label={d.name}>
      <header className="detail-head">
        <Monogram name={d.name} domain={d.domain} large />
        <div className="detail-title">
          <h1>{d.name}</h1>
          <p>
            {plural(d.messages, "email")} to {plural(d.aliases.length, "alias", "aliases")} from {d.domain}
            {d.bytes > 0 && <span className="weight">{size(d.bytes)}</span>}
          </p>
        </div>
        <div className="detail-actions">
          <button className="btn btn-primary" disabled={p.disabled || !canUnsub}
            title={canUnsub ? undefined : "This sender doesn't include an unsubscribe option"}
            onClick={() => p.onUnsubscribe(whole, d.name, d.aliases.length)}>
            {d.aliases.length > 1 ? "Unsubscribe all" : "Unsubscribe"}
          </button>
          {aliasesOn > 0 && (
            <button className="btn" disabled={p.disabled}
              title="Switch the alias off at your alias service instead of unsubscribing. It then receives nothing."
              onClick={() => p.onAliasesOff(whole, d.name, aliasesOn)}>
              {aliasesOn > 1 ? `Turn off ${aliasesOn} aliases` : "Turn off alias"}
            </button>
          )}
          <button className="btn btn-danger" disabled={p.disabled} onClick={() => p.onDelete(whole, d.name, d.messages)}>
            Move to Trash
          </button>
        </div>
      </header>

      <div className="organise">
        <button className={`pill ${d.mark === "keep" ? "is-on" : ""}`} aria-pressed={d.mark === "keep"}
          title="Keep this service out of the cleanup list" onClick={() => p.onMark(d.mark === "keep" ? null : "keep")}>
          {d.mark === "keep" ? "Kept" : "Keep"}
        </button>
        <button className={`pill ${d.mark === "done" ? "is-on" : ""}`} aria-pressed={d.mark === "done"}
          title="You've dealt with this service" onClick={() => p.onMark(d.mark === "done" ? null : "done")}>
          {d.mark === "done" ? "Marked done" : "Mark done"}
        </button>
        <button className="pill" onClick={p.onRename}>Rename</button>
        {linked > 0 && (
          <button className="pill" title="Write a description on each of these aliases at your alias service"
            onClick={() => p.onDescribeMany(whole, d.name, linked)}>
            {linked > 1 ? "Describe aliases" : "Describe alias"}
          </button>
        )}
        <button className="pill" onClick={() => p.onSplit(!d.isSplit)}
          title={d.isSplit
            ? `Show everything from ${splitDomain} as one service again`
            : "For a mailing platform many brands send through: make each sender address its own service"}>
          {d.isSplit ? `Rejoin ${splitDomain}` : "Split by sender"}
        </button>
      </div>

      {d.breaches.length > 0 && (
        <BreachList breaches={d.breaches} about={d.name}
          title={d.breaches.length === 1 ? `${d.name} had a data breach` : `${d.name} had ${d.breaches.length} data breaches`}
          advice="If your account there is older than that, change its password, and anywhere else you used the same one." />
      )}
      {d.senders.length > 0 && (
        <p className="senders">Sends as {d.senders.slice(0, 3).join(", ")}{d.senders.length > 3 ? ` and ${d.senders.length - 3} more` : ""}</p>
      )}
      {d.merged.length > 0 && (
        <p className="senders merged">
          Also includes
          {d.merged.map((m) => (
            <span key={m} className="merged-item">
              {m} <button className="link" onClick={() => p.onSeparate(m)}>Separate</button>
            </span>
          ))}
        </p>
      )}
      {after > 0 && (
        <p className="notice notice-warn">
          {plural(after, "email")} arrived after you unsubscribed. This sender isn't honouring it; block the sender
          or turn the alias off instead.
        </p>
      )}

      <h2 className="section-title">
        {d.aliases.length > 1 ? `Your ${d.aliases.length} aliases with ${d.name}` : `Your alias with ${d.name}`}
      </h2>
      <PairList pairs={d.aliases} mode="alias" actions={p} resetKey={d.domain} />
    </section>
  );
}

interface AliasProps extends Actions {
  detail: AliasDetail;
  onMark: (mark: "done" | null) => void;
}

export function AliasDetailView(p: AliasProps) {
  const { detail: d } = p;
  const [local, host] = splitAddress(d.alias);
  const canUnsub = d.services.some((s) => s.canUnsubscribe);
  const whole: Target[] = [{ alias: d.alias }];
  // Known to an alias service but with no mail here: there is nothing to unsubscribe from or move.
  const idle = d.services.length === 0;
  const serviceName = d.aliasService === "addy" ? "addy.io" : "SimpleLogin";

  return (
    <section className="detail" aria-label={d.alias}>
      <header className="detail-head">
        <span className="mono mono-lg mono-alias" aria-hidden="true">@</span>
        <div className="detail-title">
          <h1 className="alias-title">
            <button className="copy-title" onClick={() => p.onCopy(d.alias)} title="Copy this address">
              <span>{local}</span><span className="alias-host">{host}</span>
              <span className="copy-hint"><CopyIcon /></span>
            </button>
          </h1>
          <p>
            {idle ? `A ${serviceName} alias with no mail here` : `${plural(d.messages, "email")} from ${plural(d.services.length, "service")}`}
            {d.slNote ? `, noted "${d.slNote}"` : ""}
            {!idle && d.bytes > 0 && <span className="weight">{size(d.bytes)}</span>}
            {d.slEnabled === false && <span className="tag tag-off tag-inline">Alias off</span>}
          </p>
        </div>
        <div className="detail-actions">
          {!idle && (
            <button className="btn btn-primary" disabled={p.disabled || !canUnsub}
              onClick={() => p.onUnsubscribe(whole, d.alias, d.services.length)}>
              {d.services.length > 1 ? "Unsubscribe all" : "Unsubscribe"}
            </button>
          )}
          {d.slEnabled !== null && (
            <button className="btn" disabled={p.disabled}
              title="Switches the alias at your alias service. An alias that is off receives nothing."
              onClick={() => (d.slEnabled ? p.onAliasesOff(whole, d.alias, 1) : p.onToggleAlias(d.alias, true))}>
              {d.slEnabled ? "Turn off alias" : "Turn alias back on"}
            </button>
          )}
          {!idle && (
            <button className="btn btn-danger" disabled={p.disabled} onClick={() => p.onDelete(whole, d.alias, d.messages)}>
              Move to Trash
            </button>
          )}
        </div>
      </header>

      <div className="organise">
        <button className={`pill ${d.mark === "done" ? "is-on" : ""}`} aria-pressed={d.mark === "done"}
          title="You've dealt with this alias. It leaves the review list and the next one opens."
          onClick={() => p.onMark(d.mark === "done" ? null : "done")}>
          {d.mark === "done" ? "Marked done" : "Mark done"}
        </button>
        <button className="pill" onClick={() => p.onCopy(d.alias)}>Copy address</button>
        {d.slEnabled !== null && (
          <button className="pill" title="The description saved on this alias at your alias service"
            onClick={() => p.onDescribe(d.alias, d.slNote, d.services[0] ?? null)}>
            {d.slNote ? "Edit description" : "Add a description"}
          </button>
        )}
        {p.canCheckBreaches && (
          <button className="pill" title="Ask Have I Been Pwned whether this address appears in a known breach"
            onClick={() => p.onCheckBreaches([d.alias])}>
            {d.breachCheckedAt ? "Check for breaches again" : "Check for breaches"}
          </button>
        )}
        {d.slEnabled !== null && (
          <button className="pill pill-danger" title={`Delete this alias at ${serviceName}. It stops receiving mail for good.`}
            onClick={() => p.onDeleteAliases([d.alias], d.messages)}>
            Delete alias
          </button>
        )}
      </div>

      {d.alerts.length > 0 && (
        <div className="leak" role="note">
          <div>
            <h2>{d.alerts.length === 1 ? "A new sender is writing to this alias" : `${d.alerts.length} new senders are writing to this alias`}</h2>
            <p>
              {d.alerts.map((a) => a.name).join(", ")} started {day(Math.min(...d.alerts.map((a) => a.since)), true)}, after
              the alias was already in use. If you didn't give it to {d.alerts.length === 1 ? "them" : "any of them"}, the
              address was shared or leaked. Block the sender below, or turn the alias off.
            </p>
          </div>
          <button className="btn btn-small" onClick={() => p.onDismissLeaks(d.alias)}>Dismiss</button>
        </div>
      )}
      {d.breaches.length > 0 ? (
        <BreachList breaches={d.breaches}
          title={d.breaches.length === 1 ? "This address was found in a data breach" : `This address was found in ${d.breaches.length} data breaches`}
          advice="Whoever has that data knows this address. Change the password of the account it belongs to, and expect spam here." />
      ) : d.breachCheckedAt ? (
        <p className="senders">Not found in any known breach when checked {day(d.breachCheckedAt, true)}.</p>
      ) : null}

      {idle && (
        <div className="idle">
          <h2>No mail was found for this alias</h2>
          <p>
            Either it was never used, or its mail sits somewhere AliasSweep doesn't scan: Trash, Spam, or a folder you
            switched off. If you no longer need the alias, turn it off to pause it or delete it for good.
          </p>
        </div>
      )}

      {d.services.length > 1 && (
        <p className="notice">
          {n(d.services.length)} different services write to this alias. If you gave it to only one of them, it was
          shared or leaked.
        </p>
      )}

      {!idle && (
        <>
          <h2 className="section-title">
            {d.services.length > 1 ? `The ${d.services.length} services writing to this alias` : "The service writing to this alias"}
          </h2>
          <PairList pairs={d.services} mode="service" actions={p} resetKey={d.alias} />
        </>
      )}
    </section>
  );
}

const MESSAGE_ORDERS = ["newest", "oldest"] as const;
type MessageOrder = (typeof MESSAGE_ORDERS)[number];

/** The ledger: one row per alias (under a service) or per service (under an alias). */
function PairList({ pairs, mode, actions, resetKey }: { pairs: Pair[]; mode: "alias" | "service"; actions: Actions; resetKey: string }) {
  const key = (x: Pair) => x.domain + "|" + x.alias;
  const [open, setOpen] = useState<string | null>(null);
  const [messages, setMessages] = useState<MessageRow[]>([]);
  // Which end of the mail to list first. Remembered, so a clean-up can run oldest to newest throughout.
  const [order, setOrder] = useState<MessageOrder>(() => remembered("sort.messages", MESSAGE_ORDERS, "newest"));
  useEffect(() => remember("sort.messages", order), [order]);
  const current = pairs.find((x) => key(x) === open) ?? null;

  useEffect(() => setOpen(pairs.length === 1 ? key(pairs[0]) : null), [resetKey]);

  useEffect(() => {
    let live = true;
    if (!current) return setMessages([]);
    api.listMessages(actions.accountId, current.domain, current.alias, order === "oldest")
      .then((m) => live && setMessages(m)).catch(() => live && setMessages([]));
    return () => { live = false; };
  }, [open, order, actions.accountId, actions.version]);

  const peak = Math.max(1, ...pairs.map((x) => x.messages));
  return (
    <ul className="ledger">
      {pairs.map((x) => (
        <PairRow key={key(x)} x={x} mode={mode} peak={peak} open={open === key(x)} actions={actions}
          messages={open === key(x) ? messages : []} order={order} onOrder={setOrder}
          onOpen={() => setOpen(open === key(x) ? null : key(x))} />
      ))}
    </ul>
  );
}

interface RowProps {
  x: Pair;
  mode: "alias" | "service";
  peak: number;
  open: boolean;
  actions: Actions;
  messages: MessageRow[];
  order: MessageOrder;
  onOrder: (order: MessageOrder) => void;
  onOpen: () => void;
}

function PairRow({ x, mode, peak, open, actions: p, messages, order, onOrder, onOpen }: RowProps) {
  const [local, host] = splitAddress(x.alias);
  const target: Target[] = [{ domain: x.domain, alias: x.alias }];
  const label = `${x.name} (${x.alias})`;
  const unsubscribed = x.unsubscribeStatus === "done" || x.unsubscribeStatus === "sent";
  const status = unsubscribed
    ? `Unsubscribed ${day(x.unsubscribedAt ?? 0, true)}`
    : x.unsubscribeStatus === "open" ? "Unsubscribe link opened" : null;
  const canBlock = x.slEnabled !== null && x.viaSimplelogin;

  return (
    <li className={`alias ${open ? "is-open" : ""} ${x.slEnabled === false ? "is-off" : ""}`}>
      <div className="alias-row">
        <button className="alias-main" onClick={onOpen} aria-expanded={open}>
          <span className="chev"><ChevronIcon /></span>
          {mode === "service" && <Monogram name={x.name} domain={x.domain} />}
          <span className="alias-text">
            {mode === "alias"
              ? (
                <span className="alias-addr">
                  <strong>{local}</strong>{host}
                  <span className="copy-inline" role="button" tabIndex={0} title="Copy this address" aria-label={`Copy ${x.alias}`}
                    onClick={(e) => { e.stopPropagation(); p.onCopy(x.alias); }}
                    onKeyDown={(e) => { if (e.key === "Enter") { e.stopPropagation(); p.onCopy(x.alias); } }}>
                    <CopyIcon />
                  </span>
                </span>
              )
              : <span className="alias-addr"><strong>{x.name}</strong> {x.domain}</span>}
            <span className="alias-meta">
              {mode === "alias" && x.slEnabled !== null && (
                <span className="note-edit" role="button" tabIndex={0} title="Edit this alias's description"
                  onClick={(e) => { e.stopPropagation(); p.onDescribe(x.alias, x.slNote, x); }}
                  onKeyDown={(e) => { if (e.key === "Enter") { e.stopPropagation(); p.onDescribe(x.alias, x.slNote, x); } }}>
                  {x.slNote || "Add description"}
                </span>
              )}
              <span>Last email {day(x.lastDate, true)}</span>
              {x.mailAfterUnsubscribe > 0
                ? <span className="tag tag-warn">{n(x.mailAfterUnsubscribe)} since unsubscribing</span>
                : status && <span className="tag tag-done">{status}</span>}
              {x.senderBlocked && <span className="tag tag-off">Sender blocked</span>}
              {mode === "alias" && x.slEnabled === false && <span className="tag tag-off">Alias off</span>}
            </span>
          </span>
          <span className="alias-count">
            {n(x.messages)}
            <span className="bar"><span style={{ width: `${Math.max(3, (x.messages / peak) * 100)}%` }} /></span>
          </span>
        </button>
        <div className="alias-actions">
          <button className="btn btn-small" disabled={p.disabled || !x.canUnsubscribe}
            title={x.canUnsubscribe ? undefined : "No unsubscribe option in these emails"}
            onClick={() => p.onUnsubscribe(target, label, 1)}>Unsubscribe</button>
          {canBlock && (
            <button className="btn btn-small" disabled={p.disabled} onClick={() => p.onBlockSender(x, !x.senderBlocked)}
              title={x.aliasService === "addy"
                ? "addy.io keeps one blocklist for your whole account, so this sender is blocked on all your addy.io aliases."
                : "SimpleLogin stops forwarding this sender's mail to this alias. The alias keeps working for everyone else."}>
              {x.senderBlocked ? "Unblock sender" : "Block sender"}
            </button>
          )}
          {mode === "alias" && x.slEnabled !== null && (
            <button className="btn btn-small" disabled={p.disabled} onClick={() => p.onToggleAlias(x.alias, x.slEnabled === false)}
              title="Switches the alias at your alias service. An alias that is off receives nothing.">
              {x.slEnabled ? "Turn off alias" : "Turn on alias"}
            </button>
          )}
          <button className="btn btn-small btn-danger" disabled={p.disabled}
            onClick={() => p.onDelete(target, label, x.messages)}>Move to Trash</button>
        </div>
      </div>
      {open && messages.length > 1 && (
        <div className="msg-order">
          <span>{order === "oldest" ? "Oldest first" : "Newest first"}</span>
          <button className="link" onClick={() => onOrder(order === "oldest" ? "newest" : "oldest")}>
            {order === "oldest" ? "Show newest first" : "Show oldest first"}
          </button>
        </div>
      )}
      {open && (
        <ul className="messages">
          {messages.map((m) => (
            <li key={m.id} className={m.seen ? "" : "is-unread"}>
              <button className="msg-subject msg-open" onClick={() => p.onRead(m)} title="Read this email">
                {m.subject || "No subject"}
              </button>
              <span className="msg-date">{day(m.date)}</span>
              <button className="icon-btn" disabled={p.disabled} onClick={() => p.onDeleteMessage(m.id)}
                aria-label={`Move "${m.subject}" to Trash`} title="Move to Trash"><TrashIcon /></button>
            </li>
          ))}
          {x.messages > messages.length && messages.length > 0 && (
            <li className="msg-more">Showing the {order} {n(messages.length)} of {n(x.messages)}</li>
          )}
        </ul>
      )}
    </li>
  );
}
