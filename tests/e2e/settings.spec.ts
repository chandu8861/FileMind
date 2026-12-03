import { test, expect } from './fixtures';

test.describe('Settings', () => {
  test.beforeEach(async ({ page }) => {
    await page.goto('/');
    await page.click('text=Settings');
  });

  test('model profile selector works', async ({ page }) => {
    // The Settings model-profile select is the one that offers the "pro" option
    // (the header search-mode select does not), which disambiguates it.
    const select = page.locator('select:has(option[value="pro"])').first();
    await expect(select).toHaveValue('standard');
    await select.selectOption('lite');
    await expect(select).toHaveValue('lite');
    await select.selectOption('pro');
    await expect(select).toHaveValue('pro');
  });

  test('OCR checkbox toggles', async ({ page }) => {
    const checkbox = page.locator('#ocr');
    await expect(checkbox).not.toBeChecked();
    await checkbox.check();
    await expect(checkbox).toBeChecked();
    await checkbox.uncheck();
    await expect(checkbox).not.toBeChecked();
  });

  test('LLM endpoint input accepts value', async ({ page }) => {
    const input = page.locator('input[placeholder*="11434"]').first();
    await input.fill('http://localhost:11434');
    await expect(input).toHaveValue('http://localhost:11434');
  });

  test('excluded folders textarea accepts patterns', async ({ page }) => {
    const textarea = page.locator('textarea');
    await textarea.fill('node_modules\n.git\ntarget\ndist');
    await expect(textarea).toHaveValue('node_modules\n.git\ntarget\ndist');
  });

  test('Save Settings button exists', async ({ page }) => {
    await expect(page.locator('button:has-text("Save Settings")')).toBeVisible();
  });

  test('ML Initialize button visible when not initialized', async ({ page }) => {
    await expect(page.locator('button:has-text("Initialize ML Pipeline")')).toBeVisible();
  });

  test('Diagnostics tab shows index health', async ({ page }) => {
    await page.click('button:has-text("Diagnostics")');
    await expect(page.locator('text=Index Health Diagnostics').first()).toBeVisible();
    await expect(page.locator('text=Total Files').first()).toBeVisible();
    await expect(page.locator('text=Indexed').first()).toBeVisible();
    await expect(page.locator('text=Pending').first()).toBeVisible();
    await expect(page.locator('text=Orphaned Chunks').first()).toBeVisible();
  });

  test('Diagnostics tab has VACUUM and Export buttons', async ({ page }) => {
    await page.click('button:has-text("Diagnostics")');
    await expect(page.locator('button:has-text("Optimize & Compact DB")')).toBeVisible();
    await expect(page.locator('button:has-text("Export Diagnostic Bundle")')).toBeVisible();
  });
});