import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  MessageSquare,
  X,
  Trash2,
  ArrowDown,
  RefreshCw,
  Send,
  Smile,
  Reply,
  LogIn,
  Loader2,
  Search,
  Palette,
  Lock,
  Unlock,
  Move,
} from 'lucide-react';
import { useAppStore } from '../store/appStore';
import { tauriApi } from '../lib/tauri';
import { ChatBadge } from './ChatBadge';
import type { KickEmote } from '../types';

interface ReplyTarget {
  id: string;
  username: string;
  content: string;
}

interface FloatingChatRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

const EMOTE_TOKEN = /\[emote:(\d+):([^\]]+)\]/g;
const EMOTE_HTML = /<img[^>]+src="([^"]+)"[^>]*alt="([^"]*)"[^>]*>/g;
const RECENTS_KEY = 'ldkw_recent_emotes';
const CHAT_WIDTH_KEY = 'ldkw_chat_width';
const CHAT_FONT_KEY = 'ldkw_chat_font_size';
const FS_RECT_KEY = 'ldkw_fs_chat_rect';

const MIN_CHAT_WIDTH = 260;
const MAX_CHAT_WIDTH = 620;
const DEFAULT_CHAT_WIDTH = 350;

const MIN_FONT_SIZE = 11;
const MAX_FONT_SIZE = 20;
const DEFAULT_FONT_SIZE = 13;

const MIN_FS_WIDTH = 220;
const MAX_FS_WIDTH = 760;
const MIN_FS_HEIGHT = 170;

const NICK_COLORS = [
  '#FF0000', '#0000FF', '#00FF00', '#B22222', '#FF7F50', '#9ACD32', '#FF4500',
  '#2E8B57', '#DAA520', '#D2691E', '#5F9EA0', '#1E90FF', '#FF69B4', '#8A2BE2',
];

const FALLBACK_EMOTES: KickEmote[] = [
  { id: '37226', name: 'KEKW', category: 'Global' },
  { id: '1730760', name: 'emojiCrave', category: 'Emoji' },
  { id: '5354318', name: 'kaoriloluzgun', category: 'Channel' },
  { id: '5748113', name: 'collectiblesnt', category: 'Collectibles' },
];

function loadSavedNumber(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    const val = Number(raw);
    if (!Number.isFinite(val)) return fallback;
    return Math.min(max, Math.max(min, Math.round(val)));
  } catch {
    return fallback;
  }
}

function clampFloatingRect(rect: FloatingChatRect): FloatingChatRect {
  const vw = typeof window !== 'undefined' ? Math.max(320, window.innerWidth) : 1280;
  const vh = typeof window !== 'undefined' ? Math.max(240, window.innerHeight) : 720;
  const width = Math.min(Math.min(MAX_FS_WIDTH, vw - 24), Math.max(MIN_FS_WIDTH, rect.width));
  const height = Math.min(Math.max(MIN_FS_HEIGHT, vh - 32), Math.max(MIN_FS_HEIGHT, rect.height));
  const x = Math.min(Math.max(8, rect.x), Math.max(8, vw - width - 8));
  const y = Math.min(Math.max(8, rect.y), Math.max(8, vh - height - 8));
  return {
    x: Math.round(x),
    y: Math.round(y),
    width: Math.round(width),
    height: Math.round(height),
  };
}

function loadSavedFsRect(): FloatingChatRect {
  const vw = typeof window !== 'undefined' ? window.innerWidth : 1280;
  const vh = typeof window !== 'undefined' ? window.innerHeight : 720;
  const fallback: FloatingChatRect = {
    x: Math.max(16, vw - 376),
    y: Math.max(24, Math.round((vh - 460) / 2)),
    width: 356,
    height: Math.min(460, Math.max(MIN_FS_HEIGHT, vh - 80)),
  };
  try {
    const raw = localStorage.getItem(FS_RECT_KEY);
    if (!raw) return clampFloatingRect(fallback);
    const parsed = JSON.parse(raw) as Partial<FloatingChatRect>;
    if (
      typeof parsed.x === 'number' &&
      typeof parsed.y === 'number' &&
      typeof parsed.width === 'number' &&
      typeof parsed.height === 'number'
    ) {
      return clampFloatingRect({
        x: parsed.x,
        y: parsed.y,
        width: parsed.width,
        height: parsed.height,
      });
    }
    return clampFloatingRect(fallback);
  } catch {
    return clampFloatingRect(fallback);
  }
}

const EmoteImage: React.FC<{
  id: string;
  name: string;
  sizePx?: number;
  className?: string;
}> = ({ id, name, sizePx = 22, className }) => {
  const [src, setSrc] = useState(`https://files.kick.com/emotes/${id}/fullsize`);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setSrc(`https://files.kick.com/emotes/${id}/fullsize`);
    setFailed(false);
  }, [id]);

  useEffect(() => {
    if (!failed) return;
    let cancelled = false;
    void tauriApi
      .fetchEmoteImage(id)
      .then((dataUrl) => {
        if (!cancelled) setSrc(dataUrl);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [failed, id]);

  return (
    <img
      src={src}
      alt={name}
      title={name}
      loading="lazy"
      referrerPolicy="no-referrer"
      onError={() => setFailed(true)}
      style={className ? undefined : { height: `${sizePx}px`, width: 'auto' }}
      className={className || 'inline-block mx-0.5 align-middle select-none'}
    />
  );
};

function renderMessageWithEmotes(content: string, emotePx: number): React.ReactNode[] {
  const nodes: React.ReactNode[] = [];
  const pattern = new RegExp(`${EMOTE_TOKEN.source}|${EMOTE_HTML.source}`, 'g');
  let lastIndex = 0;
  let key = 0;

  for (const match of content.matchAll(pattern)) {
    const index = match.index ?? 0;
    if (index > lastIndex) {
      nodes.push(<span key={`t-${key++}`}>{content.slice(lastIndex, index)}</span>);
    }
    if (match[1]) {
      nodes.push(<EmoteImage key={`e-${key++}`} id={match[1]} name={match[2]} sizePx={emotePx} />);
    } else if (match[3]) {
      const name = match[4] || 'emote';
      const idMatch = /\/emotes\/(\d+)\//.exec(match[3]);
      if (idMatch) {
        nodes.push(<EmoteImage key={`e-${key++}`} id={idMatch[1]} name={name} sizePx={emotePx} />);
      }
    }
    lastIndex = index + match[0].length;
  }

  if (lastIndex < content.length) {
    nodes.push(<span key={`t-${key++}`}>{content.slice(lastIndex)}</span>);
  }
  return nodes;
}

export const ChatDrawer: React.FC = () => {
  const isChatDrawerOpen = useAppStore((s) => s.isChatDrawerOpen);
  const toggleChatDrawer = useAppStore((s) => s.toggleChatDrawer);
  const isFullscreen = useAppStore((s) => s.isFullscreen);
  const activeChatChannel = useAppStore((s) => s.activeChatChannel);
  const isChatConnected = useAppStore((s) => s.isChatConnected);
  const chatMessages = useAppStore((s) => s.chatMessages);
  const clearChat = useAppStore((s) => s.clearChat);
  const connectChat = useAppStore((s) => s.connectChat);
  const activeChannel = useAppStore((s) => s.activeChannel);
  const activeChatroomId = useAppStore((s) => s.activeChatroomId);
  const isPlaying = useAppStore((s) => s.isPlaying);
  const kickProfile = useAppStore((s) => s.kickProfile);
  const kickEmotes = useAppStore((s) => s.kickEmotes);
  const loadKickEmotes = useAppStore((s) => s.loadKickEmotes);
  const openKickLogin = useAppStore((s) => s.openKickLogin);
  const addOptimisticMessage = useAppStore((s) => s.addOptimisticMessage);
  const kickChatColor = useAppStore((s) => s.kickChatColor);
  const setKickChatColor = useAppStore((s) => s.setKickChatColor);

  // Resizable docked chat width, configurable font size, and fullscreen floating overlay geometry
  const [chatWidth, setChatWidth] = useState<number>(() =>
    loadSavedNumber(CHAT_WIDTH_KEY, DEFAULT_CHAT_WIDTH, MIN_CHAT_WIDTH, MAX_CHAT_WIDTH)
  );
  const [isResizingDocked, setIsResizingDocked] = useState(false);
  const [chatFontSize, setChatFontSize] = useState<number>(() =>
    loadSavedNumber(CHAT_FONT_KEY, DEFAULT_FONT_SIZE, MIN_FONT_SIZE, MAX_FONT_SIZE)
  );
  const [fsRect, setFsRect] = useState<FloatingChatRect>(loadSavedFsRect);
  const [isFsLocked, setIsFsLocked] = useState(false);

  const [autoScroll, setAutoScroll] = useState(true);
  const [unreadCount, setUnreadCount] = useState(0);
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [replyTo, setReplyTo] = useState<ReplyTarget | null>(null);
  const [emoteOpen, setEmoteOpen] = useState(false);
  const [identityOpen, setIdentityOpen] = useState(false);
  const [emoteQuery, setEmoteQuery] = useState('');
  const [emoteTab, setEmoteTab] = useState<'recent' | 'channel' | 'global' | 'chat'>('channel');
  const [recents, setRecents] = useState<string[]>(() => {
    try {
      return JSON.parse(localStorage.getItem(RECENTS_KEY) || '[]');
    } catch {
      return [];
    }
  });
  const [errorText, setErrorText] = useState('');

  const scrollRef = useRef<HTMLDivElement>(null);
  const lastCountRef = useRef(0);
  const fsRectRef = useRef(fsRect);
  fsRectRef.current = fsRect;
  const chatWidthRef = useRef(chatWidth);
  chatWidthRef.current = chatWidth;

  const updateFontSize = (delta: number) => {
    setChatFontSize((prev) => {
      const next = Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, prev + delta));
      try {
        localStorage.setItem(CHAT_FONT_KEY, String(next));
      } catch {
        /* ignore storage quota error */
      }
      return next;
    });
  };

  // Clamp floating overlay inside window bounds on display/fullscreen resize
  useEffect(() => {
    if (!isFullscreen) return;
    setFsRect((prev) => clampFloatingRect(prev));
    const onResize = () => {
      setFsRect((prev) => clampFloatingRect(prev));
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, [isFullscreen]);

  useEffect(() => {
    const previous = lastCountRef.current;
    lastCountRef.current = chatMessages.length;
    if (autoScroll && scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
      if (unreadCount !== 0) setUnreadCount(0);
      return;
    }
    if (chatMessages.length > previous) {
      setUnreadCount((value) => value + (chatMessages.length - previous));
    }
  }, [chatMessages, autoScroll, unreadCount]);

  // Keep pinned to bottom when transitioning between docked <-> fullscreen <-> locked
  useEffect(() => {
    if (autoScroll && scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [isFullscreen, isFsLocked, autoScroll]);

  useEffect(() => {
    const slug = activeChatChannel || activeChannel?.channel_name;
    if (!slug) return;
    void loadKickEmotes(slug);
  }, [activeChatChannel, activeChannel?.channel_name, loadKickEmotes]);

  useEffect(() => {
    setReplyTo(null);
    setErrorText('');
    setUnreadCount(0);
    setAutoScroll(true);
  }, [activeChannel?.channel_name, activeChatroomId]);

  const observedEmotes = useMemo(() => {
    const found = new Map<string, KickEmote>();
    for (const msg of chatMessages) {
      for (const match of msg.message.matchAll(/\[emote:(\d+):([^\]]+)\]/g)) {
        const name = match[2];
        if (!found.has(name.toLowerCase())) {
          found.set(name.toLowerCase(), { id: match[1], name, category: 'Chat' });
        }
      }
    }
    return [...found.values()];
  }, [chatMessages]);

  const emoteLibrary = useMemo(() => {
    const merged = new Map<string, KickEmote>();
    for (const emote of [...kickEmotes, ...FALLBACK_EMOTES, ...observedEmotes]) {
      const key = `${emote.id}:${emote.name.toLowerCase()}`;
      if (!merged.has(key)) merged.set(key, emote);
    }
    return [...merged.values()];
  }, [kickEmotes, observedEmotes]);

  const tabEmotes = useMemo(() => {
    const list = (() => {
      switch (emoteTab) {
        case 'channel':
          return emoteLibrary.filter((e) => e.category === 'Channel');
        case 'global':
          return emoteLibrary.filter((e) => e.category !== 'Channel' && e.category !== 'Chat');
        case 'chat':
          return observedEmotes;
        case 'recent':
          return recents
            .map((id) => emoteLibrary.find((e) => e.id === id))
            .filter((e): e is KickEmote => Boolean(e));
        default:
          return emoteLibrary;
      }
    })();
    const query = emoteQuery.trim().toLowerCase();
    if (!query) return list;
    return list.filter((e) => e.name.toLowerCase().includes(query));
  }, [emoteTab, emoteLibrary, observedEmotes, recents, emoteQuery]);

  const rememberEmote = (id: string) => {
    setRecents((previous) => {
      const next = [id, ...previous.filter((item) => item !== id)].slice(0, 24);
      try {
        localStorage.setItem(RECENTS_KEY, JSON.stringify(next));
      } catch {
        /* storage full: recents are cosmetic */
      }
      return next;
    });
  };

  const handleScroll = () => {
    if (!scrollRef.current) return;
    const { scrollTop, scrollHeight, clientHeight } = scrollRef.current;
    setAutoScroll(scrollHeight - scrollTop - clientHeight < 60);
  };

  const scrollToBottom = () => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
      setAutoScroll(true);
      setUnreadCount(0);
    }
  };

  const insertEmote = (id: string, name: string) => {
    rememberEmote(id);
    setDraft((value) => `${value}${value && !value.endsWith(' ') ? ' ' : ''}[emote:${id}:${name}] `);
  };

  const handleSend = async () => {
    const text = draft.trim();
    if (!text || sending) return;
    if (!kickProfile) {
      void openKickLogin();
      return;
    }
    if (!activeChatroomId) {
      setErrorText('Sohbet odası henüz hazır değil, kanal açıldığında tekrar deneyin.');
      return;
    }

    setSending(true);
    setErrorText('');
    try {
      const formatted = await tauriApi.kickFormatMessage(text, kickEmotes);
      await tauriApi.kickSendMessage(
        activeChatroomId,
        formatted,
        replyTo
          ? {
              id: replyTo.id,
              content: replyTo.content,
              senderId: '',
              senderUsername: replyTo.username,
            }
          : null
      );
      addOptimisticMessage(kickProfile.username, formatted);
      setDraft('');
      setReplyTo(null);
      setEmoteOpen(false);
    } catch (err: unknown) {
      setErrorText(err instanceof Error ? err.message : String(err));
    } finally {
      setSending(false);
    }
  };

  // Drag left edge to resize docked sidebar chat width smoothly using rAF
  const startDockedResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const initialWidth = chatWidthRef.current;
    let rafId: number | null = null;
    let latestX = startX;

    setIsResizingDocked(true);
    document.body.style.cursor = 'ew-resize';

    const onMove = (moveEvent: MouseEvent) => {
      latestX = moveEvent.clientX;
      if (rafId !== null) return;
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        const delta = startX - latestX;
        const clamped = Math.min(
          MAX_CHAT_WIDTH,
          Math.max(MIN_CHAT_WIDTH, Math.round(initialWidth + delta))
        );
        setChatWidth(clamped);
      });
    };

    const onUp = () => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      setIsResizingDocked(false);
      document.body.style.cursor = '';
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      try {
        localStorage.setItem(CHAT_WIDTH_KEY, String(chatWidthRef.current));
      } catch {
        /* ignore storage quota error */
      }
    };

    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  // Drag or resize floating transparent chat in fullscreen mode (rAF throttled, zero stream impact)
  const startFloatingInteraction = (
    mode: 'move' | 'e' | 'w' | 's' | 'n' | 'se' | 'sw',
    e: React.MouseEvent
  ) => {
    if (isFsLocked) return;
    e.preventDefault();
    e.stopPropagation();

    const startX = e.clientX;
    const startY = e.clientY;
    const startRect = { ...fsRectRef.current };
    let rafId: number | null = null;
    let latestX = startX;
    let latestY = startY;

    const cursorMap: Record<typeof mode, string> = {
      move: 'move',
      e: 'ew-resize',
      w: 'ew-resize',
      s: 'ns-resize',
      n: 'ns-resize',
      se: 'nwse-resize',
      sw: 'nesw-resize',
    };
    document.body.style.cursor = cursorMap[mode];

    const onMove = (moveEvent: MouseEvent) => {
      latestX = moveEvent.clientX;
      latestY = moveEvent.clientY;
      if (rafId !== null) return;
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        const dx = latestX - startX;
        const dy = latestY - startY;
        const next: FloatingChatRect = { ...startRect };

        if (mode === 'move') {
          next.x = startRect.x + dx;
          next.y = startRect.y + dy;
        } else {
          if (mode.includes('e')) {
            next.width = Math.max(MIN_FS_WIDTH, startRect.width + dx);
          }
          if (mode.includes('s')) {
            next.height = Math.max(MIN_FS_HEIGHT, startRect.height + dy);
          }
          if (mode.includes('w')) {
            const maxLeftShift = startRect.width - MIN_FS_WIDTH;
            const appliedDx = Math.min(dx, maxLeftShift);
            next.x = startRect.x + appliedDx;
            next.width = startRect.width - appliedDx;
          }
          if (mode === 'n') {
            const maxTopShift = startRect.height - MIN_FS_HEIGHT;
            const appliedDy = Math.min(dy, maxTopShift);
            next.y = startRect.y + appliedDy;
            next.height = startRect.height - appliedDy;
          }
        }

        setFsRect(clampFloatingRect(next));
      });
    };

    const onUp = () => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      document.body.style.cursor = '';
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      try {
        localStorage.setItem(FS_RECT_KEY, JSON.stringify(fsRectRef.current));
      } catch {
        /* ignore storage quota error */
      }
    };

    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  if (!isChatDrawerOpen || !isPlaying || !activeChannel) return null;

  const emoteSizePx = Math.round(chatFontSize * 1.65);
  const timeFontSizePx = Math.max(10, chatFontSize - 2);

  // Fullscreen Floating Background-Free Chat Mode
  if (isFullscreen) {
    return (
      <div
        onDoubleClick={(e) => e.stopPropagation()}
        style={{
          left: `${fsRect.x}px`,
          top: `${fsRect.y}px`,
          width: `${fsRect.width}px`,
          height: `${fsRect.height}px`,
        }}
        className={`fixed z-40 flex flex-col select-none rounded-2xl transition-colors duration-150 ${
          isFsLocked
            ? 'bg-transparent border border-transparent pointer-events-none'
            : 'bg-black/20 backdrop-blur-[2px] border border-white/25 hover:border-[#60E0B1]/70 shadow-[0_8px_32px_rgba(0,0,0,0.45)]'
        }`}
      >
        {/* Unlocked Drag & Control Header vs Locked Subtle Unlock Pill */}
        {isFsLocked ? (
          <div className="flex justify-end px-1 pt-1 shrink-0">
            <button
              onClick={() => setIsFsLocked(false)}
              title="Sohbet kilidini aç (taşı & boyutlandır)"
              className="pointer-events-auto inline-flex items-center gap-1 px-2 py-1 rounded-lg bg-black/55 hover:bg-black/85 border border-white/20 hover:border-[#60E0B1]/70 text-[10px] font-bold text-slate-200 hover:text-[#60E0B1] opacity-40 hover:opacity-100 transition-all shadow-md"
            >
              <Lock className="w-3 h-3" />
              <span>Kilidi Aç</span>
            </button>
          </div>
        ) : (
          <div
            onMouseDown={(e) => startFloatingInteraction('move', e)}
            className="h-9 px-2.5 bg-black/60 backdrop-blur-sm border-b border-white/15 rounded-t-2xl flex items-center justify-between gap-2 shrink-0 cursor-move"
          >
            <div className="flex items-center gap-1.5 min-w-0">
              <Move className="w-3.5 h-3.5 text-[#60E0B1] shrink-0" />
              <span className="text-[11px] font-bold text-white truncate">
                {activeChatChannel || 'Sohbet'}
              </span>
              <span
                className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                  isChatConnected ? 'bg-[#60E0B1]' : 'bg-amber-400'
                }`}
              />
            </div>

            <div
              onMouseDown={(e) => e.stopPropagation()}
              className="flex items-center gap-1 shrink-0"
            >
              <button
                onClick={() => updateFontSize(-1)}
                disabled={chatFontSize <= MIN_FONT_SIZE}
                title="Yazı boyutunu küçült"
                className="px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 disabled:opacity-40 text-[10px] font-bold text-slate-100 transition-colors"
              >
                A-
              </button>
              <span className="text-[10px] font-mono text-slate-300 w-7 text-center">
                {chatFontSize}
              </span>
              <button
                onClick={() => updateFontSize(1)}
                disabled={chatFontSize >= MAX_FONT_SIZE}
                title="Yazı boyutunu büyüt"
                className="px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 disabled:opacity-40 text-[10px] font-bold text-slate-100 transition-colors"
              >
                A+
              </button>

              <button
                onClick={() => setIsFsLocked(true)}
                title="Konumu ve boyutu kilitle (çerçeveyi gizle)"
                className="ml-1 inline-flex items-center gap-1 px-2 py-0.5 rounded bg-[#247553]/80 hover:bg-[#2E9167] text-white text-[10px] font-bold border border-[#60E0B1]/50 transition-colors"
              >
                <Unlock className="w-3 h-3" />
                <span>Kilitle</span>
              </button>

              <button
                onClick={() => toggleChatDrawer(false)}
                title="Sohbeti Gizle"
                className="p-1 rounded text-slate-300 hover:text-white hover:bg-white/15 transition-colors"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        )}

        {/* Background-free transparent messages overlay */}
        <div
          ref={scrollRef}
          onScroll={handleScroll}
          className={`flex-1 px-2 py-1.5 space-y-1.5 ${
            isFsLocked
              ? 'overflow-hidden pointer-events-none'
              : 'overflow-y-auto custom-scrollbar pointer-events-auto'
          }`}
        >
          {chatMessages.map((msg) => (
            <div
              key={msg.id}
              style={{ fontSize: `${chatFontSize}px` }}
              className="leading-snug break-words px-2 py-0.5 rounded-md bg-black/25 [text-shadow:0_1px_2px_rgba(0,0,0,1),0_0_8px_rgba(0,0,0,0.95),1px_1px_3px_rgba(0,0,0,1)]"
            >
              {msg.badges?.map((badge, index) => (
                <ChatBadge key={`${msg.id}-badge-${index}`} badge={badge} />
              ))}
              <span
                style={{ color: msg.color_hex || '#60E0B1' }}
                className="font-extrabold mr-1.5 ml-0.5"
              >
                {msg.username}:
              </span>
              <span className="text-white font-medium">
                {renderMessageWithEmotes(msg.message, emoteSizePx)}
              </span>
            </div>
          ))}
        </div>

        {/* Scroll-to-bottom pill when unlocked */}
        {!isFsLocked && !autoScroll && chatMessages.length > 0 && (
          <div className="relative">
            <button
              onClick={scrollToBottom}
              className="absolute bottom-2 left-1/2 -translate-x-1/2 px-2.5 py-0.5 rounded-full bg-[#247553]/90 text-white text-[10px] font-bold border border-[#60E0B1]/60 shadow-lg flex items-center gap-1"
            >
              <ArrowDown className="w-3 h-3" />
              <span>{unreadCount > 0 ? `${unreadCount} yeni` : 'Aşağı İn'}</span>
            </button>
          </div>
        )}

        {/* Quick Send Box when unlocked and signed in */}
        {!isFsLocked && kickProfile && (
          <div className="p-2 bg-black/55 backdrop-blur-sm border-t border-white/15 rounded-b-2xl flex items-center gap-1.5 shrink-0">
            <input
              type="text"
              value={draft}
              onChange={(event) => setDraft(event.target.value.slice(0, 500))}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault();
                  void handleSend();
                }
              }}
              placeholder="Sohbete mesaj yaz…"
              className="flex-1 h-7 px-2.5 rounded-lg bg-black/50 border border-white/20 text-xs text-white placeholder:text-slate-400 focus:outline-none focus:border-[#60E0B1]"
            />
            <button
              onClick={() => void handleSend()}
              disabled={sending || draft.trim().length === 0}
              className="h-7 px-2.5 rounded-lg bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-[#101318] disabled:opacity-40 flex items-center justify-center"
            >
              {sending ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Send className="w-3.5 h-3.5" />}
            </button>
          </div>
        )}

        {/* Edge & Corner Resize Handles when unlocked */}
        {!isFsLocked && (
          <>
            <div
              onMouseDown={(e) => startFloatingInteraction('w', e)}
              title="Soldan genişlet / daralt"
              className="absolute top-3 bottom-3 -left-1 w-2 cursor-ew-resize"
            />
            <div
              onMouseDown={(e) => startFloatingInteraction('e', e)}
              title="Sağdan genişlet / daralt"
              className="absolute top-3 bottom-3 -right-1 w-2 cursor-ew-resize"
            />
            <div
              onMouseDown={(e) => startFloatingInteraction('s', e)}
              title="Yüksekliği ayarla"
              className="absolute left-3 right-3 -bottom-1 h-2 cursor-ns-resize"
            />
            <div
              onMouseDown={(e) => startFloatingInteraction('se', e)}
              title="Köşeden boyutlandır"
              className="absolute -right-1 -bottom-1 w-4 h-4 cursor-nwse-resize flex items-end justify-end p-0.5"
            >
              <span className="w-2 h-2 border-r-2 border-b-2 border-[#60E0B1] rounded-br-sm" />
            </div>
            <div
              onMouseDown={(e) => startFloatingInteraction('sw', e)}
              title="Köşeden boyutlandır"
              className="absolute -left-1 -bottom-1 w-4 h-4 cursor-nesw-resize flex items-end justify-start p-0.5"
            >
              <span className="w-2 h-2 border-l-2 border-b-2 border-[#60E0B1] rounded-bl-sm" />
            </div>
          </>
        )}
      </div>
    );
  }

  // Normal Docked Resizable Chat Sidebar Mode
  return (
    <aside
      style={{ width: `${chatWidth}px` }}
      className="relative bg-[#13161C] border-l border-[#2E3542]/60 flex flex-col h-full z-30 shrink-0 select-none"
    >
      {/* Left Edge Width Resize Handle */}
      <div
        onMouseDown={startDockedResize}
        title="Sohbet genişliğini sağa/sola sürükleyerek ayarla"
        className={`absolute left-0 top-0 bottom-0 w-1.5 -translate-x-1/2 cursor-ew-resize z-40 transition-colors ${
          isResizingDocked ? 'bg-[#60E0B1]' : 'bg-transparent hover:bg-[#60E0B1]/70'
        }`}
      />

      {/* Chat Header with Font Scaling Controls */}
      <div className="h-14 px-3 bg-[#151921] border-b border-[#2E3542]/60 flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <MessageSquare className="w-4 h-4 text-[#60E0B1] shrink-0" />
          <div className="min-w-0">
            <h3 className="text-xs font-bold text-slate-100 truncate">
              {activeChatChannel ? `${activeChatChannel} Sohbeti` : 'Canlı Sohbet'}
            </h3>
            <div className="flex items-center gap-1.5 mt-0.5">
              <span
                className={`w-2 h-2 rounded-full ${
                  isChatConnected ? 'bg-[#60E0B1] animate-pulse' : 'bg-amber-400'
                }`}
              />
              <span className="text-[10px] text-slate-400 font-medium truncate">
                {isChatConnected ? 'Pusher Canlı' : 'Bağlantı Bekleniyor'}
              </span>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-0.5 shrink-0">
          {/* Font Scale A- / A+ */}
          <div className="flex items-center bg-[#101318] border border-[#2E3542] rounded-lg px-1 py-0.5 mr-1">
            <button
              onClick={() => updateFontSize(-1)}
              disabled={chatFontSize <= MIN_FONT_SIZE}
              title="Yazı boyutunu küçült"
              className="px-1 text-[10px] font-bold text-slate-300 hover:text-[#60E0B1] disabled:opacity-35 transition-colors"
            >
              A-
            </button>
            <span className="text-[10px] font-mono text-slate-400 px-1">
              {chatFontSize}
            </span>
            <button
              onClick={() => updateFontSize(1)}
              disabled={chatFontSize >= MAX_FONT_SIZE}
              title="Yazı boyutunu büyüt"
              className="px-1 text-[10px] font-bold text-slate-300 hover:text-[#60E0B1] disabled:opacity-35 transition-colors"
            >
              A+
            </button>
          </div>

          <button
            onClick={() => {
              const target = activeChatChannel || activeChannel?.channel_name;
              if (target) connectChat(target);
            }}
            title="Yeniden Bağlan"
            className="p-1.5 rounded-lg text-slate-400 hover:text-white hover:bg-[#1B202A] transition-colors"
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={clearChat}
            title="Sohbeti Temizle"
            className="p-1.5 rounded-lg text-slate-400 hover:text-rose-400 hover:bg-[#1B202A] transition-colors"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={() => toggleChatDrawer(false)}
            title="Kapat"
            className="p-1.5 rounded-lg text-slate-400 hover:text-white hover:bg-[#1B202A] transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Scrollable Message Stream */}
      <div
        ref={scrollRef}
        onScroll={handleScroll}
        className="flex-1 overflow-y-auto p-3 space-y-2 custom-scrollbar select-text"
      >
        {chatMessages.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center p-6 text-slate-500">
            <MessageSquare className="w-8 h-8 mb-2 opacity-40 text-[#60E0B1]" />
            <p className="font-medium text-slate-400 text-xs">Mesaj Bekleniyor</p>
          </div>
        ) : (
          chatMessages.map((msg) => (
            <div
              key={msg.id}
              style={{ fontSize: `${chatFontSize}px` }}
              className="group relative leading-relaxed break-words hover:bg-[#1B202A]/50 p-1 rounded-md transition-colors"
            >
              <button
                onClick={() => setReplyTo({ id: msg.id, username: msg.username, content: msg.message })}
                title={`${msg.username} kullanıcısını yanıtla`}
                className={`absolute right-1 top-1 p-1 rounded-md bg-[#1B202A] border border-[#2E3542] text-slate-400 hover:text-[#60E0B1] transition-opacity ${
                  kickProfile ? 'opacity-0 group-hover:opacity-100' : 'hidden'
                }`}
              >
                <Reply className="w-3 h-3" />
              </button>
              <span
                style={{ fontSize: `${timeFontSizePx}px` }}
                className="text-slate-500 mr-1.5 font-mono"
              >
                {msg.timestamp}
              </span>
              {msg.badges?.map((badge, index) => (
                <ChatBadge key={`${msg.id}-badge-${index}`} badge={badge} />
              ))}
              <span style={{ color: msg.color_hex || '#60E0B1' }} className="font-bold mr-1.5 ml-1">
                {msg.username}:
              </span>
              <span className="text-slate-200">{renderMessageWithEmotes(msg.message, emoteSizePx)}</span>
            </div>
          ))
        )}
      </div>

      {!autoScroll && chatMessages.length > 0 && (
        <div className="relative">
          <button
            onClick={scrollToBottom}
            className="absolute bottom-3 left-1/2 -translate-x-1/2 px-3 py-1 rounded-full bg-[#247553] text-[#60E0B1] text-[11px] font-bold border border-[#60E0B1]/50 shadow-lg flex items-center gap-1 hover:brightness-110 transition-all"
          >
            <ArrowDown className="w-3 h-3" />
            <span>
              {unreadCount > 0 ? `Yeni mesajlar (${unreadCount}) · Aşağı İn` : 'Yeni mesajlar · Aşağı İn'}
            </span>
          </button>
        </div>
      )}

      {/* Composer */}
      <div className="border-t border-[#2E3542]/60 bg-[#151921]">
        {errorText && (
          <div className="px-3 py-1.5 text-[11px] text-rose-300 bg-rose-500/10 border-b border-rose-500/20">
            {errorText}
          </div>
        )}

        {!kickProfile ? (
          <div className="p-3">
            <button
              onClick={() => void openKickLogin()}
              className="w-full flex items-center justify-center gap-2 px-3 py-2.5 rounded-xl bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-[#101318] text-xs font-bold hover:brightness-110 transition-all"
            >
              <LogIn className="w-4 h-4" />
              Sohbete katılmak için Kick hesabınızla giriş yapın
            </button>
          </div>
        ) : (
          <div className="p-2.5 space-y-2">
            {replyTo && (
              <div className="flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg bg-[#1B202A] border border-[#2E3542]">
                <span className="text-[11px] text-slate-300 truncate">
                  <span className="text-[#60E0B1] font-semibold">@{replyTo.username}</span> yanıtlanıyor
                </span>
                <button onClick={() => setReplyTo(null)} className="text-slate-500 hover:text-rose-300">
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            )}

            {emoteOpen && (
              <div className="rounded-lg bg-[#101318] border border-[#2E3542] p-1.5 space-y-1.5">
                <div className="relative">
                  <Search className="w-3 h-3 text-slate-500 absolute left-2 top-1/2 -translate-y-1/2" />
                  <input
                    value={emoteQuery}
                    onChange={(event) => setEmoteQuery(event.target.value)}
                    placeholder="Emote ara..."
                    className="w-full h-7 pl-7 pr-2 rounded-md bg-[#151921] border border-[#2E3542] text-[11px] text-slate-100 placeholder:text-slate-500 focus:outline-none focus:border-[#60E0B1]"
                  />
                </div>
                <div className="flex gap-1 text-[10px]">
                  {(
                    [
                      ['channel', 'Kanal'],
                      ['global', 'Kutu & Global'],
                      ['recent', 'Son'],
                      ['chat', 'Sohbet'],
                    ] as const
                  ).map(([key, label]) => (
                    <button
                      key={key}
                      onClick={() => setEmoteTab(key)}
                      className={`px-1.5 py-0.5 rounded ${
                        emoteTab === key ? 'bg-[#247553]/50 text-[#60E0B1]' : 'text-slate-400 hover:text-slate-200'
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                <div className="max-h-40 overflow-y-auto custom-scrollbar grid grid-cols-6 gap-1">
                  {tabEmotes.length === 0 ? (
                    <span className="col-span-6 text-[11px] text-slate-500 p-2 text-center">Emote bulunamadı.</span>
                  ) : (
                    tabEmotes.map((emote) => (
                      <button
                        key={`${emote.id}-${emote.name}`}
                        onClick={() => insertEmote(emote.id, emote.name)}
                        title={`${emote.name}${emote.subscribers_only ? ' (abonelere özel)' : ''}`}
                        className="relative flex items-center justify-center w-9 h-9 rounded-md hover:bg-[#1B202A] transition-colors"
                      >
                        <EmoteImage
                          id={emote.id}
                          name={emote.name}
                          className="max-w-7 max-h-7 object-contain"
                        />
                        {emote.subscribers_only && (
                          <span className="absolute -top-0.5 -right-0.5 text-[8px]">🔒</span>
                        )}
                      </button>
                    ))
                  )}
                </div>
              </div>
            )}

            {identityOpen && (
              <div className="rounded-lg bg-[#101318] border border-[#2E3542] p-2 space-y-2">
                <p className="text-[10px] text-slate-400">Sohbet kimliği önizlemesi</p>
                <div className="text-xs font-bold" style={{ color: kickChatColor }}>
                  {kickProfile.username}
                  <span className="text-slate-300 font-normal">: merhaba!</span>
                </div>
                <p className="text-[10px] text-slate-400">Nick rengi</p>
                <div className="grid grid-cols-7 gap-1">
                  {NICK_COLORS.map((color) => (
                    <button
                      key={color}
                      onClick={() => setKickChatColor(color)}
                      title={color}
                      className={`w-5 h-5 rounded-full border ${
                        kickChatColor.toLowerCase() === color.toLowerCase() ? 'border-white' : 'border-transparent'
                      }`}
                      style={{ backgroundColor: color }}
                    />
                  ))}
                </div>
              </div>
            )}

            <div className="flex items-end gap-1.5">
              <button
                onClick={() => {
                  setIdentityOpen((open) => !open);
                  setEmoteOpen(false);
                }}
                title="Kimlik & Renk"
                className={`p-2 rounded-lg transition-colors ${
                  identityOpen
                    ? 'bg-[#247553]/40 text-[#60E0B1]'
                    : 'text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B202A]'
                }`}
              >
                <Palette className="w-4 h-4" />
              </button>
              <button
                onClick={() => {
                  setEmoteOpen((open) => !open);
                  setIdentityOpen(false);
                }}
                title="Emote Seçici"
                className={`p-2 rounded-lg transition-colors ${
                  emoteOpen
                    ? 'bg-[#247553]/40 text-[#60E0B1]'
                    : 'text-slate-400 hover:text-[#60E0B1] hover:bg-[#1B202A]'
                }`}
              >
                <Smile className="w-4 h-4" />
              </button>
              <textarea
                value={draft}
                onChange={(event) => setDraft(event.target.value.slice(0, 500))}
                onKeyDown={(event) => {
                  if (event.key === 'Enter' && !event.shiftKey) {
                    event.preventDefault();
                    void handleSend();
                  }
                }}
                rows={1}
                placeholder={`${activeChatChannel || 'Kanal'} sohbetine yaz…`}
                className="flex-1 resize-none max-h-24 px-2.5 py-2 rounded-xl bg-[#101318] border border-[#2E3542] text-xs text-slate-100 placeholder:text-slate-500 focus:outline-none focus:border-[#60E0B1]"
              />
              <button
                onClick={() => void handleSend()}
                disabled={sending || draft.trim().length === 0}
                title="Gönder (Enter)"
                className="p-2 rounded-xl bg-gradient-to-r from-[#247553] to-[#4CE0AC] text-[#101318] disabled:opacity-40 disabled:cursor-not-allowed hover:brightness-110 transition-all"
              >
                {sending ? <Loader2 className="w-4 h-4 animate-spin" /> : <Send className="w-4 h-4" />}
              </button>
            </div>

            <div className="flex items-center justify-between text-[10px] text-slate-500 px-1">
              <span className="truncate">@{kickProfile.username} olarak yazıyorsun</span>
              <span className="font-mono">{draft.length}/500</span>
            </div>
          </div>
        )}
      </div>

      <div className="p-2.5 bg-[#151921] border-t border-[#2E3542]/60 text-[11px] text-slate-400 flex items-center justify-between">
        <span>Mesaj sayısı: {chatMessages.length}</span>
        <span className="text-[10px] text-slate-500">{chatWidth}px · Kick Pusher v2</span>
      </div>
    </aside>
  );
};
