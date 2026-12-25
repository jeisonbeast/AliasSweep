import { useEffect, useMemo, useRef, useState } from "react";
import type { AliasSummary, Mark, ServiceSummary, Stats } from "../lib/types";
import { day, n, plural, remember, remembered, size, splitAddress } from "../lib/format";
import { Monogram } from "./Monogram";
import { SearchIcon } from "./Icons";

export type View = "services" | "aliases";
type ServiceFilter = "review" | "multi" | "unsub" | "still" | "breached" | "keep" | "done" | "all";
type AliasFilter = "review" | "leaks" | "breached" | "multi" | "off" | "unused" | "done" | "all";
const SERVICE_SORTS = ["mail", "space", "aliases", "recent", "oldest", "name"] as const;
const ALIAS_SORTS = ["services", "mail", "space", "recent", "oldest", "name"] as const;
type ServiceSort = (typeof SERVICE_SORTS)[number];
type AliasSort = (typeof ALIAS_SORTS)[number];

/** Oldest mail first; rows with no readable date go to the end. */
const oldestFirst = (a: { firstDate: number }, b: { firstDate: number }) =>
  (a.firstDate || Infinity) - (b.firstDate || Infinity);

interface Props {
  view: View;
  onView: (v: View) => void;
  services: ServiceSummary[];
  aliases: AliasSummary[];
  /** Aliases the alias services list that no scanned mail was sent to. */
  unused: AliasSummary[];
  /** Whether any alias service is linked (the "No mail" list needs one). */
  linked: boolean;
  stats: Stats | null;
  search: string;
  selected: string | null;
  checked: Set<string>;
  onSearch: (s: string) => void;
  onSelect: (key: string) => void;
  onCheck: (keys: string[], on: boolean) => void;
  onUnsubscribeChecked: () => void;
  onDeleteChecked: () => void;
  /** How many of the checked items' aliases can be turned off, and the action. */
  aliasesOn: number;
  onAliasesOffChecked: () => void;
  /** How many of the checked items' aliases can be described, and the action. */
  describable: number;
  onDescribeChecked: () => void;
  onMarkChecked: (mark: Mark) => void;
  onMergeChecked: () => void;
  /** How many emails the checked items hold; with none, mail actions are left out. */
  checkedEmails: number;
  /** Set to show a particular alias list (the toast after a scan uses it). A new `n` asks again. */
  jump: { filter: "leaks"; n: number } | null;
  /** Whether addresses can be checked for breaches, and the action for the checked ones. */
  canCheckBreaches: boolean;
  onCheckBreachesChecked: () => void;
  /** How many of the checked aliases can be deleted at their alias service, and the action. */
  deletable: number;
  onDeleteAliasesChecked: () => void;
  /** Reports the keys currently listed, in the order shown. */
  onVisible: (keys: string[]) => void;
}

const PAGE = 150;

const SERVICE_FILTERS: [ServiceFilter, string][] = [
  ["review", "To review"], ["multi", "Several aliases"], ["unsub", "Can unsubscribe"],
  ["still", "Still mailing"], ["breached", "Had a breach"], ["keep", "Kept"], ["done", "Done"], ["all", "Everything"],
];
const ALIAS_FILTERS: [AliasFilter, string][] = [
  ["review", "To review"], ["leaks", "New senders"], ["breached", "In a breach"], ["multi", "Several services"],
  ["off", "Switched off"], ["unused", "No mail"], ["done", "Done"], ["all", "Everything"],
];

export function ListPane(p: Props) {
  const [sFilter, setSFilter] = useState<ServiceFilter>("review");
  const [aFilter, setAFilter] = useState<AliasFilter>("review");
  // The sort order is remembered, so the app opens the way it was left.
  const [sSort, setSSort] = useState<ServiceSort>(() => remembered("sort.services", SERVICE_SORTS, "mail"));
  const [aSort, setASort] = useState<AliasSort>(() => remembered("sort.aliases", ALIAS_SORTS, "services"));
  useEffect(() => remember("sort.services", sSort), [sSort]);
  useEffect(() => remember("sort.aliases", aSort), [aSort]);
  const [shown, setShown] = useState(PAGE);
  useEffect(() => { if (p.jump) setAFilter(p.jump.filter); }, [p.jump?.n]);
  const searchRef = useRef<HTMLInputElement>(null);
  const rowsRef = useRef<HTMLUListElement>(null);
  // The newest list and selection, for the keyboard handler below.
  const nav = useRef<{ keys: string[]; selected: string | null; onSelect: (k: string) => void }>({ keys: [], selected: null, onSelect: () => {} });
  const isServices = p.view === "services";

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        e.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
        return;
      }
      // Up and down (or K and J) walk the list, unless the user is typing or a dialog is open.
      const step = e.key === "ArrowDown" || e.key === "j" ? 1 : e.key === "ArrowUp" || e.key === "k" ? -1 : 0;
      if (!step || e.metaKey || e.ctrlKey || e.altKey) return;
      const el = e.target as HTMLElement | null;
      if (el?.closest("input, textarea, select, [contenteditable]") || document.querySelector(".scrim")) return;
      const { keys, selected, onSelect } = nav.current;
      if (!keys.length) return;
      const at = selected ? keys.indexOf(selected) : -1;
      const next = keys[Math.max(0, Math.min(keys.length - 1, at < 0 ? 0 : at + step))];
      e.preventDefault();
      if (next !== selected) onSelect(next);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const serviceRows = useMemo(() => {
    const keep: Record<ServiceFilter, (s: ServiceSummary) => boolean> = {
      review: (s) => !s.mark,
      multi: (s) => s.aliases > 1 && !s.mark,
      unsub: (s) => s.canUnsubscribe && s.unsubscribedAliases < s.aliases && !s.mark,
      still: (s) => s.mailAfterUnsubscribe > 0,
      breached: (s) => s.breaches > 0,
      keep: (s) => s.mark === "keep",
      done: (s) => s.mark === "done",
      all: () => true,
    };
    const by: Record<ServiceSort, (a: ServiceSummary, b: ServiceSummary) => number> = {
      mail: (a, b) => b.messages - a.messages,
      space: (a, b) => b.bytes - a.bytes || b.messages - a.messages,
      aliases: (a, b) => b.aliases - a.aliases || b.messages - a.messages,
      recent: (a, b) => b.lastDate - a.lastDate,
      oldest: (a, b) => oldestFirst(a, b) || b.messages - a.messages,
      name: (a, b) => a.name.localeCompare(b.name),
    };
    return p.services.filter(keep[sFilter]).sort(by[sSort]);
  }, [p.services, sFilter, sSort]);

  const aliasRows = useMemo(() => {
    const keep: Record<AliasFilter, (a: AliasSummary) => boolean> = {
      review: (a) => !a.mark,
      leaks: (a) => a.alerts > 0,
      breached: (a) => a.breaches > 0,
      multi: (a) => a.services > 1 && !a.mark,
      off: (a) => a.slEnabled === false,
      unused: () => true,
      done: (a) => a.mark === "done",
      all: () => true,
    };
    // Aliases with no mail come from the alias service's own list; there is nothing to rank them by but the name.
    // Marking one done takes it off this list, the same as everywhere else.
    if (aFilter === "unused") return p.unused.filter((a) => !a.mark).sort((a, b) => a.alias.localeCompare(b.alias));
    const by: Record<AliasSort, (a: AliasSummary, b: AliasSummary) => number> = {
      services: (a, b) => b.services - a.services || b.messages - a.messages,
      mail: (a, b) => b.messages - a.messages,
      space: (a, b) => b.bytes - a.bytes || b.messages - a.messages,
      recent: (a, b) => b.lastDate - a.lastDate,
      oldest: (a, b) => oldestFirst(a, b) || b.messages - a.messages,
      name: (a, b) => a.alias.localeCompare(b.alias),
    };
    // "Done" and "Switched off" are about the alias itself, so they include aliases with no mail.
    const pool = aFilter === "done" || aFilter === "off" || aFilter === "breached" ? [...p.aliases, ...p.unused] : p.aliases;
    return pool.filter(keep[aFilter]).sort(by[aSort]);
  }, [p.aliases, p.unused, aFilter, aSort]);

  useEffect(() => setShown(PAGE), [p.view, sFilter, aFilter, sSort, aSort, p.search]);

  const keys = isServices ? serviceRows.map((r) => r.domain) : aliasRows.map((r) => r.alias);
  // Tell the app what is listed, in order, so "done" can move on to the next one.
  const keyList = keys.join("\n");
  useEffect(() => p.onVisible(keys), [keyList]);
  nav.current = { keys, selected: p.selected, onSelect: p.onSelect };
  // Keep the open item in sight: load its page of the list if needed, then scroll to it.
  useEffect(() => {
    const at = p.selected ? keys.indexOf(p.selected) : -1;
    if (at >= shown) setShown(Math.ceil((at + 1) / PAGE) * PAGE);
  }, [p.selected, keyList]);
  useEffect(() => {
    rowsRef.current?.querySelector(".row.is-selected")?.scrollIntoView({ block: "nearest" });
  }, [p.selected, shown]);
  const total = keys.length;
  const unusedView = !isServices && aFilter === "unused";
  const bySpace = isServices ? sSort === "space" : aSort === "space";
  const allChecked = total > 0 && keys.every((k) => p.checked.has(k));
  const peak = Math.max(1, ...(isServices ? serviceRows : aliasRows).map((r) => r.messages));
  const still = p.services.filter((s) => s.mailAfterUnsubscribe > 0).length;
  const leaking = p.aliases.filter((a) => a.alerts > 0).length;
  const unit = isServices ? "service" : "alias";

  return (
    <section className="list-pane" aria-label={isServices ? "Services" : "Aliases"}>
      <header className="list-head">
        <label className="search">
          <SearchIcon />
          <input ref={searchRef} type="search" value={p.search} placeholder="Search services or aliases"
            onChange={(e) => p.onSearch(e.target.value)} aria-label="Search services or aliases" />
        </label>
        <div className="list-tools">
          <div className="segmented" role="group" aria-label="Group by">
            <button className={isServices ? "is-on" : ""} onClick={() => p.onView("services")}>Services</button>
            <button className={!isServices ? "is-on" : ""} onClick={() => p.onView("aliases")}
              title={leaking ? `${plural(leaking, "alias has", "aliases have")} a new sender. Choose "New senders" to see them.` : undefined}>
              Aliases{leaking > 0 && <span className="dot" aria-label={`${leaking} with a new sender`} />}
            </button>
          </div>
          {isServices ? (
            <>
              <select className="select" value={sFilter} onChange={(e) => setSFilter(e.target.value as ServiceFilter)} aria-label="Show">
                {SERVICE_FILTERS.map(([v, l]) => (
                  <option key={v} value={v}>{v === "still" && still ? `${l} (${still})` : l}</option>
                ))}
              </select>
              <select className="select" value={sSort} onChange={(e) => setSSort(e.target.value as ServiceSort)} aria-label="Sort by">
                <option value="mail">Most mail</option>
                <option value="space">Most space</option>
                <option value="aliases">Most aliases</option>
                <option value="recent">Newest mail</option>
                <option value="oldest">Oldest mail</option>
                <option value="name">Name</option>
              </select>
            </>
          ) : (
            <>
              <select className="select" value={aFilter} onChange={(e) => setAFilter(e.target.value as AliasFilter)} aria-label="Show">
                {ALIAS_FILTERS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
              </select>
              <select className="select" value={aSort} onChange={(e) => setASort(e.target.value as AliasSort)} aria-label="Sort by"
                disabled={unusedView} title={unusedView ? "Aliases with no mail are listed by name" : undefined}>
                <option value="services">Most services</option>
                <option value="mail">Most mail</option>
                <option value="space">Most space</option>
                <option value="recent">Newest mail</option>
                <option value="oldest">Oldest mail</option>
                <option value="name">Name</option>
              </select>
            </>
          )}
        </div>
      </header>

      <div className="list-summary">
        <label className="check" title="Select all shown">
          <input type="checkbox" checked={allChecked} disabled={!total}
            onChange={(e) => p.onCheck(keys, e.target.checked)} aria-label="Select all shown" />
        </label>
        {unusedView ? (
          <span>{plural(total, "alias", "aliases")} with no mail in the folders scanned</span>
        ) : p.stats && (
          <span>
            {plural(p.stats.messages, "email")} from {plural(p.stats.services, "service")} to {plural(p.stats.aliases, "address", "addresses")}
            {p.stats.bytes > 0 && <span className="weight">{size(p.stats.bytes)}</span>}
          </span>
        )}
      </div>
      {bySpace && !unusedView && p.stats && p.stats.messages > 0 && p.stats.bytes === 0 && (
        <p className="list-note">Sizes are read during the next check for new mail.</p>
      )}

      <ul className="rows" ref={rowsRef}>
        {isServices && serviceRows.slice(0, shown).map((s) => {
          const done = s.unsubscribedAliases >= s.aliases && s.aliases > 0;
          return (
            <li key={s.domain} className={`row ${p.selected === s.domain ? "is-selected" : ""}`}>
              <label className="check">
                <input type="checkbox" checked={p.checked.has(s.domain)}
                  onChange={(e) => p.onCheck([s.domain], e.target.checked)} aria-label={`Select ${s.name}`} />
              </label>
              <button className="row-main" onClick={() => p.onSelect(s.domain)}>
                <Monogram name={s.name} domain={s.domain} />
                <span className="row-text">
                  <span className="row-name">
                    <span className="row-title">{s.name}</span>
                    {s.aliases > 1 && <span className="tag tag-alias">{s.aliases} aliases</span>}
                    {s.mailAfterUnsubscribe > 0
                      ? <span className="tag tag-warn">Still mailing</span>
                      : done && <span className="tag tag-done">Unsubscribed</span>}
                    {s.breaches > 0 && <span className="tag tag-breach" title="This service had a data breach">Breached</span>}
                    {s.mark === "keep" && <span className="tag tag-done">Kept</span>}
                    {s.mark === "done" && <span className="tag tag-done">Done</span>}
                  </span>
                  <span className="row-sub">
                    {s.domain}, {sSort === "oldest" && s.firstDate ? `oldest ${day(s.firstDate, true)}`
                      : sSort === "space" && s.bytes ? size(s.bytes) : `last ${day(s.lastDate, true)}`}
                  </span>
                </span>
                <Count value={s.messages} peak={peak} />
              </button>
            </li>
          );
        })}
        {!isServices && aliasRows.slice(0, shown).map((a) => {
          const [local, host] = splitAddress(a.alias);
          return (
            <li key={a.alias} className={`row ${p.selected === a.alias ? "is-selected" : ""}`}>
              <label className="check">
                <input type="checkbox" checked={p.checked.has(a.alias)}
                  onChange={(e) => p.onCheck([a.alias], e.target.checked)} aria-label={`Select ${a.alias}`} />
              </label>
              <button className="row-main" onClick={() => p.onSelect(a.alias)}>
                <span className="mono mono-alias" aria-hidden="true">@</span>
                <span className="row-text">
                  <span className="row-name">
                    <span className="row-title row-addr"><strong>{local}</strong>{host}</span>
                  </span>
                  <span className="row-sub">
                    {a.slNote && <span className="row-note">{a.slNote}</span>}
                    {a.alerts > 0 && <span className="tag tag-warn" title="A new sender started writing to this alias">New sender</span>}
                    {a.breaches > 0 && (
                      <span className="tag tag-breach" title="This address was found in a data breach">
                        {a.breaches === 1 ? "In a breach" : `In ${a.breaches} breaches`}
                      </span>
                    )}
                    {a.services > 1 && <span className="tag tag-alias">{a.services} services</span>}
                    {a.slEnabled === false && <span className="tag tag-off">Alias off</span>}
                    {a.mark === "done" && <span className="tag tag-done">Done</span>}
                    {a.messages === 0 ? (a.aliasService === "addy" ? "addy.io, no mail found" : "SimpleLogin, no mail found") : (
                      <>
                        {a.services === 1 ? "1 service, " : ""}
                        {aSort === "oldest" && a.firstDate ? `oldest ${day(a.firstDate, true)}`
                          : aSort === "space" && a.bytes ? size(a.bytes) : `last ${day(a.lastDate, true)}`}
                      </>
                    )}
                  </span>
                </span>
                {a.messages > 0 && <Count value={a.messages} peak={peak} />}
              </button>
            </li>
          );
        })}
        {total > shown && (
          <li className="more">
            <button className="btn btn-quiet" onClick={() => setShown(shown + PAGE)}>
              Show {n(Math.min(PAGE, total - shown))} more
            </button>
          </li>
        )}
        {!total && (
          <li className="empty-rows">
            {p.search
              ? `Nothing matches "${p.search}".`
              : isServices && sFilter === "review" && p.services.length
                ? "Nothing left to review. Every service is marked kept or done."
              : unusedView
                ? p.linked
                  ? "Every alias your alias services list has mail here. Refresh the alias list under Alias services if that seems out of date."
                  : "Link SimpleLogin or addy.io in the sidebar to see aliases that never receive mail."
              : !isServices && aFilter === "leaks"
                ? "No alias has picked up a new sender. After each check for new mail, any that did are listed here."
              : aFilter === "breached" && !isServices
                ? "No address has been found in a breach. Add a Have I Been Pwned key in the sidebar to check them."
              : isServices && sFilter === "breached"
                ? "None of these services is on the breach list. Download the list under Have I Been Pwned in the sidebar."
              : !isServices && aFilter === "review" && p.aliases.length
                ? "Nothing left to review. Every alias is marked done."
              : !isServices && aFilter !== "all" && aFilter !== "review"
                ? "No aliases match this filter."
                : isServices && sFilter !== "all" && sFilter !== "review"
                  ? "No services match this filter."
                  : "Nothing here yet. Check for new mail to fill this list."}
          </li>
        )}
      </ul>

      {p.checked.size > 0 && (
        <div className="bulk" role="region" aria-label="Selection">
          <div className="bulk-top">
            <span className="bulk-count">{plural(p.checked.size, unit, isServices ? "services" : "aliases")} selected</span>
            <button className="btn btn-quiet btn-small" onClick={() => p.onCheck([...p.checked], false)}>Clear</button>
          </div>
          <div className="bulk-actions">
            {p.checkedEmails > 0 && <button className="btn btn-small" onClick={p.onUnsubscribeChecked}>Unsubscribe</button>}
            {p.aliasesOn > 0 && (
              <button className="btn btn-small" onClick={p.onAliasesOffChecked}
                title="Switch the aliases off at your alias service instead of unsubscribing">
                Turn off {plural(p.aliasesOn, "alias", "aliases")}
              </button>
            )}
            {p.describable > 0 && (
              <button className="btn btn-small" onClick={p.onDescribeChecked}
                title="Write a description on these aliases at your alias service">Describe</button>
            )}
            {p.checkedEmails > 0 && <button className="btn btn-small btn-danger" onClick={p.onDeleteChecked}>Move to Trash</button>}
            {!isServices && <button className="btn btn-small" onClick={() => p.onMarkChecked("done")}>Done</button>}
            {!isServices && p.canCheckBreaches && (
              <button className="btn btn-small" onClick={p.onCheckBreachesChecked}
                title="Ask Have I Been Pwned whether these addresses appear in a known breach">Check for breaches</button>
            )}
            {!isServices && p.deletable > 0 && (
              <button className="btn btn-small btn-danger" onClick={p.onDeleteAliasesChecked}
                title="Delete these aliases at your alias service. They stop receiving mail for good.">
                Delete {plural(p.deletable, "alias", "aliases")}
              </button>
            )}
            {isServices && (
              <>
                <button className="btn btn-small" onClick={() => p.onMarkChecked("keep")}>Keep</button>
                <button className="btn btn-small" onClick={() => p.onMarkChecked("done")}>Done</button>
                {p.checked.size > 1 && <button className="btn btn-small" onClick={p.onMergeChecked}>Merge</button>}
              </>
            )}
          </div>
        </div>
      )}
    </section>
  );
}

function Count({ value, peak }: { value: number; peak: number }) {
  return (
    <span className="row-count">
      {n(value)}
      <span className="bar"><span style={{ width: `${Math.max(3, (value / peak) * 100)}%` }} /></span>
    </span>
  );
}
