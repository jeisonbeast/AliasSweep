import type { ReactNode } from "react";

function Icon({ children, size = 16 }: { children: ReactNode; size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor"
      strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {children}
    </svg>
  );
}

export const SearchIcon = () => <Icon><circle cx="7" cy="7" r="4.5" /><path d="m10.5 10.5 3 3" /></Icon>;
export const SyncIcon = () => <Icon><path d="M13.5 8a5.5 5.5 0 0 1-9.6 3.7M2.5 8a5.5 5.5 0 0 1 9.6-3.7" /><path d="M12.5 1.8v2.7H9.8M3.5 14.2v-2.7h2.7" /></Icon>;
export const PlusIcon = () => <Icon><path d="M8 3v10M3 8h10" /></Icon>;
export const TrashIcon = () => <Icon><path d="M2.5 4.5h11M6 4.5V3a.5.5 0 0 1 .5-.5h3a.5.5 0 0 1 .5.5v1.5M4 4.5l.6 8a1 1 0 0 0 1 1h4.8a1 1 0 0 0 1-1l.6-8" /></Icon>;
export const ChevronIcon = () => <Icon><path d="m6 3.5 4.5 4.5L6 12.5" /></Icon>;
export const CheckIcon = () => <Icon><path d="m3 8.5 3.2 3L13 4.5" /></Icon>;
export const CloseIcon = () => <Icon><path d="m4 4 8 8M12 4l-8 8" /></Icon>;
export const InboxIcon = () => <Icon><path d="M2 9.5 3.8 3.7a1 1 0 0 1 1-.7h6.4a1 1 0 0 1 1 .7L14 9.5v2.5a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z" /><path d="M2 9.5h3.5l.8 1.5h3.4l.8-1.5H14" /></Icon>;
export const StackIcon = () => <Icon><path d="m8 2 6 3-6 3-6-3z" /><path d="m2 8 6 3 6-3M2 11l6 3 6-3" /></Icon>;
export const MaskIcon = () => <Icon><path d="M2 5.5c2-1 4-1 6 0 2-1 4-1 6 0 0 3.5-1.5 5.5-3.5 5.5-1 0-1.7-.7-2.5-.7s-1.5.7-2.5.7C3.5 11 2 9 2 5.5z" /><path d="M5 7.5h1M10 7.5h1" /></Icon>;
export const GearIcon = () => <Icon><circle cx="8" cy="8" r="2" /><path d="M8 1.800v1.700M8 12.5v1.700M1.800 8h1.700M12.5 8h1.700M3.600 3.600l1.200 1.200M11.200 11.200l1.200 1.200M3.600 12.400l1.200-1.200M11.200 4.800l1.200-1.200" /></Icon>;
export const ShieldIcon = () => <Icon><path d="M8 1.8 2.8 3.7v3.9c0 3.1 2.1 5.4 5.2 6.6 3.1-1.2 5.2-3.5 5.2-6.6V3.7L8 1.8Z" /><path d="m5.8 8 1.6 1.6 2.9-3.1" /></Icon>;
export const CopyIcon = () => <Icon><rect x="5.5" y="5.5" width="8" height="8" rx="1.5" /><path d="M10.5 5.5V4a1.5 1.5 0 0 0-1.5-1.5H4A1.5 1.5 0 0 0 2.5 4v5A1.5 1.5 0 0 0 4 10.5h1.5" /></Icon>;
export const ListIcon = () => <Icon><path d="M5.5 4h8M5.5 8h8M5.5 12h8" /><path d="M2.5 4h.01M2.5 8h.01M2.5 12h.01" /></Icon>;
