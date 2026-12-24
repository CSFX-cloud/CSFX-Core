import { addons } from 'storybook/preview-api';
import { SELECT_STORY } from 'storybook/internal/core-events';

const ROUTES: [RegExp, string][] = [
  [/^\/resource-groups\/[^/]+\/add\/?$/, 'pages-resources-add-resource--overview'],
  [/^\/resource-groups\/[^/]+\/add\/container\/?$/, 'pages-resources-add-container--default'],
  [/^\/resource-groups\/[^/]+\/add\/function\/?$/, 'pages-resources-add-function--default'],
  [/^\/containers\/?$/, 'pages-resources-containers--overview'],
  [/^\/virtual-machines\/?$/, 'pages-resources-virtual-machines--overview'],
  [/^\/functions\/?$/, 'pages-resources-functions--overview'],
  [/^\/web-apps\/?$/, 'pages-resources-web-apps--overview'],
  [/^\/buckets\/?$/, 'pages-resources-buckets--overview'],
  [/^\/volumes\/?$/, 'pages-resources-volumes--overview'],
  [/^\/dns\/?$/, 'pages-resources-dns--overview'],
  [/^\/api-gateways\/?$/, 'pages-resources-api-gateways--overview'],
  [/^\/login\/?$/, 'pages-auth-login--default'],
  [/^\/setup\/?$/, 'pages-auth-setup--default'],
  [/^\/otp\/?$/, 'pages-auth-two-factor-code--default'],
  [/^\/pw_change\/?$/, 'pages-auth-password-change--default'],
  [/^\/$/, 'pages-home-overview--default'],
  [/^\/notifications\/?$/, 'pages-home-notifications--default'],
  [/^\/monitoring\/?$/, 'pages-monitoring-topology--default'],
  [/^\/logs\/?$/, 'pages-monitoring-logs--default'],
  [/^\/latency\/?$/, 'pages-monitoring-latency--default'],
  [/^\/tracing\/?$/, 'pages-monitoring-tracing--default'],
  [/^\/nodes\/?$/, 'pages-hardware-nodes--default'],
  [/^\/nodes\/[^/]+\/?$/, 'pages-hardware-node--summary'],
  [/^\/admin\/settings\/update\/?$/, 'pages-ops-updates--default'],
  [/^\/admin\/settings\/(general|)\/?$/, 'pages-settings-general--default'],
  [/^\/admin\/settings\/account\/?$/, 'pages-settings-account--default'],
  [/^\/admin\/settings\/users\/?$/, 'pages-settings-users--default'],
  [/^\/admin\/settings\/roles\/?$/, 'pages-settings-roles--default'],
  [/^\/admin\/settings\/cluster\/?$/, 'pages-settings-cluster--default'],
  [/^\/admin\/settings\/logs\/?$/, 'pages-settings-logs--default'],
  [/^\/admin\/settings\/notifications\/?$/, 'pages-settings-notifications--default'],
  [/^\/admin\/settings\/backups\/?$/, 'pages-settings-backups--default'],
  [/^\/admin\/settings\/identity-providers\/?$/, 'pages-settings-identity-providers--default'],
  [/^\/admin\/settings\/patch-notes\/?$/, 'pages-settings-patch-notes--default'],
  [/^\/all-resources\/?$/, 'pages-resources-all-resources--overview'],
  [/^\/resource-groups\/?$/, 'pages-resources-resource-groups--overview'],
  [/^\/resource-groups\/[^/]+\/?$/, 'pages-resources-resource-group--overview'],
  [/^\/resource-groups\/[^/]+\/settings(\/.*)?$/, 'pages-resources-resource-group--settings'],
  [/^\/resource-groups\/[^/]+\/container\/[^/]+\/?$/, 'pages-resources-container--running'],
  [/^\/resource-groups\/[^/]+\/function\/[^/]+\/?$/, 'pages-resources-function--overview'],
  [/^\/resource-groups\/[^/]+\/vm\/[^/]+\/?$/, 'pages-resources-virtual-machine--performance'],
  [/^\/resource-groups\/[^/]+\/gateway\/[^/]+\/?$/, 'pages-resources-api-gateway--routes'],
  [/^\/resource-groups\/[^/]+\/registry\/[^/]+\/?$/, 'pages-resources-container-registry--images'],
  [/^\/resource-groups\/[^/]+\/vault\/[^/]+\/?$/, 'pages-resources-key-vault--secrets'],
  [/^\/buckets\/[^/]+\/?$/, 'pages-resources-bucket--objects'],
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
