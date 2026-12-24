import { expect, test, type Page } from '@playwright/test';
import { FUNCTION_ID, functionRoutes, sampleFunction, sampleInvokeResult } from '../src/lib/story-mocks/function-fixtures';

const baseUrl = 'http://localhost:4173';
const groupId = 'g1';
const functionPath = `/resource-groups/${groupId}/function/${FUNCTION_ID}`;
const apiPath = `**/api/resource-groups/${groupId}/functions`;

test.beforeEach(async ({ context, page }) => {
	await context.addCookies([{ name: 'auth_token', value: 'mock-token', url: baseUrl }]);
	for (const [path, json] of Object.entries(functionRoutes(groupId))) {
		await page.route((url) => url.pathname === `/api${path}`, (route) => route.fulfill({ json }));
	}
});

async function capture(page: Page, method: string, path: string, json: unknown = {}) {
	const bodies: Record<string, unknown>[] = [];
	await page.route(path, async (route) => {
		if (route.request().method() !== method) return route.fallback();
		bodies.push(route.request().postDataJSON());
		await route.fulfill({ json });
	});
	return bodies;
}

test('creates a function and continues with its first version', async ({ page }) => {
	const created = await capture(page, 'POST', apiPath, sampleFunction(groupId, { current_version_id: null }));
	await page.goto(`/resource-groups/${groupId}/add/function`);
	await page.locator('#fn-name').fill('send-invoice');
	await page.locator('#fn-env').fill('MAIL_FROM=csfx=mail');
	await page.getByRole('button', { name: 'Create function' }).click();
	await expect(page).toHaveURL(new RegExp(`${FUNCTION_ID}\\?tab=versions`));
	expect(created[0]).toMatchObject({ name: 'send-invoice', runtime: 'nodejs', handler: 'index.handler', env_vars: { MAIL_FROM: 'csfx=mail' } });
});

test('uploads an archive as a new version', async ({ page }) => {
	const deployed = await capture(page, 'POST', `${apiPath}/${FUNCTION_ID}/versions`);
	await page.goto(`${functionPath}?tab=versions`);
	await page.locator('#fn-archive').setInputFiles({ name: 'code.zip', mimeType: 'application/zip', buffer: Buffer.from('zip content') });
	await page.getByRole('button', { name: 'Deploy', exact: true }).click();
	await expect.poll(() => deployed.length).toBe(1);
	expect(Buffer.from(String(deployed[0]['code_base64']), 'base64').toString()).toBe('zip content');
});

test('runs a test call and shows the response with its log', async ({ page }) => {
	const calls = await capture(page, 'POST', `${apiPath}/${FUNCTION_ID}/invoke`, sampleInvokeResult);
	await page.goto(`${functionPath}?tab=test`);
	await page.locator('#fn-test-body').fill('{"invoice":4711}');
	await page.getByRole('button', { name: 'Run', exact: true }).click();
	await expect(page.getByLabel('Response body')).toHaveText('{"sent":true}');
	await expect(page.getByLabel('Log output')).toHaveText('invoice 4711 sent');
	expect(calls[0]).toMatchObject({ method: 'POST', path: '/', body: '{"invoice":4711}' });
});

test('shows metrics and the log of a failed call', async ({ page }) => {
	await page.goto(functionPath);
	await expect(page.getByLabel('Function metrics')).toContainText('1,284');
	await page.getByRole('button', { name: 'Logs' }).click();
	await page.getByRole('button', { name: '2026-12-04 05:41' }).click();
	await expect(page.getByText('the function did not answer within 30 seconds')).toBeVisible();
});

test('adds a schedule and pauses an existing one', async ({ page }) => {
	const created = await capture(page, 'POST', `${apiPath}/${FUNCTION_ID}/schedules`);
	const updated = await capture(page, 'PUT', `${apiPath}/${FUNCTION_ID}/schedules/schedule-1`);
	await page.goto(`${functionPath}?tab=triggers`);
	await page.locator('#fn-cron').fill('*/5 * * * *');
	await page.getByRole('button', { name: 'Add schedule' }).click();
	await expect.poll(() => created[0]).toMatchObject({ expression: '*/5 * * * *', enabled: true });
	await page.getByRole('button', { name: 'Pause 0 6 * * 1-5' }).click();
	await expect.poll(() => updated[0]).toMatchObject({ expression: '0 6 * * 1-5', enabled: false, path: '/nightly' });
});

test('runs a failed call again', async ({ page }) => {
	const retried = await capture(page, 'POST', `${apiPath}/${FUNCTION_ID}/jobs/job-1/retry`);
	await page.goto(`${functionPath}?tab=triggers`);
	await expect(page.getByRole('region', { name: 'Queue' }).getByText('Queued', { exact: true })).toBeVisible();
	await page.getByRole('button', { name: 'Run the call from 2026-12-04 05:38 again' }).click();
	await expect.poll(() => retried.length).toBe(1);
});

test('changes the function limits of the resource group', async ({ page }) => {
	const limits = await capture(page, 'PUT', `**/api/resource-groups/${groupId}/function-quota`, { max_functions: 10, max_memory_mib: 65536, used: { functions: 1, memory_mib: 2560 } });
	await page.goto(`/resource-groups/${groupId}/settings/general`);
	await page.locator('#fn-quota-count').fill('10');
	await page.locator('#fn-quota-count').blur();
	await page.getByRole('region', { name: 'Function limits' }).getByRole('button', { name: 'Save' }).click();
	await expect.poll(() => limits[0]).toEqual({ max_functions: 10, max_memory_mib: 65536 });
});
