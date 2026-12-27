import { expect, test } from '@playwright/test';

const baseUrl = 'http://localhost:4173';

test('shows every suggested icon without an external request', async ({ page, context }) => {
	const external: string[] = [];
	page.on('request', (request) => {
		if (!request.url().startsWith('http://localhost')) external.push(request.url());
	});
	await context.addCookies([{ name: 'auth_token', value: 'mock-token', url: baseUrl }]);
	await page.goto('/resource-groups');
	const icons = page.getByRole('group', { name: 'Icon', exact: true }).getByRole('button');
	await expect(async () => {
		await page.getByRole('button', { name: 'Create resource group' }).click({ timeout: 1000 });
		await expect(icons).toHaveCount(24, { timeout: 1000 });
	}).toPass();
	await expect(icons.locator('svg path')).toHaveCount(24);
	expect(external).toEqual([]);
});
