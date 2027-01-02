import { expect, test } from '@playwright/test';

const baseUrl = 'http://localhost:4173';

test.beforeEach(async ({ context }) => {
	await context.addCookies([{ name: 'auth_token', value: 'mock-token', url: baseUrl }]);
});

test('lists the nodes reported by the api', async ({ page }) => {
	await page.goto('/nodes');
	await expect(page.getByRole('heading', { name: 'Nodes', exact: true })).toBeVisible();
	await expect(page.getByRole('link', { name: 'fra-node-01' })).toBeVisible();
	await expect(page.getByRole('link', { name: 'fra-node-02' })).toBeVisible();
});

test('returns to the login form when the session is no longer valid', async ({ page, context }) => {
	await context.addCookies([{ name: 'auth_token', value: 'expired', url: baseUrl }]);
	await page.goto('/nodes');
	await expect(page).toHaveURL(/\/login\?next=%2Fnodes$/);
});

test('sets the zone of an existing node', async ({ page }) => {
	let sent: unknown = null;
	await page.route('**/api/agents/n1/zone', async (route) => {
		sent = route.request().postDataJSON();
		await route.fulfill({ status: 204 });
	});
	await page.goto('/nodes/n1');
	await page.getByRole('button', { name: 'Set zone' }).click();
	const zone = page.getByLabel('Zone', { exact: true });
	await expect(zone).toHaveValue('default');
	await zone.fill('Zone A');
	await expect(page.getByRole('button', { name: 'Save' })).toBeDisabled();
	await zone.fill('eu-central-1a');
	await page.getByRole('button', { name: 'Save' }).click();
	await expect.poll(() => sent).toEqual({ zone: 'eu-central-1a' });
});

test('sends the optional zone with a new join token', async ({ page }) => {
	let sent: unknown = null;
	await page.route('**/api/cluster/join-tokens', async (route) => {
		sent = route.request().postDataJSON();
		await route.fulfill({ json: { join_string: 'join', role: 'worker', expires_at: '2027-01-02T12:00:00Z' } });
	});
	await page.goto('/nodes');
	await expect(page.getByRole('link', { name: 'fra-node-01' })).toBeVisible();
	await page.getByRole('button', { name: 'Add node' }).first().click();
	await page.getByLabel('Zone (optional)').fill('eu-central-1a');
	await page.getByRole('button', { name: 'Create join string' }).click();
	await expect.poll(() => sent).toEqual({ role: 'worker', ttl_hours: 1, zone: 'eu-central-1a' });
});
