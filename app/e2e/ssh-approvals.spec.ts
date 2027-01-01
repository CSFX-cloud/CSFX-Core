import { expect, test } from '@playwright/test';

const baseUrl = 'http://localhost:4173';

test.beforeEach(async ({ context }) => {
	await context.addCookies([{ name: 'auth_token', value: 'mock-token', url: baseUrl }]);
});

test('lists pending ssh certificates with the command that approves them', async ({ page }) => {
	await page.goto('/admin/settings/general');
	const section = page.getByRole('region', { name: 'Pending SSH certificates' });
	await expect(section).toBeVisible();
	const foreign = section.getByRole('row', { name: /operator/ });
	const own = section.getByRole('row', { name: /Your request/ });
	await expect(foreign.getByText(/^SHA256:/)).toBeVisible();
	await expect(foreign.getByText('csfx ssh approve 5b1d2c3e-4f50-4a61-8b72-9c83d4e5f601 --fingerprint <from requester>')).toBeVisible();
	await expect(own.getByText(/^csfx ssh approve /)).toBeVisible();
	await expect(section.getByRole('button')).toHaveCount(0);
});
