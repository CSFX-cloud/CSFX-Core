import { expect, test } from '@playwright/test';

const baseUrl = 'http://localhost:4173';

test.beforeEach(async ({ context }) => {
	await context.addCookies([{ name: 'auth_token', value: 'mock-token', url: baseUrl }]);
});

test('lists pending ssh certificates and approves a request of another admin', async ({ page }) => {
	await page.goto('/admin/settings/general');
	const section = page.getByRole('region', { name: 'Pending SSH certificates' });
	await expect(section).toBeVisible();
	const foreign = section.getByRole('row', { name: /operator/ });
	const own = section.getByRole('row', { name: /Your request/ });
	await expect(foreign.getByText(/^SHA256:/)).toBeVisible();
	await expect(own.getByRole('button', { name: 'Approve' })).toHaveCount(0);
	await foreign.getByRole('button', { name: 'Approve' }).click();
	await expect(section.getByRole('row', { name: /operator/ })).toHaveCount(0);
	await expect(section.getByRole('row', { name: /Your request/ })).toBeVisible();
});
