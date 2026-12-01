import { test, expect } from '@playwright/test';

test.describe('Search', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    await page.waitForLoadState('networkidle');
  });

  test('search input accepts query', async ({ page }) => {
    const searchInput = page.locator('input[placeholder="Search files... (Ctrl+K)"]');
    await searchInput.fill('test query');
    await expect(searchInput).toHaveValue('test query');
  });

  test('search mode selector works', async ({ page }) => {
    const select = page.locator('select');
    await expect(select).toHaveValue('hybrid');
    await select.selectOption('semantic');
    await expect(select).toHaveValue('semantic');
    await select.selectOption('keyword');
    await expect(select).toHaveValue('keyword');
  });

  test('shows no results message for empty query', async ({ page }) => {
    await expect(page.locator('text=No results found')).not.toBeVisible();
  });
});