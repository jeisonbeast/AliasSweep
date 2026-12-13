import { useEffect, useState } from "react";
import { api } from "../lib/api";
import type { AliasSummary, MessageRow, ServiceDetail as Detail, Target } from "../lib/types";
import { day, n, plural, splitAddress } from "../lib/format";
import { Monogram } from "./Monogram";
import { ChevronIcon, TrashIcon } from "./Icons";

interface Props {
  detail: Detail;
  accountId: number | null;
  version: number;
  disabled: boolean;
  onUnsubscribe: (targets: Target[], label: string, aliases: number) => void;
  onDelete: (targets: Target[], label: string, emails: number) => void;
  onDeleteMessage: (id: number) => void;
  onToggleAlias: (alias: string, enable: boolean) => void;
}

export function ServiceDetail(p: Props) {
  const { detail: d } = p;
  const [open, setOpen] = useState<string | null>(null);
  const [messages, setMessages] = useState<MessageRow[]>([]);

  useEffect(() => setOpen(d.aliases.length === 1 ? d.aliases[0].alias : null), [d.domain]);

  useEffect(() => {
    let live = true;
    if (!open) return setMessages([]);
    api.listMessages(p.accountId, d.domain, open).then((m) => live && setMessages(m)).catch(() => live && setMessages([]));
    return () => { live = false; };
  }, [open, d.domain, p.accountId, p.version]);

  const peak = Math.max(1, ...d.aliases.map((a) => a.messages));
  const canUnsub = d.aliases.some((a) => a.canUnsubscribe);
  const whole: Target[] = [{ domain: d.domain }];

  return (
    <section className="detail" aria-label={d.name}>
      <header className="detail-head">
        <Monogram name={d.name} domain={d.domain} large />
        <div className="detail-title">
          <h1>{d.name}</h1>
          <p>
            {plural(d.messages, "email")} to {plural(d.aliases.length, "alias", "aliases")} from {d.domain}
          </p>
        </div>
        <div className="detail-actions">
          <button className="btn btn-primary" disabled={p.disabled || !canUnsub}
            title={canUnsub ? undefined : "This sender doesn't include an unsubscribe option"}
            onClick={() => p.onUnsubscribe(whole, d.name, d.aliases.length)}>
            {d.aliases.length > 1 ? "Unsubscribe all" : "Unsubscribe"}
          </button>
          <button className="btn btn-danger" disabled={p.disabled}
            onClick={() => p.onDelete(whole, d.name, d.messages)}>
            Move to Trash
          </button>
        </div>
      </header>

      {d.senders.length > 0 && (
        <p className="senders">Sends as {d.senders.slice(0, 3).join(", ")}{d.senders.length > 3 ? ` and ${d.senders.length - 3} more` : ""}</p>
      )}

      <h2 className="section-title">
        {d.aliases.length > 1 ? `Your ${d.aliases.length} aliases with ${d.name}` : `Your alias with ${d.name}`}
      </h2>

      <ul className="ledger">
        {d.aliases.map((a) => (
          <AliasRow key={a.alias} a={a} peak={peak} open={open === a.alias} disabled={p.disabled}
            messages={open === a.alias ? messages : []}
            onOpen={() => setOpen(open === a.alias ? null : a.alias)}
            onUnsubscribe={() => p.onUnsubscribe([{ domain: d.domain, alias: a.alias }], `${d.name} (${a.alias})`, 1)}
            onDelete={() => p.onDelete([{ domain: d.domain, alias: a.alias }], `${d.name} (${a.alias})`, a.messages)}
            onDeleteMessage={p.onDeleteMessage}
            onToggle={() => p.onToggleAlias(a.alias, a.slEnabled === false)} />
        ))}
      </ul>
    </section>
  );
}

interface RowProps {
  a: AliasSummary;
  peak: number;
  open: boolean;
  disabled: boolean;
  messages: MessageRow[];
  onOpen: () => void;
  onUnsubscribe: () => void;
  onDelete: () => void;
  onDeleteMessage: (id: number) => void;
  onToggle: () => void;
}

function AliasRow({ a, peak, open, disabled, messages, onOpen, onUnsubscribe, onDelete, onDeleteMessage, onToggle }: RowProps) {
  const [local, host] = splitAddress(a.alias);
  const status =
    a.unsubscribeStatus === "done" || a.unsubscribeStatus === "sent"
      ? `Unsubscribed ${day(a.unsubscribedAt ?? 0, true)}`
      : a.unsubscribeStatus === "open" ? "Unsubscribe link opened" : null;
  return (
    <li className={`alias ${open ? "is-open" : ""} ${a.slEnabled === false ? "is-off" : ""}`}>
      <div className="alias-row">
        <button className="alias-main" onClick={onOpen} aria-expanded={open}>
          <span className="chev"><ChevronIcon /></span>
          <span className="alias-text">
            <span className="alias-addr"><strong>{local}</strong>{host}</span>
            <span className="alias-meta">
              {a.slNote && <span>{a.slNote}</span>}
              <span>Last email {day(a.lastDate, true)}</span>
              {status && <span className="tag tag-done">{status}</span>}
              {a.slEnabled === false && <span className="tag tag-off">Alias off</span>}
            </span>
          </span>
          <span className="alias-count">
            {n(a.messages)}
            <span className="bar"><span style={{ width: `${Math.max(3, (a.messages / peak) * 100)}%` }} /></span>
          </span>
        </button>
        <div className="alias-actions">
          <button className="btn btn-small" disabled={disabled || !a.canUnsubscribe} onClick={onUnsubscribe}
            title={a.canUnsubscribe ? undefined : "No unsubscribe option in these emails"}>Unsubscribe</button>
          {a.slEnabled !== null && (
            <button className="btn btn-small" disabled={disabled} onClick={onToggle}
              title="Switches the alias in SimpleLogin. An alias that is off receives nothing.">
              {a.slEnabled ? "Turn off alias" : "Turn on alias"}
            </button>
          )}
          <button className="btn btn-small btn-danger" disabled={disabled} onClick={onDelete}>Move to Trash</button>
        </div>
      </div>
      {open && (
        <ul className="messages">
          {messages.map((m) => (
            <li key={m.id} className={m.seen ? "" : "is-unread"}>
              <span className="msg-subject">{m.subject || "No subject"}</span>
              <span className="msg-date">{day(m.date)}</span>
              <button className="icon-btn" disabled={disabled} onClick={() => onDeleteMessage(m.id)}
                aria-label={`Move "${m.subject}" to Trash`} title="Move to Trash"><TrashIcon /></button>
            </li>
          ))}
          {a.messages > messages.length && messages.length > 0 && (
            <li className="msg-more">Showing the newest {n(messages.length)} of {n(a.messages)}</li>
          )}
        </ul>
      )}
    </li>
  );
}
