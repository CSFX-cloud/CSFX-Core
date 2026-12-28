import { expect, test } from '@playwright/test';

test('scripts run with a nonce and without unsafe-inline', async ({ page }) => {
	const violations: string[] = [];
	page.on('console', (message) => {
		if (message.text().includes('Content Security Policy')) violations.push(message.text());
	});
	const response = await page.goto('/login');
	const policy = response?.headers()['content-security-policy'] ?? '';
	const scripts = policy.split(';').find((directive) => directive.trim().startsWith('script-src'));
	expect(scripts).toMatch(/'nonce-[^']+'/);
	expect(scripts).not.toContain('unsafe-inline');
	await expect(page.locator('html')).toHaveAttribute('data-theme', /dark|light/);
	expect(violations).toEqual([]);
});
