import { addons } from 'storybook/preview-api';
import { SELECT_STORY } from 'storybook/internal/core-events';

const ROUTES: [RegExp, string][] = [
  [/^\/login\/?$/, 'pages-auth-login--default'],
  [/^\/setup\/?$/, 'pages-auth-setup--default'],
  [/^\/otp\/?$/, 'pages-auth-two-factor-code--default'],
  [/^\/pw_change\/?$/, 'pages-auth-password-change--default'],
  [/^\/$/, 'pages-home-overview--default'],
  [/^\/notifications\/?$/, 'pages-home-notifications--default'],
  [/^\/monitoring\/?$/, 'pages-monitoring-topology--default'],
  [/^\/logs\/?$/, 'pages-monitoring-logs--default'],
  [/^\/nodes\/?$/, 'pages-hardware-nodes--default'],
  [/^\/admin\/settings\/update\/?$/, 'pages-ops-updates--default'],
  [/^\/admin\/settings\/(general|)\/?$/, 'pages-settings-general--default'],
  [/^\/admin\/settings\/account\/?$/, 'pages-settings-account--default'],
  [/^\/admin\/settings\/users\/?$/, 'pages-settings-users--default'],
  [/^\/admin\/settings\/roles\/?$/, 'pages-settings-roles--default'],
  [/^\/all-resources\/?$/, 'pages-resources-all-resources--overview'],
  [/^\/resource-groups\/?$/, 'pages-resources-resource-groups--overview'],
  [/^\/resource-groups\/[^/]+\/?$/, 'pages-resources-resource-group--overview'],
  [/^\/resource-groups\/[^/]+\/settings(\/.*)?$/, 'pages-resources-resource-group--settings'],
  [/^\/resource-groups\/[^/]+\/container\/[^/]+\/?$/, 'pages-resources-container--running'],
];

function storyIdFor(pathname: string): string | null {
  return ROUTES.find(([pattern]) => pattern.test(pathname))?.[1] ?? null;
}

function open(target: string): boolean {
  const storyId = storyIdFor(new URL(target, location.origin).pathname);
  if (!storyId) return false;
  addons.getChannel().emit(SELECT_STORY, { storyId });
  return true;
}

function onClick(event: MouseEvent) {
  const anchor = (event.target as Element).closest('a[href^="/"]');
  if (!anchor || event.defaultPrevented) return;
  event.preventDefault();
  open(anchor.getAttribute('href') ?? '');
}

function onGoto(event: Event) {
  const [target] = (event as CustomEvent<[string | URL]>).detail;
  open(String(target));
}

export function enableStoryNavigation() {
  document.addEventListener('click', onClick, true);
  window.addEventListener('storybook:goto', onGoto);
}
