import { addons } from 'storybook/preview-api';
import { DARK_MODE_EVENT_NAME } from 'storybook-dark-mode';
import { theme } from '../src/lib/utils/theme.svelte';

const ADDON_STORAGE_KEY = 'sb-addon-themes-3';

function apply(dark: boolean) {
  theme.set(dark ? 'dark' : 'light');
}

function storedDark(): boolean {
  const stored = localStorage.getItem(ADDON_STORAGE_KEY);
  return stored ? JSON.parse(stored).current !== 'light' : true;
}

export function enableThemeSync() {
  apply(storedDark());
  addons.getChannel().on(DARK_MODE_EVENT_NAME, apply);
}
