import { expect, test, type Page } from '@playwright/test';

const baseUrl = 'http://localhost:4173';

test.beforeEach(async ({ context }) => {
	await context.addCookies([{ name: 'auth_token', value: 'mock-token', url: baseUrl }]);
});

async function openBackups(page: Page) {
	await page.goto('/admin/settings/backups');
	await expect(page.getByRole('cell', { name: /^offsite/ })).toBeVisible();
}

test('lists export targets and recent exports', async ({ page }) => {
	await openBackups(page);
	await expect(page.getByRole('heading', { name: 'Backups' })).toBeVisible();
	await expect(page.getByRole('cell', { name: /^local/ })).toBeVisible();
	await expect(page.getByText('upstream service failed: ceph is not configured')).toBeVisible();
	await page.getByRole('button', { name: 'Actions for export 3f7a0c52' }).click();
	await expect(page.getByRole('menuitem', { name: 'Restore' })).toBeVisible();
});

test('starts an export and shows it running', async ({ page }) => {
	await openBackups(page);
	await page.getByRole('button', { name: 'New export' }).click();
	await page.getByLabel('Scope').click();
	await page.getByRole('option', { name: 'Configuration' }).click();
	await page.getByRole('button', { name: 'Start export' }).click();
	await expect(page.locator('.cx-status', { hasText: /running/i })).toBeVisible();
	await expect(page.locator('.cx-status', { hasText: /running/i })).toHaveCount(0, { timeout: 15_000 });
});

test('adds an encrypted local target only with a matching passphrase', async ({ page }) => {
	await openBackups(page);
	await page.getByRole('button', { name: 'Add target' }).click();
	await page.getByLabel('Name').fill('nas');
	await page.getByLabel('Absolute path').fill('/mnt/nas/csfx');
	await page.getByLabel('Encrypt exports with a passphrase').check();
	await page.getByLabel('Passphrase', { exact: true }).fill('a-long-enough-passphrase');
	await page.getByLabel('Repeat passphrase').fill('something different here');
	await expect(page.getByText('Passphrases do not match')).toBeVisible();
	await expect(page.getByRole('button', { name: 'Save target' })).toBeDisabled();
	await page.getByLabel('Repeat passphrase').fill('a-long-enough-passphrase');
	await page.getByRole('button', { name: 'Save target' }).click();
	await expect(page.getByRole('cell', { name: /^nas/ })).toBeVisible();
});

test('restores a completed export after choosing a target', async ({ page }) => {
	await openBackups(page);
	await page.getByRole('button', { name: 'Actions for export 3f7a0c52' }).click();
	await page.getByRole('menuitem', { name: 'Restore' }).click();
	await expect(page.getByText('Matching configuration rows are overwritten')).toBeVisible();
	await page.getByRole('dialog').getByRole('button', { name: 'Restore' }).click();
	await expect(page.getByText('Restore completed')).toBeVisible();
});

test('restores an unsigned export only after an explicit confirmation', async ({ page }) => {
	await openBackups(page);
	await page.getByRole('button', { name: 'Actions for export 5c2d1e0f' }).click();
	await page.getByRole('menuitem', { name: 'Restore' }).click();
	const dialog = page.getByRole('dialog');
	const confirmation = dialog.getByLabel('Restore it without verification');
	await expect(confirmation).not.toBeChecked();
	await dialog.getByRole('button', { name: 'Restore' }).click();
	await expect(page.getByText('Restore completed')).toBeHidden();
	await confirmation.check();
	const request = page.waitForRequest((candidate) => candidate.url().endsWith('/restore'));
	await dialog.getByRole('button', { name: 'Restore' }).click();
	expect((await request).postDataJSON()).toMatchObject({ scope: { kind: 'config', id: null }, allow_unverified: true });
	await expect(page.getByText('Restore completed')).toBeVisible();
});

test('keeps the action menu on screen for a row at the bottom edge', async ({ page }) => {
	await openBackups(page);
	const trigger = page.getByRole('button', { name: 'Actions for export 3f7a0c52' });
	const bounds = await trigger.boundingBox();
	if (!bounds) throw new Error('action menu trigger is not rendered');
	await page.setViewportSize({ width: 1280, height: Math.ceil(bounds.y + bounds.height) + 10 });
	await trigger.click();
	await expect(page.getByRole('menuitem', { name: 'Restore' })).toBeInViewport({ ratio: 1 });
});
