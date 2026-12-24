import { expect, test, type Page } from '@playwright/test';

const baseUrl = 'http://localhost:4173';
const databasePath = '/resource-groups/g1/databases/db-orders';

test.beforeEach(async ({ context }) => {
	await context.addCookies([{ name: 'auth_token', value: 'mock-token', url: baseUrl }]);
});

async function openTab(page: Page, name: string) {
	await page.goto(databasePath);
	await page.getByRole('tab', { name }).or(page.getByRole('button', { name })).first().click();
}

test('creates a highly available database without changing any default', async ({ page }) => {
	let created: Record<string, unknown> = {};
	await page.route('**/api/resource-groups/g1/databases', async (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		created = route.request().postDataJSON();
		await route.fulfill({ status: 201, json: { id: 'db-orders' } });
	});
	await page.goto('/resource-groups/g1/add/database');
	await page.getByRole('button', { name: 'Create database' }).click();
	await expect(page).toHaveURL(new RegExp(databasePath));
	expect(created).toMatchObject({ name: 'postgres', version: '18', tier: 'ha', replicas: 2, backup_retention_days: 7 });
});

test('charts usage, rows and query latency next to each other', async ({ page }) => {
	await page.goto(databasePath);
	for (const name of ['Reads and writes', 'Query latency']) {
		await expect(page.getByRole('img', { name })).toBeVisible({ timeout: 15_000 });
	}
	await expect(page.getByRole('region', { name: 'Query latency' })).toContainText(/Average [\d.]+ ms/);
});

test('opens a table from the dependency graph', async ({ page }) => {
	await openTab(page, 'Schema graph');
	await expect(page.locator('.dbs-table')).toHaveCount(6);
	await expect(page.locator('.svelte-flow__edge')).toHaveCount(6);
	await page.locator('.dbs-table', { hasText: 'order_items' }).click();
	await expect(page.getByRole('heading', { name: 'public.order_items' })).toBeVisible();
	await expect(page.getByRole('cell', { name: '1', exact: true }).first()).toBeVisible();
	await page.getByRole('button', { name: 'Structure' }).click();
	await expect(page.getByRole('cell', { name: 'public.orders (id)' })).toBeVisible();
});

test('shows the rows of a clicked table and queries it in the editor', async ({ page }) => {
	await openTab(page, 'Tables');
	await page.getByRole('navigation', { name: 'Tables' }).getByRole('button', { name: 'products' }).click();
	const rows = page.getByRole('region', { name: 'Rows of products' });
	await expect(rows.getByRole('cell', { name: 'Product 1', exact: true })).toBeVisible();
	await page.getByRole('button', { name: 'Next rows' }).click();
	await expect(rows.getByRole('cell', { name: 'Product 101', exact: true })).toBeVisible();
	await page.getByRole('button', { name: 'Open in SQL editor' }).click();
	await expect(page.getByLabel('SQL', { exact: true })).toHaveValue(/FROM "public"\."products"/);
	await page.getByLabel('SQL', { exact: true }).press('ControlOrMeta+Enter');
	await expect(page.getByRole('region', { name: 'Query result' }).getByRole('cell', { name: 'Product 1', exact: true })).toBeVisible();
});

test('restores a backup into a new database', async ({ page }) => {
	let restored: { restore?: { source_id: string } } = {};
	await page.route('**/api/resource-groups/g1/databases', async (route) => {
		if (route.request().method() !== 'POST') return route.fallback();
		restored = route.request().postDataJSON();
		await route.fulfill({ status: 201, json: { id: 'db-orders' } });
	});
	await openTab(page, 'Backups');
	await page.getByRole('button', { name: 'Restore to a point in time' }).click();
	await page.getByRole('button', { name: 'Restore', exact: true }).click();
	await expect.poll(() => restored.restore?.source_id).toBe('db-orders');
});

test('keeps the backups by default when a database is deleted', async ({ page }) => {
	let query = '';
	await page.route(`**/api${databasePath}*`, async (route) => {
		if (route.request().method() !== 'DELETE') return route.fallback();
		query = new URL(route.request().url()).search;
		await route.fulfill({ status: 202 });
	});
	await page.goto(databasePath);
	await page.getByRole('button', { name: 'Delete', exact: true }).click();
	await page.getByLabel('Type orders to confirm').fill('orders');
	await page.getByRole('button', { name: 'Delete database' }).click();
	await expect.poll(() => query).toBe('?keep_backups_days=30');
});
