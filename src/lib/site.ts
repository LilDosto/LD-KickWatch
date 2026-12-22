import { open } from '@tauri-apps/plugin-shell';

/** Public product site for LD KickWatch. */
export const LANDING_URL = 'https://ttmadethat.shop/static/ld-kickwatch-landing/';

/** Opens a URL in the user's default browser (falls back to window.open). */
export function openExternal(url: string): void {
  open(url).catch(() => {
    window.open(url, '_blank');
  });
}
