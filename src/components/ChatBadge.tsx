import React from 'react';
import type { ChatBadge as ChatBadgeType } from '../types';

interface ChatBadgeProps {
  badge: ChatBadgeType;
}

const BASE =
  'inline-flex items-center justify-center h-4 min-w-4 px-0.5 rounded-[3px] text-[9px] font-black leading-none select-none shrink-0';

/** Kick-style SVG badges: colours mirror the original chat badge palette. */
export const ChatBadge: React.FC<ChatBadgeProps> = ({ badge }) => {
  const type = (badge.type || '').toLowerCase();
  const title = badge.text || type;
  const count = badge.count ?? null;

  if (type === 'subscriber') {
    return (
      <span
        title={count ? `Abone · ${count} ay` : 'Abone'}
        className={`${BASE} bg-[#1f6f4a] text-[#b8ffd9] border border-[#60E0B1]/50`}
      >
        {count && count > 0 ? `${count}M` : 'SUB'}
      </span>
    );
  }

  if (type === 'sub_gifter') {
    return (
      <span
        title={count ? `Hediye abone · ${count}` : 'Hediye abone'}
        className={`${BASE} bg-[#6b3fa0] text-white border border-[#b98cff]/50`}
      >
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M2 6h12v2H2zM3 9h10v5H3zM7 6h2v8H7z" />
          <path d="M8 6S6.5 2 4.8 2.6C3.4 3.1 4 6 8 6zm0 0s1.5-4 3.2-3.4C12.6 3.1 12 6 8 6z" />
        </svg>
      </span>
    );
  }

  const palette: Record<string, { bg: string; fg: string; icon: React.ReactNode; label: string }> = {
    broadcaster: {
      bg: '#b91c1c',
      fg: '#fff',
      label: 'Yayıncı',
      icon: (
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M2 4h12v8H2z" opacity=".25" />
          <path d="M8 3l1.6 3.3 3.6.5-2.6 2.5.6 3.6L8 11.2 4.8 12.9l.6-3.6L2.8 6.8l3.6-.5z" />
        </svg>
      ),
    },
    moderator: {
      bg: '#1d4ed8',
      fg: '#fff',
      label: 'Moderatör',
      icon: (
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M11.6 2.2l2.2 2.2-7 7-2.9.7.7-2.9zM2 13h12v1.4H2z" />
        </svg>
      ),
    },
    vip: {
      bg: '#7c3aed',
      fg: '#fff',
      label: 'VIP',
      icon: (
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M8 2l2.2 3.9L14.5 7 8 14 1.5 7l4.3-1.1z" />
        </svg>
      ),
    },
    founder: {
      bg: '#a16207',
      fg: '#fff',
      label: 'Kurucu',
      icon: (
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M3 3l3 3 2-3 2 3 3-3v8H3z" />
        </svg>
      ),
    },
    og: {
      bg: '#0f766e',
      fg: '#fff',
      label: 'OG',
      icon: (
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M8 2l5 2v4c0 3-2.2 5-5 6-2.8-1-5-3-5-6V4z" />
        </svg>
      ),
    },
    verified: {
      bg: '#1d9bf0',
      fg: '#fff',
      label: 'Onaylı',
      icon: (
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M8 1l2 1.6 2.5-.2.6 2.4 2 1.5-1 2.3 1 2.3-2 1.5-.6 2.4-2.5-.2L8 15l-2-1.6-2.5.2-.6-2.4-2-1.5 1-2.3-1-2.3 2-1.5.6-2.4L6.5 2z" />
          <path d="M4.8 8.2l1.8 1.8 3.8-3.8" stroke="#1d9bf0" strokeWidth="1.4" fill="none" />
        </svg>
      ),
    },
    staff: {
      bg: '#374151',
      fg: '#fff',
      label: 'Staff',
      icon: (
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M8 2l5 2v5c0 2.5-2 4-5 5-3-1-5-2.5-5-5V4z" />
        </svg>
      ),
    },
    bot: {
      bg: '#4b5563',
      fg: '#fff',
      label: 'Bot',
      icon: (
        <svg viewBox="0 0 16 16" className="w-3 h-3" fill="currentColor" aria-hidden>
          <path d="M4 6h8v6H4zM7 3h2v3H7zM2 8h2v2H2zm10 0h2v2h-2z" />
        </svg>
      ),
    },
  };

  const style = palette[type] ?? { bg: '#374151', fg: '#e5e7eb', label: title, icon: null };

  return (
    <span
      title={title || style.label}
      className={BASE}
      style={{ backgroundColor: style.bg, color: style.fg, border: '1px solid rgba(255,255,255,0.18)' }}
    >
      {style.icon}
    </span>
  );
};
